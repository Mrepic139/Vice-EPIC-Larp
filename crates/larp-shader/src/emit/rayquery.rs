//! The synthetic instructions of [`super::super::sites`](crate::emit::sites) as inline DXIL ray queries
//! (`AllocateRayQuery`, `TraceRayInline`, `Proceed`, `CommittedStatus`), and the counting
//! of the sites with a candidate body (diagnostics builds).
//!
//! The query of a site without a candidate body, under the instruction's lane guard:
//!
//! ```text
//! ray valid (no NaN among t min, t max, origin, direction; max(t min, 0) <= t max):
//!     q = AllocateRayQuery(flags); TraceRayInline(q, structure, flags, mask, ray)
//!     while Proceed(q) {}      (triangles only, all opaque: no candidate to look at)
//!     hit = CommittedStatus(q) == triangle
//!     t = CommittedRayT(q)    (when an output gives it)
//! else: a miss
//! ```
//!
//! A site with a candidate body is a loop the program's own control flow makes
//! ([`sites`]' substitution); each synthetic instruction of it does one step, under its
//! lane guard:
//!
//! ```text
//! E (Trace):          q = AllocateRayQuery(flags); traced = guard and ray valid;
//!                     where traced: TraceRayInline(q, ...)
//! P (Proceed):        flag = traced and Proceed(q)        (in every lane)
//! P' (Candidate):     candidate registers and fields from q's candidate getters -> C
//! J (Commit):         where the decision register holds a commit value:
//!                     CommitNonOpaqueTriangleHit(q)        -> P
//! X' (Committed):     outputs and committed fields from q's committed getters, the
//!                     outputs' values at E where it missed -> X
//! ```

use super::super::sites::{self, Kind, Meaning, RTAS_VIEWS, SLOT_RT_COUNTS, SLOT_RTAS, SAMPLE_DWORDS, SAMPLE_SITES, SAMPLES_AT, SAMPLES_KEPT, SITE_SAMPLES, SPARES, Synthetic, Tmin, USER_RTAS};
use super::{Attr, Bin, Cast, Inst, Lower, Reg, Shader, Term, V, Why, pred};
use crate::native::RootType;

/// Maximum `rayQuery_Proceed` iterations per query without a candidate body.
///
/// All `body: None` sites in [`sites`] carry `FORCE_OPAQUE` and we also set
/// [`RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES`], so hardware DXR traversal resolves every opaque
/// triangle inside the first `rayQuery_Proceed` call. `65_536` matches the title's `0xFFFF`
/// step cap (`sites/table.rs`) while halting infinite driver/BLAS traversal loops well
/// before TDR, and DXIL `rayQuery_Abort` preserves any already-committed hit read in `done`.
const RAY_PROCEED_LIMIT: u32 = 65_536;

/// `RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES` (`0x200`): all BLASes built by
/// `larp-gpu::rt` contain triangle geometry only (no procedural AABBs), so
/// setting this static flag lets the GPU driver/RT cores take the hardware
/// triangle-only traversal fast path.
const RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES: u32 = 0x200;


/// What [`Lower::ray_query`] gives.
struct Traced {
    /// Whether it hit (false in lanes it does not run).
    hit: V,
    /// The committed t (0 where it did not hit), when the site gives it.
    t: Option<V>,
}

/// A site's structure and ray ([`Lower::site_ray`]).
struct Ray {
    handle: V,
    tmax: V,
    origin: [V; 3],
    direction: [V; 3],
    tmin: V,
    /// Whether `tmin` may be negative or NaN (not a constant known to be at
    /// least +0.0): the query clamps it to +0.0 first ([`emit_ray_valid`]).
    clamp_tmin: bool,
    /// As dwords: origin, direction, t min, t max.
    ray: [V; 8],
}

/// The query of a site with a candidate body, from its trace at E to its committed hit at
/// X' ([`Kind::Trace`]).
pub(super) struct OpenQuery {
    rq: V,
    /// Whether the lane traced (in E's guard, with a valid ray).
    traced: V,
    /// The ray as traced, as dwords: origin, direction, t min, t max.
    ray: [V; 8],
}

thread_local! {
    #[cfg(test)]
    pub(in crate::emit) static SYNTHETIC_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl<'a> Lower<'a> {
    /// A synthetic instruction of [`sites`].
    pub(super) fn synthetic(&mut self, inst: &Inst, b: usize, i: usize, s: Synthetic) -> Result<(), Why> {
        #[cfg(test)]
        SYNTHETIC_HITS.set(SYNTHETIC_HITS.get() + 1);
        let site = sites::site(s.site).ok_or("a ray-query site not in the table")?;
        match s.kind {
            Kind::Init => {
                let zero = self.s.m.i32(0);
                for k in 0..SPARES {
                    self.write_placed(inst, Reg::V(s.spare + k), zero, None);
                }
                Ok(())
            }
            Kind::Query => {
                let guard = self.guard(b, i)?;
                let q = self.ray_query(inst, s, site, guard)?;
                for &(reg, meaning) in site.outputs {
                    let v = self.output(inst, reg, meaning, q.hit, q.t)?;
                    self.write_placed(inst, Reg::V(reg), v, guard);
                }
                Ok(())
            }
            Kind::Trace => self.ray_trace(inst, b, i, s, site),
            Kind::Proceed => self.ray_proceed(inst, s),
            Kind::Candidate => self.ray_candidate(inst, b, i, s, site),
            Kind::Commit => self.ray_commit(inst, b, i, s, site),
            Kind::Committed => self.ray_committed(inst, b, i, s, site),
        }
    }

    /// The value of output `reg` with this meaning after the query: `hit` and the committed
    /// t (when the site gives it), the register's value at E read from `inst`.
    fn output(&mut self, inst: &Inst, reg: u8, meaning: Meaning, hit: V, t: Option<V>) -> Result<V, Why> {
        let (one, zero) = (self.s.m.i32(1), self.s.m.i32(0));
        Ok(match meaning {
            Meaning::Hit => self.s.m.select(self.cur, hit, one, zero),
            Meaning::Zero => zero,
            Meaning::CommittedTOrEntry => {
                let entry = inst.read(Reg::V(reg)).ok_or("an unread committed-t output")?;
                let entry = self.i32_of(entry)?;
                let t = t.ok_or("a committed-t output without the query's t")?;
                let t = self.as_int(t);
                self.s.m.select(self.cur, hit, t, entry)
            }
            _ => return Err("an output a query without a candidate body cannot give"),
        })
    }

    /// The query of site `s` in the lanes `guard` lets through ([`Traced`]). Ends in a block
    /// of its own (`self.cur`).
    fn ray_query(&mut self, inst: &Inst, s: Synthetic, site: &sites::Site, guard: Option<V>) -> Result<Traced, Why> {
        let Ray { handle, tmax, origin, direction, tmin, clamp_tmin, ray: _ } = self.site_ray(inst, s, site)?;
        let fls = self.s.m.bool(false);
        let no_t = self.s.m.f32(0);
        let gate = self.begin_guarded(guard);
        let (hit, t, join) = emit_ray_query(
            &mut self.s,
            self.cur,
            handle,
            site.flags,
            site.mask,
            tmin,
            clamp_tmin,
            tmax,
            origin,
            direction,
            site.needs_t(),
        );
        self.cur = join;
        let mut values = vec![(hit, fls)];
        if let Some(t) = t {
            values.push((t, no_t));
        }
        let out = self.end_guarded(gate, &values);
        Ok(Traced { hit: out[0], t: site.needs_t().then(|| out[1]) })
    }

    /// The structure site `s` traces against and its ray, as `inst` (at E) reads them.
    fn site_ray(&mut self, inst: &Inst, s: Synthetic, site: &sites::Site) -> Result<Ray, Why> {
        let k = sites::view_slot(s.site).ok_or("a ray-query site not in the table")?;
        if k >= u32::from(RTAS_VIEWS) {
            return Err("more structure views in a program than structure slots");
        }
        // The structure the site's view names: the host's, bound at `t<SLOT_RTAS + k>`; the
        // user-data dword tells the host which view that is.
        let (slot, dword) = self.rtas_view(site.view)?;
        self.host_word(RootType::Other(USER_RTAS + k), slot, dword);
        let handle = self.s.rtas_handle(SLOT_RTAS + k as u8);
        let mut bits = Vec::with_capacity(8);
        for &r in &site.ray {
            let v = inst.read(Reg::V(r)).ok_or("an unread ray register")?;
            bits.push(self.i32_of(v)?);
        }
        let tmin_bits = match site.tmin {
            Tmin::Const(f) => self.s.m.i32(f.to_bits()),
            Tmin::Reg { reg, .. } => {
                let v = inst.read(Reg::V(reg)).ok_or("an unread t min register")?;
                self.i32_of(v)?
            }
        };
        let clamp_tmin = !matches!(site.tmin, Tmin::Const(f) if !f.is_nan() && f >= 0.0 && !f.is_sign_negative());
        bits.push(tmin_bits);
        let x: Vec<V> = bits.iter().map(|&b| self.as_float(b)).collect();
        Ok(Ray {
            handle,
            tmax: x[0],
            origin: [x[1], x[2], x[3]],
            direction: [x[4], x[5], x[6]],
            tmin: x[7],
            clamp_tmin,
            // (as samples keep it: origin, direction, t min, t max)
            ray: [bits[1], bits[2], bits[3], bits[4], bits[5], bits[6], bits[7], bits[0]],
        })
    }

    /// Whether the ray is valid ([`emit_ray_valid`]), along with the non-negative `tmin` the
    /// trace takes, so `0.0 <= TMin <= TMax` holds unconditionally (in `self.cur`).
    fn ray_valid(&mut self, tmin: V, clamp_tmin: bool, tmax: V, origin: [V; 3], direction: [V; 3]) -> (V, V) {
        emit_ray_valid(&mut self.s, self.cur, tmin, clamp_tmin, tmax, origin, direction)
    }

    /// The root parameter slot and table dword of the structure view the scalar load at
    /// `offset` reads (as `Self::view_address` takes it).
    fn rtas_view(&mut self, offset: usize) -> Result<(u8, u32), Why> {
        let at = self
            .x
            .p
            .blocks
            .iter()
            .enumerate()
            .find_map(|(b, block)| block.insts.iter().position(|i| i.machine.offset == offset).map(|i| (b, i)))
            .ok_or("a ray-query site's structure view load is gone")?;
        let a = self.scalar.get(&at).copied().ok_or("an untracked structure view load")?;
        let rp = *self.x.native.layout.get(a.param).ok_or("a structure view not in a table")?;
        if rp.root != RootType::Table || a.dynamic.is_some() || a.offset % 32 != 0 {
            return Err("a structure view not at a fixed place of a table");
        }
        Ok((rp.slot, a.offset / 4))
    }

    /// A site with a candidate body, at E: allocates its query and traces the ray in the
    /// lanes of the guard whose ray is valid; diagnostics builds count them.
    fn ray_trace(&mut self, inst: &Inst, b: usize, i: usize, s: Synthetic, site: &sites::Site) -> Result<(), Why> {
        let guard = self.guard(b, i)?;
        let Ray { handle, tmax, origin, direction, tmin, clamp_tmin, mut ray } = self.site_ray(inst, s, site)?;
        let i32t = self.s.t.i32;
        let c = self.cur;
        let flags = self.s.m.i32(site.flags | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES);
        let rq = self.s.op(c, "allocateRayQuery", Attr::NoUnwind, i32t, 178, &[flags]);
        let (valid, tmin) = self.ray_valid(tmin, clamp_tmin, tmax, origin, direction);
        // The samples keep the ray as traced, its t min clamped.
        ray[6] = self.as_int(tmin);
        let traced = match guard {
            Some(g) => self.s.m.bin(c, Bin::And, g, valid),
            None => valid,
        };
        let (trace, join) = (self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(c, Term::CondBr(traced, trace, join));
        let mask = self.s.m.i32(site.mask);
        emit_trace_ray_inline(&mut self.s, trace, rq, handle, flags, mask, origin, tmin, direction, tmax);
        if sites::counted() {
            self.body_count(trace, s, 0);
        }
        self.s.m.terminate(trace, Term::Br(join));
        self.cur = join;
        self.ray_queries.insert(s.site, OpenQuery { rq, traced, ray });
        Ok(())
    }

    /// The query of a site with a candidate body (its [`Kind::Trace`] came first: E
    /// dominates the loop).
    fn open_query(&self, s: Synthetic) -> Result<(V, V, [V; 8]), Why> {
        let q = self.ray_queries.get(&s.site).ok_or("a ray query used before its trace")?;
        Ok((q.rq, q.traced, q.ray))
    }

    /// At the loop head: the proceed flag, 1 where the query has a candidate (in the lanes
    /// that traced), else 0, in every lane; diagnostics builds count the candidates.
    fn ray_proceed(&mut self, inst: &Inst, s: Synthetic) -> Result<(), Why> {
        let (rq, traced, _) = self.open_query(s)?;
        let (i1, i32t) = (self.s.t.i1, self.s.t.i32);
        let c = self.cur;
        let (step, join) = (self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(c, Term::CondBr(traced, step, join));
        let more = self.s.op(step, "rayQuery_Proceed.i1", Attr::NoUnwind, i1, 180, &[rq]);
        let fls = self.s.m.bool(false);
        let mut into = vec![(fls, c), (more, step)];
        if sites::counted() {
            let count = self.s.m.new_block();
            self.s.m.terminate(step, Term::CondBr(more, count, join));
            self.body_count(count, s, 1);
            self.s.m.terminate(count, Term::Br(join));
            into.push((more, count));
        } else {
            self.s.m.terminate(step, Term::Br(join));
        }
        self.cur = join;
        let phi = self.s.m.phi(join, i1);
        self.s.m.set_phi(phi, into);
        let flag = self.s.m.cast(join, Cast::ZExt, phi, i32t);
        self.write_placed(inst, s.proceed(), flag, None);
        Ok(())
    }

    /// The field registers' values from the query's getters (`committed`: the committed
    /// hit's, else the candidate's), in [`sites::Field::slot`] order, in block `c`.
    fn query_fields(&mut self, c: usize, rq: V, committed: bool) -> Vec<V> {
        let i32t = self.s.t.i32;
        // (Candidate / Committed InstanceID, InstanceContributionToHitGroupIndex,
        // InstanceIndex, GeometryIndex, PrimitiveIndex)
        let ops: [(u32, u32); 5] = [(202, 208), (214, 215), (201, 207), (203, 209), (204, 210)];
        let mut out = Vec::with_capacity(ops.len());
        for (slot, &(candidate, commit)) in ops.iter().enumerate() {
            let op = if committed { commit } else { candidate };
            let mut v = self.s.op(c, "rayQuery_StateScalar.i32", Attr::ReadOnly, i32t, op, &[rq]);
            if slot == 3 {
                // (the geometry's word holds its index from bit 8)
                let eight = self.s.m.i32(8);
                v = self.s.m.bin(c, Bin::Shl, v, eight);
            }
            out.push(v);
        }
        out
    }

    /// The triangle's barycentrics (`committed`: the committed hit's), in block `c`.
    fn query_barycentrics(&mut self, c: usize, rq: V, committed: bool) -> [V; 2] {
        let f32t = self.s.t.f32;
        let op = if committed { 194 } else { 193 };
        let (i, j) = (self.s.m.i8(0), self.s.m.i8(1));
        let bi = self.s.op(c, "rayQuery_StateVector.f32", Attr::ReadOnly, f32t, op, &[rq, i]);
        let bj = self.s.op(c, "rayQuery_StateVector.f32", Attr::ReadOnly, f32t, op, &[rq, j]);
        [bi, bj]
    }

    /// The hit kind of a triangle hit: 0xFE front face, 0xFF back face.
    fn hit_kind(&mut self, c: usize, front: V) -> V {
        let (f, k) = (self.s.m.i32(0xFE), self.s.m.i32(0xFF));
        self.s.m.select(c, front, f, k)
    }

    /// At P', under the guard: the candidate registers and the candidate's field registers.
    fn ray_candidate(&mut self, inst: &Inst, b: usize, i: usize, s: Synthetic, site: &sites::Site) -> Result<(), Why> {
        let body = site.body.as_ref().ok_or("a candidate at a site without a body")?;
        let (rq, _, _) = self.open_query(s)?;
        let (i1, f32t) = (self.s.t.i1, self.s.t.f32);
        let guard = self.guard(b, i)?;
        let gate = self.begin_guarded(guard);
        let c = self.cur;
        let zero = self.s.m.i32(0);
        let t = self.s.op(c, "rayQuery_StateScalar.f32", Attr::ReadOnly, f32t, 199, &[rq]);
        let front = self.s.op(c, "rayQuery_StateScalar.i1", Attr::ReadOnly, i1, 191, &[rq]);
        let bary = body
            .candidates
            .iter()
            .any(|o| matches!(o.1, Meaning::BaryI | Meaning::BaryJ))
            .then(|| self.query_barycentrics(c, rq, false));
        let mut regs = Vec::new();
        let mut values = Vec::new();
        for &(reg, meaning) in body.candidates {
            let v = match meaning {
                Meaning::T => self.as_int(t),
                Meaning::HitKind => self.hit_kind(c, front),
                Meaning::Hit | Meaning::Instance => self.s.m.i32(1),
                Meaning::BaryI | Meaning::BaryJ => {
                    let [bi, bj] = bary.ok_or("barycentrics not read")?;
                    self.as_int(if meaning == Meaning::BaryI { bi } else { bj })
                }
                Meaning::Zero => zero,
                Meaning::CommittedTOrEntry => return Err("a candidate register the query cannot give"),
            };
            regs.push(Reg::V(reg));
            values.push((v, zero));
        }
        for (reg, v) in s.candidate_fields().into_iter().zip(self.query_fields(c, rq, false)) {
            regs.push(reg);
            values.push((v, zero));
        }
        let out = self.end_guarded(gate, &values);
        for (reg, v) in regs.into_iter().zip(out) {
            self.write_placed(inst, reg, v, guard);
        }
        Ok(())
    }

    /// At J: `CommitNonOpaqueTriangleHit` where the decision register holds the commit
    /// value, under J's guard; diagnostics builds count the commits.
    fn ray_commit(&mut self, inst: &Inst, b: usize, i: usize, s: Synthetic, site: &sites::Site) -> Result<(), Why> {
        let body = site.body.as_ref().ok_or("a commit at a site without a body")?;
        let (rq, _, _) = self.open_query(s)?;
        let guard = self.guard(b, i)?;
        let d = inst.read(Reg::V(body.decision)).ok_or("an unread decision register")?;
        let d = self.i32_of(d)?;
        let c = self.cur;
        let (p, value) = match body.commit {
            sites::Commit::Eq(k) => (pred::EQ, k),
            sites::Commit::Ne(k) => (pred::NE, k),
        };
        let want = self.s.m.i32(value);
        let yes = self.s.m.cmp(c, p, d, want);
        let yes = match guard {
            Some(g) => self.s.m.bin(c, Bin::And, g, yes),
            None => yes,
        };
        let (commit, join) = emit_ray_commit(&mut self.s, c, rq, yes, site.flags);
        if sites::counted() {
            self.body_count(commit, s, 2);
        }
        self.cur = join;
        Ok(())
    }

    /// At X', under the guard: the outputs and the committed field registers from the
    /// committed hit, in lanes that traced; a miss elsewhere. Diagnostics builds count the
    /// hits and keep samples of them.
    fn ray_committed(&mut self, inst: &Inst, b: usize, i: usize, s: Synthetic, site: &sites::Site) -> Result<(), Why> {
        let (rq, traced, ray) = self.open_query(s)?;
        let (i1, i32t, f32t) = (self.s.t.i1, self.s.t.i32, self.s.t.f32);
        let guard = self.guard(b, i)?;
        let c = self.cur;
        let run = match guard {
            Some(g) => self.s.m.bin(c, Bin::And, g, traced),
            None => traced,
        };
        let gate = self.begin_guarded(Some(run));
        let d = self.cur;
        let status = self.s.op(d, "rayQuery_StateScalar.i32", Attr::ReadOnly, i32t, 184, &[rq]);
        // (COMMITTED_TRIANGLE_HIT)
        let one = self.s.m.i32(1);
        let hit = self.s.m.cmp(d, pred::EQ, status, one);
        // With [`super::committed_guard`] (an Intel card under Windows) the committed
        // hit's getters are in a block of their own that only a committed triangle hit
        // enters, and a miss takes its values at the join; elsewhere they are read in `d`
        // whatever the status, and the fields are selected after.
        let guarded = super::committed_guard();
        let needs_bary = site.outputs.iter().any(|o| matches!(o.1, Meaning::BaryI | Meaning::BaryJ));
        let hit_blocks = guarded.then(|| {
            let (on_hit, after_hit) = (self.s.m.new_block(), self.s.m.new_block());
            self.s.m.terminate(d, Term::CondBr(hit, on_hit, after_hit));
            (on_hit, after_hit)
        });
        let at = hit_blocks.map_or(d, |(on_hit, _)| on_hit);
        let t = self.s.op(at, "rayQuery_StateScalar.f32", Attr::ReadOnly, f32t, 200, &[rq]);
        let front = self.s.op(at, "rayQuery_StateScalar.i1", Attr::ReadOnly, i1, 192, &[rq]);
        let bary = needs_bary.then(|| self.query_barycentrics(at, rq, true));
        let fields = self.query_fields(at, rq, true);
        // (for the samples: the geometry index itself)
        let geometry = self.s.op(at, "rayQuery_StateScalar.i32", Attr::ReadOnly, i32t, 209, &[rq]);
        let (fls, zero, no_t) = (self.s.m.bool(false), self.s.m.i32(0), self.s.m.f32(0));
        let (t, front, geometry, bary, fields) = if let Some((_, after_hit)) = hit_blocks {
            self.s.m.terminate(at, Term::Br(after_hit));
            self.cur = after_hit;
            let m = &mut self.s.m;
            let mut join_phi = |ty, hv, mv| {
                let p = m.phi(after_hit, ty);
                m.set_phi(p, vec![(hv, at), (mv, d)]);
                p
            };
            let t = join_phi(f32t, t, no_t);
            let front = join_phi(i1, front, fls);
            let geometry = join_phi(i32t, geometry, zero);
            let bary = bary.map(|[bi, bj]| [join_phi(f32t, bi, no_t), join_phi(f32t, bj, no_t)]);
            let fields: Vec<V> = fields.into_iter().map(|v| join_phi(i32t, v, zero)).collect();
            (t, front, geometry, bary, fields)
        } else {
            (t, front, geometry, bary, fields)
        };
        let mut values = vec![(hit, fls), (t, no_t), (front, fls), (geometry, zero)];
        values.extend(bary.iter().flatten().map(|&v| (v, no_t)));
        values.extend(fields.iter().map(|&v| (v, zero)));
        let out = self.end_guarded(gate, &values);
        let j = self.cur;
        let (hit, t, front, geometry) = (out[0], self.as_int(out[1]), out[2], out[3]);
        let bary: Vec<V> = out[4..4 + 2 * usize::from(needs_bary)].iter().map(|&v| self.as_int(v)).collect();
        let fields: Vec<V> = if guarded {
            out[4 + 2 * usize::from(needs_bary)..].to_vec()
        } else {
            out[4 + 2 * usize::from(needs_bary)..].iter().map(|&v| self.s.m.select(j, hit, v, zero)).collect()
        };
        let kind = self.hit_kind(j, front);
        let (mut regs, mut vals) = (Vec::new(), Vec::new());
        for &(reg, meaning) in site.outputs {
            let at_e = |l: &mut Self| -> Result<V, Why> {
                let v = inst.read(Reg::V(reg)).ok_or("an unread output register")?;
                l.i32_of(v)
            };
            let v = match meaning {
                Meaning::Hit | Meaning::Instance => self.s.m.select(j, hit, one, zero),
                Meaning::Zero => zero,
                Meaning::CommittedTOrEntry => {
                    let e = at_e(self)?;
                    self.s.m.select(j, hit, t, e)
                }
                Meaning::HitKind => {
                    let e = at_e(self)?;
                    self.s.m.select(j, hit, kind, e)
                }
                Meaning::BaryI | Meaning::BaryJ => {
                    let e = at_e(self)?;
                    let v = bary[usize::from(meaning == Meaning::BaryJ)];
                    self.s.m.select(j, hit, v, e)
                }
                Meaning::T => return Err("an output the committed hit cannot give"),
            };
            regs.push(Reg::V(reg));
            vals.push(v);
        }
        regs.extend(s.committed_fields());
        vals.extend(fields.iter().copied());
        if sites::counted() {
            let (count, after) = (self.s.m.new_block(), self.s.m.new_block());
            self.s.m.terminate(j, Term::CondBr(hit, count, after));
            self.body_count(count, s, 3);
            self.s.m.terminate(count, Term::Br(after));
            self.cur = after;
            if s.site < SAMPLE_SITES {
                let front = self.s.m.cast(after, Cast::ZExt, front, i32t);
                let [index, id, primitive] = [fields[2], fields[0], fields[4]];
                let geometry = self.s.m.select(after, hit, geometry, zero);
                let none = self.s.m.i32(0);
                let record: Vec<V> =
                    ray.iter().copied().chain([t, index, id, geometry, primitive, front, none, none]).collect();
                self.body_sample(s, hit, &record);
            }
        }
        for (reg, v) in regs.into_iter().zip(vals) {
            self.write_placed(inst, reg, v, guard);
        }
        Ok(())
    }

    /// Adds 1 to cell `cell` of site `s`'s counts, in block `block`.
    fn body_count(&mut self, block: usize, s: Synthetic, cell: u32) {
        let i32t = self.s.t.i32;
        let h = self.s.root_uav_handle(SLOT_RT_COUNTS);
        let (zero, one) = (self.s.m.i32(0), self.s.m.i32(1));
        let byte = self.s.m.i32((s.site * 4 + cell) * 4);
        let iu = self.s.m.undef(i32t);
        self.s.op(block, "atomicBinOp.i32", Attr::NoUnwind, i32t, 78, &[h, zero, byte, iu, iu, one]);
    }

    /// A site with a candidate body, at X': where it hit, the lane's sample ([`SAMPLES_AT`])
    /// if it is among the first: `record` (the ray, the committed hit's t, instance index,
    /// instance ID, geometry, primitive and front face, two dwords 0).
    fn body_sample(&mut self, s: Synthetic, hit: V, record: &[V]) {
        let (i32t, void) = (self.s.t.i32, self.s.t.void);
        let c = self.cur;
        let area = SAMPLES_AT + s.site * SITE_SAMPLES;
        let (take, store, join) = (self.s.m.new_block(), self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(c, Term::CondBr(hit, take, join));
        let h = self.s.root_uav_handle(SLOT_RT_COUNTS);
        let (iu, zero, one, four) = (self.s.m.undef(i32t), self.s.m.i32(0), self.s.m.i32(1), self.s.m.i32(4));
        let counter = self.s.m.i32(area * 4);
        let n = self.s.op(take, "atomicBinOp.i32", Attr::NoUnwind, i32t, 78, &[h, zero, counter, iu, iu, one]);
        let limit = self.s.m.i32(SAMPLES_KEPT);
        let room = self.s.m.cmp(take, pred::IULT, n, limit);
        self.s.m.terminate(take, Term::CondBr(room, store, join));
        let stride = self.s.m.i32(SAMPLE_DWORDS);
        let first = self.s.m.i32(area + 1);
        let at = self.s.m.bin(store, Bin::Mul, n, stride);
        let at = self.s.m.bin(store, Bin::Add, first, at);
        let at = self.s.m.bin(store, Bin::Mul, at, four);
        let (mask, align) = (self.s.m.i8(0xF), self.s.m.i32(4));
        for (q, quad) in record.chunks(4).enumerate() {
            let off = self.s.m.i32(16 * q as u32);
            let byte = self.s.m.bin(store, Bin::Add, at, off);
            let mut args = vec![h, byte, iu];
            args.extend(quad);
            args.extend([mask, align]);
            self.s.op(store, "rawBufferStore.i32", Attr::NoUnwind, void, 140, &args);
        }
        self.s.m.terminate(store, Term::Br(join));
        self.cur = join;
    }
}

/// Emits an inline opaque-only ray query in `block`, returning `(hit, t, join)`.
#[allow(clippy::too_many_arguments)]
fn emit_ray_query(
    s: &mut Shader,
    block: usize,
    handle: V,
    flags: u32,
    mask: u32,
    tmin: V,
    clamp_tmin: bool,
    tmax: V,
    origin: [V; 3],
    direction: [V; 3],
    needs_t: bool,
) -> (V, Option<V>, usize) {
    let (i1, i32t, f32t, void) = (s.t.i1, s.t.i32, s.t.f32, s.t.void);
    let fls = s.m.bool(false);
    let no_t = s.m.f32(0);
    let (valid, tmin) = emit_ray_valid(s, block, tmin, clamp_tmin, tmax, origin, direction);
    let (trace, walk, check, abort, done, join) = (
        s.m.new_block(),
        s.m.new_block(),
        s.m.new_block(),
        s.m.new_block(),
        s.m.new_block(),
        s.m.new_block(),
    );
    s.m.terminate(block, Term::CondBr(valid, trace, join));
    let flags = s.m.i32(flags | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES);
    let rq = s.op(trace, "allocateRayQuery", Attr::NoUnwind, i32t, 178, &[flags]);
    let mask = s.m.i32(mask);
    emit_trace_ray_inline(s, trace, rq, handle, flags, mask, origin, tmin, direction, tmax);
    s.m.terminate(trace, Term::Br(walk));
    // Every candidate is an opaque triangle: nothing to decide between the steps.
    let iter = s.m.phi(walk, i32t);
    let zero = s.m.i32(0);
    let one = s.m.i32(1);
    let limit = s.m.i32(RAY_PROCEED_LIMIT);
    let next = s.m.bin(walk, Bin::Add, iter, one);
    let more = s.op(walk, "rayQuery_Proceed.i1", Attr::NoUnwind, i1, 180, &[rq]);
    s.m.terminate(walk, Term::CondBr(more, check, done));
    let below = s.m.cmp(check, pred::IULT, next, limit);
    s.m.terminate(check, Term::CondBr(below, walk, abort));
    s.op(abort, "rayQuery_Abort", Attr::NoUnwind, void, 181, &[rq]);
    s.m.terminate(abort, Term::Br(done));
    s.m.set_phi(iter, vec![(zero, trace), (next, check)]);
    // Under DXIL semantics `rayQuery_Abort` preserves any already-committed hit, so
    // `done` reads `CommittedStatus` (184) and `CommittedRayT` (200) safely after abort.
    let status = s.op(done, "rayQuery_StateScalar.i32", Attr::ReadOnly, i32t, 184, &[rq]);
    // (COMMITTED_TRIANGLE_HIT)
    let hit = s.m.cmp(done, pred::EQ, status, one);
    // (CommittedRayT) With [`super::committed_guard`] (an Intel card under
    // Windows): read in a block of its own that only a committed triangle hit enters,
    // so a lane that missed never calls a `Committed*` getter.
    let (hit_in, t_in) = if needs_t && super::committed_guard() {
        let tru = s.m.bool(true);
        let on_hit = s.m.new_block();
        s.m.terminate(done, Term::CondBr(hit, on_hit, join));
        let t = s.op(on_hit, "rayQuery_StateScalar.f32", Attr::ReadOnly, f32t, 200, &[rq]);
        s.m.terminate(on_hit, Term::Br(join));
        (vec![(tru, on_hit), (fls, done), (fls, block)], Some(vec![(t, on_hit), (no_t, done), (no_t, block)]))
    } else {
        let t = needs_t.then(|| s.op(done, "rayQuery_StateScalar.f32", Attr::ReadOnly, f32t, 200, &[rq]));
        s.m.terminate(done, Term::Br(join));
        (vec![(hit, done), (fls, block)], t.map(|t| vec![(t, done), (no_t, block)]))
    };
    let phi = s.m.phi(join, i1);
    s.m.set_phi(phi, hit_in);
    let phi_t = t_in.map(|t_in| {
        let phi_t = s.m.phi(join, f32t);
        s.m.set_phi(phi_t, t_in);
        phi_t
    });
    (phi, phi_t, join)
}

/// Emits the conditional non-opaque triangle commit in `block`, plus `rayQuery_Abort`
/// when `ACCEPT_FIRST_HIT_AND_END_SEARCH` is set in `flags`. Returns `(commit_block, join_block)`.
fn emit_ray_commit(s: &mut Shader, block: usize, rq: V, yes: V, flags: u32) -> (usize, usize) {
    let void = s.t.void;
    let (commit, join) = (s.m.new_block(), s.m.new_block());
    s.m.terminate(block, Term::CondBr(yes, commit, join));
    s.op(commit, "rayQuery_CommitNonOpaqueTriangleHit", Attr::NoUnwind, void, 182, &[rq]);
    if flags & sites::ACCEPT_FIRST_HIT_AND_END_SEARCH != 0 {
        s.op(commit, "rayQuery_Abort", Attr::NoUnwind, void, 181, &[rq]);
    }
    s.m.terminate(commit, Term::Br(join));
    (commit, join)
}

/// Whether an f32 value is finite (neither NaN nor +/-Inf), tested in integer
/// arithmetic so host drivers cannot fold it away under fast-math.
fn emit_is_finite_f32(s: &mut Shader, block: usize, f: V) -> V {
    let bits = s.m.cast(block, Cast::Bitcast, f, s.t.i32);
    let mask = s.m.i32(0x7FFF_FFFF);
    let abs = s.m.bin(block, Bin::And, bits, mask);
    let inf = s.m.i32(0x7F80_0000);
    s.m.cmp(block, pred::IULT, abs, inf)
}

/// Emits ray-validity checks in `block`, returning `(valid, tmin_for_the_trace)`:
/// `origin` and `direction` must be finite (an infinite or NaN ray reaches the
/// driver's traversal), and the ray's non-negative lower bound must fit inside TMax.
/// Compares the endpoint bits so the guard agrees with the range passed to TraceRayInline
/// even when floating-point comparisons flush subnormals. With `clamp_tmin`, `-0.0`,
/// negative values and NaN become a canonical `+0.0` lower bound (NaN still fails).
fn emit_ray_valid(
    s: &mut Shader,
    block: usize,
    tmin: V,
    clamp_tmin: bool,
    tmax: V,
    origin: [V; 3],
    direction: [V; 3],
) -> (V, V) {
    let inf = s.m.i32(f32::INFINITY.to_bits());
    let max_bits = s.m.cast(block, Cast::Bitcast, tmax, s.t.i32);
    let neg_zero = s.m.i32((-0.0_f32).to_bits());
    let max_is_neg_zero = s.m.cmp(block, pred::EQ, max_bits, neg_zero);
    let (mut valid, clamped_tmin) = if !clamp_tmin && s.m.float_k(tmin).is_some_and(|v| v.to_bits() == 0) {
        // Most sites start at literal +0. The allowed TMax encodings are +0 through +inf, plus -0.
        let non_negative = s.m.cmp(block, pred::IULE, max_bits, inf);
        (s.m.bin(block, Bin::Or, non_negative, max_is_neg_zero), tmin)
    } else {
        let zero = s.m.i32(0);
        let min_bits = s.m.cast(block, Cast::Bitcast, tmin, s.t.i32);
        let (bits, clamped) = if clamp_tmin {
            let non_negative = s.m.cmp(block, pred::IULE, min_bits, inf);
            let bits = s.m.select(block, non_negative, min_bits, zero);
            (bits, s.m.cast(block, Cast::Bitcast, bits, s.t.f32))
        } else {
            (min_bits, tmin)
        };
        // A signed comparison rejects negative TMax, except that -0 is the same endpoint as +0.
        let max_key = s.m.select(block, max_is_neg_zero, zero, max_bits);
        let in_order = s.m.cmp(block, pred::SLE, bits, max_key);
        let ordered = s.m.cmp(block, pred::ORD, tmin, tmax);
        (s.m.bin(block, Bin::And, ordered, in_order), clamped)
    };
    for &v in origin.iter().chain(&direction) {
        let finite = emit_is_finite_f32(s, block, v);
        valid = s.m.bin(block, Bin::And, valid, finite);
    }
    (valid, clamped_tmin)
}

#[cfg(test)]
thread_local! {
    static RECORDED_TRACE_TMIN: std::cell::RefCell<Option<(V, V, Vec<V>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Emits `dx.op.rayQuery_TraceRayInline` (op 179) in `block` with `(rq, handle, flags, mask,
/// origin, clamped_tmin, direction, tmax)`.
#[allow(clippy::too_many_arguments)]
fn emit_trace_ray_inline(
    s: &mut Shader,
    block: usize,
    rq: V,
    handle: V,
    flags: V,
    mask: V,
    origin: [V; 3],
    clamped_tmin: V,
    direction: [V; 3],
    tmax: V,
) {
    let mut args = vec![rq, handle, flags, mask];
    args.extend(origin);
    args.push(clamped_tmin);
    args.extend(direction);
    args.push(tmax);
    #[cfg(test)]
    RECORDED_TRACE_TMIN.with(|slot| {
        *slot.borrow_mut() = Some((origin[0], clamped_tmin, args.clone()));
    });
    s.op(block, "rayQuery_TraceRayInline", Attr::NoUnwind, s.t.void, 179, &args);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emit::bitcode::RayQuerySim;

    fn eval_valid(tmin: f32, tmax: f32, origin: [f32; 3], direction: [f32; 3]) -> bool {
        let mut s = Shader::new(false);
        let b = s.entry;
        let tmin = s.m.f32(tmin.to_bits());
        let tmax = s.m.f32(tmax.to_bits());
        let origin = origin.map(|x| s.m.f32(x.to_bits()));
        let direction = direction.map(|x| s.m.f32(x.to_bits()));
        let (valid, _) = emit_ray_valid(&mut s, b, tmin, true, tmax, origin, direction);
        s.m.eval_i1(valid)
    }

    fn build_query_shader(
        flags: u32,
        tmin: f32,
        tmax: f32,
        origin: [f32; 3],
        direction: [f32; 3],
        needs_t: bool,
    ) -> (Shader, V, Option<V>, usize) {
        let mut s = Shader::new(false);
        let b = s.entry;
        let handle = s.rtas_handle(SLOT_RTAS);
        let tmin = s.m.f32(tmin.to_bits());
        let tmax = s.m.f32(tmax.to_bits());
        let origin = origin.map(|x| s.m.f32(x.to_bits()));
        let direction = direction.map(|x| s.m.f32(x.to_bits()));
        let (hit, t, join) = emit_ray_query(
            &mut s,
            b,
            handle,
            flags,
            0xFF,
            tmin,
            true,
            tmax,
            origin,
            direction,
            needs_t,
        );
        s.m.terminate(join, Term::Ret);
        (s, hit, t, join)
    }

    fn build_commit_shader(flags: u32, commit_yes: bool) -> (Shader, usize, usize, V) {
        let mut s = Shader::new(false);
        let b = s.entry;
        let rtas = s.rtas_handle(SLOT_RTAS);
        let fval = s.m.i32(flags);
        let rq = s.op(b, "allocateRayQuery", Attr::NoUnwind, s.t.i32, 178, &[fval]);
        let zero = s.m.f32(0);
        let one = s.m.f32(1.0f32.to_bits());
        let mask = s.m.i32(0xFF);
        s.op(
            b,
            "rayQuery_TraceRayInline",
            Attr::NoUnwind,
            s.t.void,
            179,
            &[rq, rtas, fval, mask, zero, zero, zero, zero, zero, zero, one, one],
        );
        let yes = s.m.bool(commit_yes);
        let (commit, join) = emit_ray_commit(&mut s, b, rq, yes, flags);
        s.m.terminate(join, Term::Ret);
        (s, commit, join, rq)
    }

    fn sim(proceed_true_steps: u32, committed_status: i32, committed_t: f32) -> RayQuerySim {
        RayQuerySim {
            proceed_true_steps,
            committed_status,
            committed_t,
            proceed_calls: 0,
            abort_calls: 0,
            trace: Vec::new(),
            aborted: false,
        }
    }

    #[test]
    fn ray_valid_allows_pos_inf_tmax_and_equal_bounds_while_rejecting_non_finite_rays() {
        let o = [0.0, 1.0, 2.0];
        let d = [0.0, 0.0, 1.0];

        assert!(eval_valid(0.01, 100.0, o, d));
        assert!(eval_valid(0.01, f32::INFINITY, o, d));
        assert!(eval_valid(1.0, 1.0, o, d));
        assert!(eval_valid(0.0, 0.0, o, d));
        assert!(eval_valid(-1.0, 0.0, o, d));

        assert!(!eval_valid(0.01, f32::NEG_INFINITY, o, d));
        assert!(!eval_valid(0.01, f32::NAN, o, d));
        assert!(!eval_valid(2.0, 1.0, o, d));
        assert!(!eval_valid(-2.0, -1.0, o, d));

        // A t min of NaN or past t max is no ray; -Inf is clamped to 0 like any
        // negative t min, so that ray is traced from its origin.
        assert!(!eval_valid(f32::NAN, 10.0, o, d));
        assert!(!eval_valid(f32::INFINITY, 10.0, o, d));
        assert!(eval_valid(f32::NEG_INFINITY, 10.0, o, d));
        assert!(eval_valid(f32::INFINITY, f32::INFINITY, o, d));
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for i in 0..3 {
                let mut bo = o;
                bo[i] = bad;
                assert!(!eval_valid(0.01, 10.0, bo, d));
                let mut bd = d;
                bd[i] = bad;
                assert!(!eval_valid(0.01, 10.0, o, bd));
            }
        }
    }

    #[test]
    fn ray_query_proceed_loop_aborts_after_limit_and_reads_committed_state() {
        let (s, hit, t, join) = build_query_shader(
            0x1 | sites::ACCEPT_FIRST_HIT_AND_END_SEARCH,
            0.01,
            100.0,
            [0.0, 1.0, 2.0],
            [0.0, 0.0, 1.0],
            true,
        );

        let walk = (0..s.m.block_count())
            .find(|&b| s.m.block_calls(b).iter().any(|c| c.1 == "dx.op.rayQuery_Proceed.i1"))
            .expect("walk block");
        let walk_calls = s.m.block_calls(walk);
        assert_eq!(walk_calls.len(), 1);
        let (more, _, proceed_op, proceed_args) = walk_calls[0];
        assert_eq!(proceed_op, Some(180));
        let rq = proceed_args[1];

        let Some(Term::CondBr(walk_cond, check, done)) = s.m.term(walk) else {
            panic!("expected walk CondBr");
        };
        assert_eq!(walk_cond, more);

        let walk_phis = s.m.block_phi_incoming(walk);
        assert_eq!(walk_phis.len(), 1);
        let (iter, ref incoming) = walk_phis[0];
        let &(init_v, _trace_b) = incoming.iter().find(|&&(_, b)| b != check).expect("trace phi edge");
        let &(next_v, back_b) = incoming.iter().find(|&&(_, b)| b == check).expect("check phi edge");
        assert_eq!(s.m.int_value(init_v), Some(0));
        assert_eq!(back_b, check);
        let Some((Bin::Add, add_lhs, add_rhs)) = s.m.bin_info(next_v) else {
            panic!("expected iter + 1");
        };
        assert_eq!(add_lhs, iter);
        assert_eq!(s.m.int_value(add_rhs), Some(1));

        let Some(Term::CondBr(below, loop_target, abort)) = s.m.term(check) else {
            panic!("expected check CondBr");
        };
        assert_eq!(loop_target, walk);
        assert_ne!(abort, done);
        let Some((cmp_pred, cmp_lhs, limit_v)) = s.m.cmp_info(below) else {
            panic!("expected loop limit compare");
        };
        assert_eq!(cmp_pred, pred::IULT);
        assert_eq!(cmp_lhs, next_v);
        assert_eq!(s.m.int_value(limit_v), Some(i64::from(RAY_PROCEED_LIMIT)));

        let abort_calls = s.m.block_calls(abort);
        assert_eq!(abort_calls.len(), 1);
        assert_eq!(abort_calls[0].1, "dx.op.rayQuery_Abort");
        assert_eq!(abort_calls[0].2, Some(181));
        assert_eq!(abort_calls[0].3[1], rq);
        assert!(matches!(s.m.term(abort), Some(Term::Br(target)) if target == done));

        let done_calls = s.m.block_calls(done);
        assert_eq!(done_calls.len(), 2);
        assert_eq!(done_calls[0].1, "dx.op.rayQuery_StateScalar.i32");
        assert_eq!(done_calls[0].2, Some(184));
        assert_eq!(done_calls[0].3[1], rq);
        assert_eq!(done_calls[1].1, "dx.op.rayQuery_StateScalar.f32");
        assert_eq!(done_calls[1].2, Some(200));
        assert_eq!(done_calls[1].3[1], rq);
        assert!(matches!(s.m.term(done), Some(Term::Br(target)) if target == join));

        let join_phis = s.m.block_phi_incoming(join);
        let (_, hit_inc) = join_phis.iter().find(|p| p.0 == hit).expect("hit phi in join");
        let &(hit_from_done, _) = hit_inc.iter().find(|&&(_, b)| b == done).expect("done hit edge");
        let Some((hit_pred, hit_lhs, hit_rhs)) = s.m.cmp_info(hit_from_done) else {
            panic!("expected status == 1 compare in done");
        };
        assert_eq!(hit_pred, pred::EQ);
        assert_eq!(hit_lhs, done_calls[0].0);
        assert_eq!(s.m.int_value(hit_rhs), Some(1));

        // Normal exit right at RAY_PROCEED_LIMIT calls (Proceed returns false on the limit-th call).
        let mut at_limit = sim(RAY_PROCEED_LIMIT - 1, 1, 17.25);
        let env = s.m.exec_ray_query_cfg(s.entry, Some(join), &mut at_limit);
        assert_eq!(at_limit.proceed_calls, RAY_PROCEED_LIMIT);
        assert_eq!(at_limit.abort_calls, 0);
        assert!(!at_limit.aborted);
        assert_eq!(env.get(&hit).copied(), Some(1));
        assert_eq!(env.get(&t.expect("t output")).copied().map(f32::from_bits), Some(17.25));
        assert_eq!(
            &at_limit.trace[at_limit.trace.len() - 3..],
            &[
                "rayQuery_Proceed.i1",
                "rayQuery_StateScalar.i32(184)",
                "rayQuery_StateScalar.f32(200)",
            ]
        );

        // Reaching limit+1 emits rayQuery_Abort and still reads CommittedStatus/CommittedRayT in done.
        let mut over_limit_hit = sim(RAY_PROCEED_LIMIT, 1, 17.25);
        let env = s.m.exec_ray_query_cfg(s.entry, Some(join), &mut over_limit_hit);
        assert_eq!(over_limit_hit.proceed_calls, RAY_PROCEED_LIMIT);
        assert_eq!(over_limit_hit.abort_calls, 1);
        assert!(over_limit_hit.aborted);
        assert_eq!(env.get(&hit).copied(), Some(1));
        assert_eq!(env.get(&t.expect("t output")).copied().map(f32::from_bits), Some(17.25));
        assert_eq!(
            &over_limit_hit.trace[over_limit_hit.trace.len() - 4..],
            &[
                "rayQuery_Proceed.i1",
                "rayQuery_Abort",
                "rayQuery_StateScalar.i32(184)",
                "rayQuery_StateScalar.f32(200)",
            ]
        );

        // Uncommitted query aborted at limit+1 evaluates to a clean miss in done.
        let mut over_limit_miss = sim(RAY_PROCEED_LIMIT, 0, 0.0);
        let env = s.m.exec_ray_query_cfg(s.entry, Some(join), &mut over_limit_miss);
        assert_eq!(over_limit_miss.proceed_calls, RAY_PROCEED_LIMIT);
        assert_eq!(over_limit_miss.abort_calls, 1);
        assert_eq!(env.get(&hit).copied(), Some(0));

        // Non-finite ray skips TraceRayInline, Proceed, and Abort altogether.
        let (bad_s, bad_hit, bad_t, bad_join) = build_query_shader(
            0x1,
            0.01,
            f32::NAN,
            [0.0, 1.0, 2.0],
            [0.0, 0.0, 1.0],
            true,
        );
        let mut bad_sim = sim(0, 1, 17.25);
        let env = bad_s.m.exec_ray_query_cfg(bad_s.entry, Some(bad_join), &mut bad_sim);
        assert_eq!(bad_sim.proceed_calls, 0);
        assert_eq!(bad_sim.abort_calls, 0);
        assert!(bad_sim.trace.is_empty());
        assert_eq!(env.get(&bad_hit).copied(), Some(0));
        assert_eq!(env.get(&bad_t.expect("t output")).copied(), Some(0));

        // When `needs_t` is false, `done` emits only CommittedStatus (184) and skips CommittedRayT (200).
        let (no_t_s, no_t_hit, no_t_val, no_t_join) = build_query_shader(
            0x1,
            0.01,
            100.0,
            [0.0, 1.0, 2.0],
            [0.0, 0.0, 1.0],
            false,
        );
        assert!(no_t_val.is_none());
        let mut no_t_sim = sim(RAY_PROCEED_LIMIT, 1, 0.0);
        let env = no_t_s.m.exec_ray_query_cfg(no_t_s.entry, Some(no_t_join), &mut no_t_sim);
        assert_eq!(env.get(&no_t_hit).copied(), Some(1));
        assert!(!no_t_sim.trace.iter().any(|call| call == "rayQuery_StateScalar.f32(200)"));
    }

    #[test]
    fn ray_commit_abort_follows_accept_first_hit_flag() {
        let (with_flag, commit_yes_blk, join_yes, rq_yes) =
            build_commit_shader(sites::ACCEPT_FIRST_HIT_AND_END_SEARCH, true);
        let calls_with_flag = with_flag.m.block_calls(commit_yes_blk);
        assert_eq!(calls_with_flag.len(), 2);
        assert_eq!(calls_with_flag[0].1, "dx.op.rayQuery_CommitNonOpaqueTriangleHit");
        assert_eq!(calls_with_flag[0].2, Some(182));
        assert_eq!(calls_with_flag[0].3[1], rq_yes);
        assert_eq!(calls_with_flag[1].1, "dx.op.rayQuery_Abort");
        assert_eq!(calls_with_flag[1].2, Some(181));
        assert_eq!(calls_with_flag[1].3[1], rq_yes);
        assert!(matches!(with_flag.m.term(commit_yes_blk), Some(Term::Br(t)) if t == join_yes));

        let mut run_yes = sim(0, 0, 0.0);
        with_flag.m.exec_ray_query_cfg(with_flag.entry, Some(join_yes), &mut run_yes);
        assert_eq!(run_yes.abort_calls, 1);
        assert!(run_yes.aborted);
        assert_eq!(run_yes.committed_status, 1);
        assert_eq!(
            &run_yes.trace[..],
            &[
                "allocateRayQuery",
                "rayQuery_TraceRayInline",
                "rayQuery_CommitNonOpaqueTriangleHit",
                "rayQuery_Abort",
            ]
        );

        let (with_flag_skip, _, join_skip, _) =
            build_commit_shader(sites::ACCEPT_FIRST_HIT_AND_END_SEARCH, false);
        let mut run_skip = sim(0, 0, 0.0);
        with_flag_skip.m.exec_ray_query_cfg(with_flag_skip.entry, Some(join_skip), &mut run_skip);
        assert_eq!(run_skip.abort_calls, 0);
        assert!(!run_skip.aborted);
        assert_eq!(run_skip.committed_status, 0);

        for other_flags in [0u32, 0x10] {
            let (without_flag, commit_blk, join_no, rq_no) = build_commit_shader(other_flags, true);
            let calls_without_flag = without_flag.m.block_calls(commit_blk);
            assert_eq!(calls_without_flag.len(), 1);
            assert_eq!(calls_without_flag[0].1, "dx.op.rayQuery_CommitNonOpaqueTriangleHit");
            assert_eq!(calls_without_flag[0].2, Some(182));
            assert_eq!(calls_without_flag[0].3[1], rq_no);
            assert!(matches!(without_flag.m.term(commit_blk), Some(Term::Br(t)) if t == join_no));
            for b in 0..without_flag.m.block_count() {
                assert!(
                    without_flag.m.block_calls(b).iter().all(|c| c.1 != "dx.op.rayQuery_Abort"),
                    "unexpected rayQuery_Abort for flags {other_flags:#x}"
                );
            }

            let mut run_no = sim(0, 0, 0.0);
            without_flag.m.exec_ray_query_cfg(without_flag.entry, Some(join_no), &mut run_no);
            assert_eq!(run_no.abort_calls, 0);
            assert!(!run_no.aborted);
            assert_eq!(run_no.committed_status, 1);
            assert_eq!(
                &run_no.trace[..],
                &[
                    "allocateRayQuery",
                    "rayQuery_TraceRayInline",
                    "rayQuery_CommitNonOpaqueTriangleHit",
                ]
            );
        }
    }

    #[test]
    fn ray_query_emits_valid_dxil_container() {
        let mut s = Shader::new(false);
        s.threads = Some([1, 1, 1]);
        let b = s.entry;
        let rtas = s.rtas_handle(SLOT_RTAS);
        let srv = s.root_srv_handle(0);
        let uav = s.root_uav_handle(0);
        let zero = s.m.i32(0);
        let sixteen = s.m.i32(16);
        let undef = s.m.undef(s.t.i32);
        let mask = s.m.i8(0xF);
        let align = s.m.i32(4);
        let l0 = s.op(b, "rawBufferLoad.f32", Attr::ReadOnly, s.t.res_ret, 139, &[srv, zero, undef, mask, align]);
        let l1 = s.op(b, "rawBufferLoad.f32", Attr::ReadOnly, s.t.res_ret, 139, &[srv, sixteen, undef, mask, align]);
        let tmin = s.m.extract(b, l0, 0);
        let tmax = s.m.extract(b, l0, 1);
        let origin = [s.m.extract(b, l0, 2), s.m.extract(b, l0, 3), s.m.extract(b, l1, 0)];
        let direction = [s.m.extract(b, l1, 1), s.m.extract(b, l1, 2), s.m.extract(b, l1, 3)];
        let (hit, t, join) = emit_ray_query(
            &mut s,
            b,
            rtas,
            0x1 | sites::ACCEPT_FIRST_HIT_AND_END_SEARCH,
            0xFF,
            tmin,
            true,
            tmax,
            origin,
            direction,
            true,
        );
        let hit_i32 = s.m.cast(join, Cast::ZExt, hit, s.t.i32);
        let t_i32 = s.m.cast(join, Cast::Bitcast, t.expect("needs_t"), s.t.i32);
        s.op(
            join,
            "rawBufferStore.i32",
            Attr::NoUnwind,
            s.t.void,
            140,
            &[uav, zero, undef, hit_i32, t_i32, zero, zero, mask, align],
        );
        s.m.terminate(join, Term::Ret);
        let dxil = s.finish();
        assert!(dxil.starts_with(b"DXBC"));
        #[cfg(windows)]
        if let Ok(mut v) = crate::emit::validator::Validator::load(
            crate::emit::validator::Validator::default_path().as_deref(),
        ) {
            let mut copy = dxil;
            v.validate(&mut copy).expect("ray_query DXIL validation failed");
        }
    }
}

#[cfg(test)]
mod tmin_tests {
    use super::*;
    use crate::emit::shader::{Shader, recording};
    use crate::emit::{HostShader, UserData, validator};
    use crate::native::HwStage;

    fn build_ray_valid_shader(clamp_tmin: bool) -> (HostShader, Vec<String>) {
        let (dxil, ops) = recording(|| {
            let mut s = Shader::new(false);
            s.threads = Some([1, 1, 1]);
            s.user_data = 8;
            let b = s.entry;
            let (zero, one) = (s.m.i32(0), s.m.i32(1));
            let (i32t, f32t) = (s.t.i32, s.t.f32);
            let h_ud = s.user_data_handle();
            let h_uav = s.root_uav_handle(0);
            let row0 = s.op(
                b,
                "cbufferLoadLegacy.i32",
                Attr::ReadOnly,
                s.t.cbuf_ret,
                59,
                &[h_ud, zero],
            );
            let row1 = s.op(
                b,
                "cbufferLoadLegacy.i32",
                Attr::ReadOnly,
                s.t.cbuf_ret,
                59,
                &[h_ud, one],
            );
            let mut f = Vec::with_capacity(8);
            for c in 0..4 {
                let v = s.m.extract(b, row0, c);
                f.push(s.m.cast(b, Cast::Bitcast, v, f32t));
            }
            for c in 0..4 {
                let v = s.m.extract(b, row1, c);
                f.push(s.m.cast(b, Cast::Bitcast, v, f32t));
            }
            let tmin = if clamp_tmin { f[0] } else { s.m.f32(0) };
            let (valid, clamped_tmin) =
                emit_ray_valid(&mut s, b, tmin, clamp_tmin, f[1], [f[2], f[3], f[4]], [f[5], f[6], f[7]]);
            let valid_i32 = s.m.select(b, valid, one, zero);
            let clamped_i32 = s.m.cast(b, Cast::Bitcast, clamped_tmin, i32t);
            let (undef, four, mask) = (s.m.undef(i32t), s.m.i32(4), s.m.i8(0xF));
            s.op(
                b,
                "rawBufferStore.i32",
                Attr::NoUnwind,
                s.t.void,
                140,
                &[h_uav, zero, undef, valid_i32, clamped_i32, zero, zero, mask, four],
            );
            s.m.terminate(b, Term::Ret);
            s.finish()
        });
        let user_data = (0..8)
            .map(|i| UserData { index: i, slot: 0, root: RootType::Constants, dword: i })
            .collect();
        let host = HostShader {
            stage: HwStage::Cs,
            dxil,
            user_data,
            samplers: Vec::new(),
            static_samplers: Vec::new(),
            root_cbvs: Vec::new(),
            root_srvs: Vec::new(),
            root_uavs: vec![0],
            root_indexed_views: Vec::new(),
            half_views: Vec::new(),
            half_accesses: 0,
            lds_meetings: [0; 2],
            constant_reads: Vec::new(),
            slot_views: Vec::new(),
        };
        (host, ops)
    }

    #[test]
    fn ray_valid_emits_select_clamp_and_validates() {
        let (mut shader, ops) = build_ray_valid_shader(true);
        assert!(!ops.iter().any(|op| op == "binary.f32"), "the range check must not use FMax");
        #[cfg(windows)]
        {
            let explicit = validator::Validator::default_path();
            if explicit.is_some() || std::env::var_os("LARP_DXIL").is_some() {
                let mut val = validator::Validator::load(explicit.as_deref())
                    .expect("Windows SDK / LARP_DXIL dxil.dll validator should load");
                val.validate(&mut shader.dxil)
                    .expect("dxil.dll should accept ray_valid shader");
            }
        }
        // dxil.dll exists only on Windows: elsewhere the shape checks above are the test.
        #[cfg(not(windows))]
        let _ = &mut shader;
    }

    #[test]
    fn trace_ray_inline_receives_clamped_tmin_only_when_clamped() {
        for clamp_tmin in [true, false] {
            RECORDED_TRACE_TMIN.with(|slot| *slot.borrow_mut() = None);
            let ((tmin, clamped_tmin, mut container), ops) = recording(|| {
                let mut s = Shader::new(false);
                s.threads = Some([1, 1, 1]);
                s.user_data = 8;
                let b = s.entry;
                let f32t = s.t.f32;
                let (i32t, zero, one) = (s.t.i32, s.m.i32(0), s.m.i32(1));
                let h_ud = s.user_data_handle();
                let row0 =
                    s.op(b, "cbufferLoadLegacy.i32", Attr::ReadOnly, s.t.cbuf_ret, 59, &[h_ud, zero]);
                let raw0 = s.m.extract(b, row0, 0);
                let raw1 = s.m.extract(b, row0, 1);
                let tmin_raw = s.m.cast(b, Cast::Bitcast, raw0, f32t);
                let tmin = if clamp_tmin { tmin_raw } else { s.m.f32(0) };
                let tmax = s.m.cast(b, Cast::Bitcast, raw1, f32t);
                let origin = [s.m.f32(0); 3];
                let direction = [s.m.f32(0), s.m.f32(0), s.m.f32(1.0f32.to_bits())];
                let (valid, clamped_tmin) =
                    emit_ray_valid(&mut s, b, tmin, clamp_tmin, tmax, origin, direction);
                let (trace, exit) = (s.m.new_block(), s.m.new_block());
                s.m.terminate(b, Term::CondBr(valid, trace, exit));
                let handle = s.rtas_handle(0);
                let flags = s.m.i32(RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES);
                let rq = s.op(trace, "allocateRayQuery", Attr::NoUnwind, i32t, 178, &[flags]);
                emit_trace_ray_inline(
                    &mut s,
                    trace,
                    rq,
                    handle,
                    flags,
                    one,
                    origin,
                    clamped_tmin,
                    direction,
                    tmax,
                );
                s.m.terminate(trace, Term::Br(exit));
                s.m.terminate(exit, Term::Ret);
                (tmin, clamped_tmin, s.finish())
            });

            let (_, recorded_tmin, trace_args) = RECORDED_TRACE_TMIN
                .with(|slot| slot.borrow_mut().take())
                .expect("TraceRayInline args recorded");
            // Args after opcode: [0]=rq, [1]=handle, [2]=flags, [3]=mask, [4..7]=origin, [7]=TMin, [8..11]=dir, [11]=TMax
            assert_eq!(trace_args.len(), 12);
            assert_eq!(trace_args[7], clamped_tmin, "TraceRayInline TMin arg (index 7) must be clamped_tmin");
            assert_eq!(recorded_tmin, clamped_tmin);
            if clamp_tmin {
                assert_ne!(clamped_tmin, tmin, "clamped tmin must differ from raw register tmin");
            } else {
                assert_eq!(clamped_tmin, tmin, "non-negative constant tmin stays un-clamped");
            }
            assert!(!ops.iter().any(|op| op == "binary.f32"), "must not emit FMax");
            assert!(!container.is_empty());
            #[cfg(windows)]
            {
                let explicit = validator::Validator::default_path();
                if explicit.is_some() || std::env::var_os("LARP_DXIL").is_some() {
                    let mut val = validator::Validator::load(explicit.as_deref())
                        .expect("Windows SDK / LARP_DXIL dxil.dll validator should load");
                    val.validate(&mut container)
                        .expect("dxil.dll should validate TraceRayInline shader");
                }
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn ray_valid_clamps_negative_tmin_and_rejects_nan_or_negative_tmax_on_gpu() {
        check_ray_valid_on_gpu(true);
    }

    #[cfg(windows)]
    #[test]
    fn ray_valid_with_constant_zero_tmin_on_gpu() {
        check_ray_valid_on_gpu(false);
    }

    #[cfg(windows)]
    fn check_ray_valid_on_gpu(clamp_tmin: bool) {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        use windows::Win32::Graphics::Dxgi::*;
        use windows::core::Interface;

        use crate::emit::host::{GPU_TEST_LOCK, Host};

        fn open_device(warp: bool) -> Result<Host, String> {
            let err = |e: windows::core::Error| e.message().to_string();
            // SAFETY: standard DXGI/D3D12 device initialization with valid out pointers.
            unsafe {
                let factory: IDXGIFactory4 =
                    CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).map_err(err)?;
                let mut device: Option<ID3D12Device> = None;
                if warp {
                    let adapter = Host::warp_adapter(&factory)?;
                    D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).map_err(err)?;
                } else {
                    D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).map_err(err)?;
                    if let Some(made) = &device
                        && let Ok(adapter) =
                            factory.EnumAdapterByLuid::<IDXGIAdapter1>(made.GetAdapterLuid())
                        && let Ok(desc) = adapter.GetDesc1()
                        && (desc.Flags & 2 != 0
                            || (desc.VendorId == 0x1414 && desc.DeviceId == 0x8c))
                    {
                        return Err("the default device is the software adapter".to_owned());
                    }
                }
                let device = device.ok_or("no device")?;
                let mut sm =
                    D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL_6_6 };
                device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_SHADER_MODEL,
                        (&raw mut sm).cast(),
                        size_of_val(&sm) as u32,
                    )
                    .map_err(err)?;
                if sm.HighestShaderModel.0 < D3D_SHADER_MODEL_6_6.0 {
                    return Err(format!("SM {:#x} only", sm.HighestShaderModel.0));
                }
                Ok(Host { device })
            }
        }

        fn make_buffer(
            device: &ID3D12Device,
            bytes: u64,
            heap: D3D12_HEAP_TYPE,
            state: D3D12_RESOURCE_STATES,
        ) -> ID3D12Resource {
            let props = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: bytes,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: if heap == D3D12_HEAP_TYPE_DEFAULT {
                    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
                } else {
                    D3D12_RESOURCE_FLAG_NONE
                },
                ..Default::default()
            };
            let mut r: Option<ID3D12Resource> = None;
            // SAFETY: valid D3D12 resource description and output pointer.
            unsafe {
                device.CreateCommittedResource(
                    &props,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    state,
                    None,
                    &mut r,
                )
            }
            .expect("CreateCommittedResource");
            r.expect("buffer")
        }

        fn transition(
            r: &ID3D12Resource,
            from: D3D12_RESOURCE_STATES,
            to: D3D12_RESOURCE_STATES,
        ) -> D3D12_RESOURCE_BARRIER {
            D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        // SAFETY: borrowed pointer outlived by the command list execution.
                        pResource: unsafe { std::mem::transmute_copy(r) },
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: from,
                        StateAfter: to,
                    }),
                },
            }
        }

        let (shader, _) = build_ray_valid_shader(clamp_tmin);
        let ray_case = |tmin: f32, tmax: f32, origin: [f32; 3], dir: [f32; 3]| -> [u32; 8] {
            [
                tmin.to_bits(),
                tmax.to_bits(),
                origin[0].to_bits(),
                origin[1].to_bits(),
                origin[2].to_bits(),
                dir[0].to_bits(),
                dir[1].to_bits(),
                dir[2].to_bits(),
            ]
        };
        #[derive(Clone, Copy)]
        enum ExpectTmin {
            Any,
            Exact(u32),
            IfValidZero { raw_tmax: u32 },
        }
        let cases: &[(&str, [u32; 8], Option<u32>, ExpectTmin)] = &[
            (
                "negative_tmin_valid_clamps_to_zero",
                ray_case(-1.0, 10.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(0),
            ),
            (
                "negative_tmin_negative_tmax_invalid",
                ray_case(-1.0, -0.5, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Exact(0),
            ),
            (
                "nan_tmin_rejected_despite_fmax",
                ray_case(f32::NAN, 10.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Any,
            ),
            (
                "negative_nan_tmin_rejected",
                ray_case(f32::from_bits(0xFFC0_0000), 1.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Any,
            ),
            (
                "snan_tmin_rejected",
                ray_case(f32::from_bits(0x7F80_0001), 1.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Any,
            ),
            (
                "nan_tmax_rejected",
                ray_case(0.5, f32::NAN, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Exact(0.5f32.to_bits()),
            ),
            (
                "nan_tmax_negative_tmin_rejected",
                ray_case(-1.0, f32::NAN, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Exact(0),
            ),
            (
                "snan_tmax_rejected",
                ray_case(0.5, f32::from_bits(0x7F80_0001), [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Any,
            ),
            (
                "positive_tmin_gt_tmax_rejected",
                ray_case(2.0, 1.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Exact(2.0f32.to_bits()),
            ),
            (
                "tmin_eq_tmax_valid",
                ray_case(1.0, 1.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(1.0f32.to_bits()),
            ),
            (
                "negative_tmin_zero_tmax_valid",
                ray_case(-1.0, 0.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(0),
            ),
            (
                "negative_tmin_neg_zero_tmax_valid",
                ray_case(-1.0, f32::from_bits(0x8000_0000), [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(0),
            ),
            (
                "neg_zero_tmin_clamps_non_negative",
                ray_case(f32::from_bits(0x8000_0000), 0.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(0),
            ),
            (
                "negative_denorm_tmin_clamps_non_negative",
                ray_case(f32::from_bits(0x8000_0001), 1.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(0),
            ),
            (
                "positive_denorm_tmin_zero_tmax",
                ray_case(f32::from_bits(0x0000_0001), 0.0, [0.0; 3], [0.0, 0.0, 1.0]),
                None,
                ExpectTmin::IfValidZero { raw_tmax: 0 },
            ),
            (
                "positive_denorm_interval_preserved",
                ray_case(f32::from_bits(1), f32::from_bits(1), [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(1),
            ),
            (
                "reversed_positive_denorm_interval_rejected",
                ray_case(f32::from_bits(2), f32::from_bits(1), [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Exact(2),
            ),
            (
                "negative_denorm_tmax_rejected",
                ray_case(0.0, f32::from_bits(0x8000_0001), [0.0; 3], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Exact(0),
            ),
            (
                "neg_inf_tmin_clamps",
                ray_case(f32::NEG_INFINITY, 1.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(0),
            ),
            (
                // `FMax(0.0, +inf) = +inf` and `ole(+inf, +inf)` is true, so `(+inf, +inf)`
                // stays valid with `TMin = TMax = +inf`.
                "pos_inf_tmin_pos_inf_tmax",
                ray_case(f32::INFINITY, f32::INFINITY, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(f32::INFINITY.to_bits()),
            ),
            (
                "positive_tmin_preserved",
                ray_case(0.5, 1.0, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(0.5f32.to_bits()),
            ),
            (
                "positive_inf_tmax_remains_valid",
                ray_case(0.5, f32::INFINITY, [0.0; 3], [0.0, 0.0, 1.0]),
                Some(1),
                ExpectTmin::Exact(0.5f32.to_bits()),
            ),
            (
                "nan_origin_x_rejected",
                ray_case(0.5, 1.0, [f32::NAN, 0.0, 0.0], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Any,
            ),
            (
                "nan_origin_z_rejected",
                ray_case(0.5, 1.0, [0.0, 0.0, f32::NAN], [0.0, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Any,
            ),
            (
                "nan_direction_x_rejected",
                ray_case(0.5, 1.0, [0.0; 3], [f32::NAN, 0.0, 1.0]),
                Some(0),
                ExpectTmin::Any,
            ),
            (
                "nan_direction_y_rejected",
                ray_case(0.5, 1.0, [0.0; 3], [0.0, f32::NAN, 1.0]),
                Some(0),
                ExpectTmin::Any,
            ),
            (
                "nan_direction_z_rejected",
                ray_case(0.5, 1.0, [0.0; 3], [0.0, 0.0, f32::NAN]),
                Some(0),
                ExpectTmin::Any,
            ),
        ];

        let _lock = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::emit::buffer_tests::run_on_capable_backends(open_device, |label, host| {
            let (root, pso) = host.compute_pipeline(&shader)?;
            let device = &host.device;
            let got: Vec<[u32; 2]> = unsafe {
                let queue: ID3D12CommandQueue = device
                    .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                        Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                        ..Default::default()
                    })
                    .expect("queue");
                let alloc: ID3D12CommandAllocator = device
                    .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                    .expect("alloc");
                let list: ID3D12GraphicsCommandList = device
                    .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)
                    .expect("list");
                let target = make_buffer(
                    device,
                    64,
                    D3D12_HEAP_TYPE_DEFAULT,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                );
                let back = make_buffer(
                    device,
                    8 * cases.len() as u64,
                    D3D12_HEAP_TYPE_READBACK,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                );
                list.SetComputeRootSignature(&root);
                list.SetPipelineState(&pso);
                list.SetComputeRootUnorderedAccessView(1, target.GetGPUVirtualAddress());
                for (idx, (_, ud, _, _)) in cases.iter().enumerate() {
                    list.SetComputeRoot32BitConstants(0, 8, ud.as_ptr().cast(), 0);
                    list.Dispatch(1, 1, 1);
                    list.ResourceBarrier(&[transition(
                        &target,
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                    )]);
                    list.CopyBufferRegion(&back, 8 * idx as u64, &target, 0, 8);
                    list.ResourceBarrier(&[transition(
                        &target,
                        D3D12_RESOURCE_STATE_COPY_SOURCE,
                        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    )]);
                }
                list.Close().expect("close");
                queue.ExecuteCommandLists(&[Some(list.cast().expect("cast"))]);
                let fence: ID3D12Fence =
                    device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
                queue.Signal(&fence, 1).expect("signal");
                let start = std::time::Instant::now();
                while fence.GetCompletedValue() < 1 {
                    if let Err(e) = device.GetDeviceRemovedReason() {
                        panic!("{label}: device removed: {e}");
                    }
                    assert!(start.elapsed().as_secs() <= 30, "{label}: timeout");
                    std::thread::yield_now();
                }
                let mut p = std::ptr::null_mut();
                back.Map(0, None, Some(&mut p)).expect("map");
                let slice = std::slice::from_raw_parts(p.cast::<[u32; 2]>(), cases.len()).to_vec();
                back.Unmap(0, None);
                slice
            };
            for ((name, input, want_valid, want_tmin), [got_valid, got_tmin]) in cases.iter().zip(got) {
                if !clamp_tmin {
                    let tmax = f64::from(f32::from_bits(input[1]));
                    let finite = input[2..].iter().all(|&bits| f32::from_bits(bits).is_finite());
                    assert_eq!([got_valid, got_tmin], [u32::from(finite && tmax >= 0.0), 0], "{label}/{name}");
                    continue;
                }
                if let Some(want_valid) = want_valid {
                    assert_eq!(got_valid, *want_valid, "{label}/{name}: valid mismatch");
                }
                match *want_tmin {
                    ExpectTmin::Any => {}
                    ExpectTmin::Exact(want) => {
                        assert_eq!(got_tmin, want, "{label}/{name}: clamped tmin bits mismatch");
                    }
                    ExpectTmin::IfValidZero { raw_tmax } => {
                        if got_valid != 0 {
                            assert!(
                                f32::from_bits(got_tmin) <= f32::from_bits(raw_tmax)
                                    && (got_tmin & 0x8000_0000) == 0,
                                "{label}/{name}: valid ray got out-of-range clamped tmin {got_tmin:#x}"
                            );
                        }
                    }
                }
            }
            Ok(())
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
