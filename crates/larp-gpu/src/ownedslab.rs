//! Host copies of title memory outside the title's alias pool
//! (`crate::shadow`'s copies), placed in heaps shared by many.
//!
//! Each such copy was a committed buffer of its own. Making one is a call
//! into the kernel, 1 to 3 ms on an RTX 5060, on the title's render thread
//! that binds the view asking for it. A frame reset made about 210 of them
//! in one frame (190 to 370 ms of the reset's stall), and the world's entry
//! 2,320 (640 ms). Placing a buffer in a heap made already takes
//! microseconds.
//!
//! A copy is placed at the next free offset of the heap made last, and a
//! range is never placed twice: a heap is zeroed when it is made, so a copy
//! starts with zeroed bytes, as a committed buffer did. When a copy does not
//! fit, a new heap is made and the last one is let go here: each placed copy
//! holds its heap (`crate::poolheap::hold`), so a heap goes with the last
//! copy in it, after the card is done with that copy. A copy larger than
//! [`LARGEST`] is committed as before, and so is one whose heap or placement
//! the host refuses.
//!
//! **Two pools.** The copies in the card's memory that no CPU maps (of
//! memory the GPU owns, `Shadow::owned_copy`; of buffer objects,
//! `Shadow::uploaded_copy`) are placed in heaps of the card's memory
//! ([`place`]). Mirrored copies of title buffers (`shadow::mirrored`), which
//! the CPU maps and fills, are placed in heaps of the PC's memory mapped
//! write-back ([`place_shared`]), the memory `Host::shared_buffer` commits
//! one in. Each pool has its own heaps and counts, so its own bound below:
//! the one never holds the other back. The card's budget (`crate::cardmem`)
//! sees the first pool's heaps in the card's use, as it saw their committed
//! copies, and the second's not at all.
//!
//! **What heaps keep.** A copy that lives on keeps its whole heap, with the
//! ranges of copies gone before it. So the bytes of the copies alive
//! (`Counts::live`) and of the heaps they keep (`Counts::kept`) are
//! counted, and a heap is made only while the heaps kept, with it, stay
//! within twice the copies alive and [`SLACK`] ([`may_grow`]). Past that a
//! copy is committed on its own until copies are let go. So the heaps
//! kept never pass twice the most bytes of copies alive at once, the slack
//! and the heap being filled; a committed buffer each kept the bytes alive.
//!
//! **No heap is made under a pool's lock.** A copy that finds no room in the
//! heap placed in, nor a heap made ahead, has its heap made with the lock let
//! go, where one may be made, and the pool is looked at again
//! ([`Slabs::install`]): another placement may have made a heap and placed in
//! it meanwhile, a heap made ahead may have come, or the bound been reached.
//! The heap made is then let go unused, after the lock. Meanwhile the heap
//! placed in stays, for the placements of other threads; with no heap to be
//! made, it stays for smaller copies.
//!
//! **`LARP_COPIES_PLACED`.** No heap of the card's pool is made on the thread
//! that places a copy: the next heap is made ahead by `crate::ahead`'s thread
//! ([`make_ahead`]), asked for when the heap placed in is three quarters
//! used, at the start, and by a copy that finds no room (it is committed, as
//! before, and the heap placed in stays for smaller copies). The bound above
//! holds for the heap made ahead too (an admission test, checked before
//! each). A heap made after an owned copy's miss takes no budget, as when it
//! was made inline; the others are held against the card's budget for copies
//! while they are made (`crate::cardmem::reserve`). Without the switch, or
//! without its thread, the placing thread makes the heap, as above; buffer
//! objects' copies are placed either way. The mirrored copies' heaps are made
//! by the placing thread always.
//!
//! **Lock order.** A pool's lock ([`DEFAULT_SLABS`], [`SHARED_SLABS`]) is a
//! leaf: under it only the counts' atomics are touched; no other lock is
//! taken, no heap is made or let go (one let go may be the last reference to
//! it, and its release waits in the driver), and nothing is asked of
//! `crate::ahead` (its asks take no lock, and are made after it all the
//! same). The two pools' locks are never held together. A copy is placed
//! with no lock of `crate::shadow`'s table held (a copy is made with it let
//! go). [`make_ahead`] takes the card's budget's lock (`crate::cardmem`'s
//! `LOOK`: the reservation, its commit or its return) with no pool lock held,
//! and holds no lock while the heap is made.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_CPU_PAGE_PROPERTY_WRITE_BACK, D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_CUSTOM, D3D12_HEAP_TYPE_DEFAULT, D3D12_MEMORY_POOL_L0,
    ID3D12Heap,
};

/// The bytes of a heap.
const HEAP: u64 = 16 << 20;
/// The largest copy placed: one heap holds 16 of them at least.
const LARGEST: u64 = 1 << 20;
/// A buffer's placement alignment.
const ALIGN: u64 = 1 << 16;
/// What the heaps kept may hold past twice the copies alive.
const SLACK: u64 = 64 << 20;

/// The bytes of copies placed and alive, and of the heaps that hold them
/// (with the one placed in now, and the one made ahead).
#[derive(Default)]
struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
}

/// The card's pool's counts ([`place`]).
static DEFAULT_COUNTS: Counts = Counts {
    live: AtomicU64::new(0),
    kept: AtomicU64::new(0),
};

/// The shared pool's counts ([`place_shared`]).
static SHARED_COUNTS: Counts = Counts {
    live: AtomicU64::new(0),
    kept: AtomicU64::new(0),
};

/// A heap's share of `Counts::kept`, given back when the last copy in it
/// and the heap's turn as the one placed in are over.
struct Book {
    counts: &'static Counts,
}

impl Drop for Book {
    fn drop(&mut self) {
        self.counts.kept.fetch_sub(HEAP, Relaxed);
    }
}

/// A copy's place: kept with the copy, it counts the copy's bytes as alive
/// and its heap as kept until the copy is let go.
pub(crate) struct Placed {
    book: Arc<Book>,
    bytes: u64,
}

impl Drop for Placed {
    fn drop(&mut self) {
        self.book.counts.live.fetch_sub(self.bytes, Relaxed);
    }
}

/// Where in a heap whose next free offset is `next` a buffer of `size`
/// bytes goes (the offset, and the next free one after it); `None` if it
/// does not fit.
fn fit(next: u64, size: u64) -> Option<(u64, u64)> {
    let at = next.checked_next_multiple_of(ALIGN)?;
    let end = at.checked_add(size.checked_next_multiple_of(ALIGN)?)?;
    (end <= HEAP).then_some((at, end))
}

/// Whether one more heap may be made for a copy of `size` bytes, with
/// `live` bytes of copies alive and `kept` bytes of heaps kept.
fn may_grow(live: u64, kept: u64, size: u64) -> bool {
    kept.saturating_add(HEAP)
        <= live
            .saturating_add(size)
            .saturating_mul(2)
            .saturating_add(SLACK)
}

/// The heap placed in now, and its next free offset.
struct Now<H> {
    heap: H,
    next: u64,
    book: Arc<Book>,
}

/// The heaps of one pool copies are placed in, of `H` (a host heap; a
/// stand-in in the tests).
struct Slabs<H> {
    counts: &'static Counts,
    now: Option<Now<H>>,
    /// `LARP_COPIES_PLACED`: the heap made ahead (`crate::ahead`), counted in
    /// `kept` from its install by its book.
    next: Option<(H, Arc<Book>)>,
    /// The early ask (the heap placed in three quarters used) was made for
    /// this `now`.
    early_asked: bool,
    /// A copy of each kind did not fit and nothing was ahead, since the last
    /// heap made ahead was installed.
    missed_owned: bool,
    missed_uploaded: bool,
}

/// Whose copy is placed in the card's pool: of memory the GPU owns
/// (`Shadow::owned_copy`), or of a buffer object (`Shadow::uploaded_copy`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CopyKind {
    Owned,
    Uploaded,
}

/// Whether a placement asks for a heap made ahead, and how: an owned copy's
/// miss may skip a back-off for a refused budget (`ahead::want_now`): its heap
/// takes no budget, as when it was made on the placing thread.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ask {
    No,
    Plain,
    Now,
}

/// What a placement that finds no room (in the heap placed in, nor a heap
/// made ahead) does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Miss {
    /// `LARP_COPIES_PLACED` with its thread: the copy, of this kind, is
    /// committed and asks for a heap made ahead.
    Ask(CopyKind),
    /// The placing thread makes a heap, with the pool's lock let go, where
    /// one may be made ([`Slabs::install`]).
    Make,
}

/// What a placement gave: the heap, the offset and the place to keep with
/// the copy (`None`: commit it on its own); the heap placed in before, if it
/// was let go, to drop once the lock is let go (it may be the last reference
/// to the heap, and its release waits in the driver); the ask for a heap
/// made ahead; and, with [`Miss::Make`], whether the caller is to make a heap
/// with the lock let go and install it.
struct Placing<H> {
    placed: Option<(H, u64, Placed)>,
    gone: Option<H>,
    ask: Ask,
    make: bool,
}

impl<H> Placing<H> {
    const NONE: Self = Placing { placed: None, gone: None, ask: Ask::No, make: false };
}

impl<H: Clone> Slabs<H> {
    /// A pool with no heap, counted in `counts`.
    const fn new(counts: &'static Counts) -> Self {
        Slabs {
            counts,
            now: None,
            next: None,
            early_asked: false,
            missed_owned: false,
            missed_uploaded: false,
        }
    }

    /// Whether a heap may be made, by the copies alive and the heaps kept.
    fn may_grow(&self) -> bool {
        may_grow(self.counts.live.load(Relaxed), self.counts.kept.load(Relaxed), ALIGN)
    }

    /// The early ask: once per `now`, when it is three quarters used and
    /// nothing is ahead.
    fn early_ask(&mut self) -> Ask {
        let late = self.now.as_ref().is_some_and(|n| n.next * 4 > HEAP * 3);
        if !self.early_asked && self.next.is_none() && late && self.may_grow() {
            self.early_asked = true;
            Ask::Plain
        } else {
            Ask::No
        }
    }

    /// `bytes` (on [`ALIGN`]) at the next free offset of the heap placed in,
    /// if they fit there.
    fn in_now(&mut self, bytes: u64) -> Option<(H, u64, Placed)> {
        let counts = self.counts;
        let n = self.now.as_mut()?;
        let (at, end) = fit(n.next, bytes)?;
        n.next = end;
        counts.live.fetch_add(bytes, Relaxed);
        Some((n.heap.clone(), at, Placed { book: n.book.clone(), bytes }))
    }

    /// `heap`, its share of the heaps kept counted already by `book`, takes
    /// the place of the heap placed in, and `bytes` (on [`ALIGN`], at most
    /// [`LARGEST`]: they fit a fresh heap) are placed at its start. The heap
    /// placed in before is handed back, to drop once the lock is let go; its
    /// book goes now (an atomic) if no copy holds it.
    fn take_over(&mut self, heap: H, book: Arc<Book>, bytes: u64) -> ((H, u64, Placed), Option<H>) {
        let gone = self.now.take().map(|n| n.heap);
        self.counts.live.fetch_add(bytes, Relaxed);
        let placed = Placed { book: book.clone(), bytes };
        self.now = Some(Now { heap: heap.clone(), next: bytes, book });
        self.early_asked = false;
        ((heap, 0, placed), gone)
    }

    /// A heap and an offset in it, never placed before, for a buffer of
    /// `size` bytes; no placement for a copy to commit on its own. No heap is
    /// made here.
    ///
    /// A copy that does not fit the heap placed in goes to the heap made
    /// ahead, if there is one. Else, by `miss`: with [`Miss::Ask`]
    /// (`LARP_COPIES_PLACED` and its thread) it is committed and asks for a
    /// heap made ahead; with [`Miss::Make`] the caller is told to make one
    /// with the lock let go, where one may be made (`make`). Either way the
    /// heap placed in stays, for smaller copies, until a new one takes its
    /// place.
    fn try_place(&mut self, size: u64, miss: Miss) -> Placing<H> {
        let mut out = Placing::NONE;
        if size == 0 || size > LARGEST {
            return out;
        }
        let bytes = size.next_multiple_of(ALIGN);
        let ahead = matches!(miss, Miss::Ask(_));
        if let Some(placed) = self.in_now(bytes) {
            out.placed = Some(placed);
            if ahead {
                out.ask = self.early_ask();
            }
            return out;
        }
        // The heap made ahead takes over; the last is let go (after the lock).
        if let Some((heap, book)) = self.next.take() {
            let (placed, gone) = self.take_over(heap, book, bytes);
            (out.placed, out.gone) = (Some(placed), gone);
            if ahead {
                out.ask = self.early_ask();
            }
            return out;
        }
        match miss {
            Miss::Ask(kind) => {
                // A miss is noted (and asks) only where a heap may be made: one noted past the
                // bound would later exempt a heap of the other kind from its gate.
                if self.may_grow() {
                    match kind {
                        CopyKind::Owned => self.missed_owned = true,
                        CopyKind::Uploaded => self.missed_uploaded = true,
                    }
                    out.ask = if kind == CopyKind::Owned { Ask::Now } else { Ask::Plain };
                } else {
                    (self.missed_owned, self.missed_uploaded) = (false, false);
                }
            }
            Miss::Make => {
                out.make = may_grow(self.counts.live.load(Relaxed), self.counts.kept.load(Relaxed), bytes);
            }
        }
        out
    }

    /// The heap [`Slabs::try_place`] told the caller to make for `size`
    /// bytes, made with the lock let go: the pool is looked at again. The
    /// copy goes to the heap placed in if another placement made a heap with
    /// room and placed in it meanwhile, else to a heap made ahead meanwhile
    /// (counted in the heaps kept, and against the budget, already); `heap`
    /// is then not wanted. Else `heap` takes the place of the heap placed in,
    /// if a heap may still be made; if not (the bound reached meanwhile), the
    /// copy is committed, `heap` is not wanted, and the heap placed in stays.
    /// A heap not wanted is handed back (the second), as the heap let go is,
    /// to drop once the lock is let go.
    fn install(&mut self, size: u64, heap: H) -> (Placing<H>, Option<H>) {
        let mut out = Placing::NONE;
        if size == 0 || size > LARGEST {
            return (out, Some(heap));
        }
        let bytes = size.next_multiple_of(ALIGN);
        if let Some(placed) = self.in_now(bytes) {
            out.placed = Some(placed);
            return (out, Some(heap));
        }
        if let Some((ahead, book)) = self.next.take() {
            let (placed, gone) = self.take_over(ahead, book, bytes);
            (out.placed, out.gone) = (Some(placed), gone);
            return (out, Some(heap));
        }
        if !may_grow(self.counts.live.load(Relaxed), self.counts.kept.load(Relaxed), bytes) {
            return (out, Some(heap));
        }
        self.counts.kept.fetch_add(HEAP, Relaxed);
        let book = Arc::new(Book { counts: self.counts });
        let (placed, gone) = self.take_over(heap, book, bytes);
        (out.placed, out.gone) = (Some(placed), gone);
        (out, None)
    }
}

/// A placement in the pool `slabs` ([`Slabs::try_place`]); for
/// [`Miss::Make`] the heap `make` gives, made with the lock let go, is
/// installed ([`Slabs::install`]). The heaps let go and not wanted are
/// dropped here, after the lock. Gives the placement, the ask for a heap
/// made ahead, and whether a heap made here was not wanted.
fn place_in<H: Clone>(
    slabs: &Mutex<Slabs<H>>,
    size: u64,
    miss: Miss,
    make: impl FnOnce() -> Option<H>,
) -> (Option<(H, u64, Placed)>, Ask, bool) {
    let lock = || slabs.lock().unwrap_or_else(|e| e.into_inner());
    let Placing { placed, gone, ask, make: to_make } = lock().try_place(size, miss);
    drop(gone);
    if !to_make {
        return (placed, ask, false);
    }
    // Made with the lock let go: the placements of other threads go on in
    // the heap placed in meanwhile (the host's `CreateHeap` takes the
    // kernel's time, as a committed buffer's did).
    let Some(heap) = make() else { return (None, ask, false) };
    let (then, unwanted) = lock().install(size, heap);
    let not_wanted = unwanted.is_some();
    drop(then.gone);
    drop(unwanted);
    (then.placed, ask, not_wanted)
}

/// The card's pool: copies of memory the GPU owns and of buffer objects.
static DEFAULT_SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs::new(&DEFAULT_COUNTS));

/// The shared pool: mirrored copies of title buffers.
static SHARED_SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs::new(&SHARED_COUNTS));

fn slabs() -> std::sync::MutexGuard<'static, Slabs<ID3D12Heap>> {
    DEFAULT_SLABS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A heap of the card's memory and an offset in it, never placed before,
/// for a buffer of `size` bytes of `kind`, and the place to keep with the
/// copy; `None` for a copy to commit on its own.
///
/// `LARP_OWNED_SLAB=0` commits the owned copies only ([`takes`]). With
/// `LARP_COPIES_PLACED` and its thread no heap is made here ([`make_ahead`]);
/// else one is, with the pool's lock let go.
pub(crate) fn place(size: u64, kind: CopyKind) -> Option<(ID3D12Heap, u64, Placed)> {
    if !takes(kind, on) {
        return None;
    }
    let miss = if crate::perf_flags::copies_placed() && crate::ahead::running() {
        Miss::Ask(kind)
    } else {
        Miss::Make
    };
    let (placed, ask, not_wanted) = place_in(&DEFAULT_SLABS, size, miss, make_inline);
    // After the lock: asking takes no lock.
    match ask {
        Ask::Now => {
            crate::ahead::want_now(crate::ahead::Job::CopiesHeap);
        }
        Ask::Plain => {
            crate::ahead::want(crate::ahead::Job::CopiesHeap);
        }
        Ask::No => {}
    }
    if not_wanted {
        crate::ahead::count(crate::ahead::counter::COPY_HEAP_SURPLUS);
    }
    placed
}

/// A heap of the PC's memory the CPU maps write-back (as
/// `Host::shared_buffer`'s) and an offset in it, never placed before, for a
/// mirrored copy's buffer of `size` bytes, and the place to keep with the
/// copy; `None` for a copy to commit on its own. A heap is made here, with
/// the pool's lock let go, where none has room.
pub(crate) fn place_shared(size: u64) -> Option<(ID3D12Heap, u64, Placed)> {
    place_in(&SHARED_SLABS, size, Miss::Make, make_shared).0
}

/// Why a heap is made ahead, and so whether it is held against the card's
/// budget: a heap after an owned copy's miss is not (it was made on the
/// placing thread with no budget before; a committed copy would take the
/// same bytes); the others are, whole, while being made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reason {
    OwnedMiss,
    UploadedMiss,
    Prewarm,
    Early,
}

impl<H: Clone> Slabs<H> {
    /// Why a heap is to be made ahead now, if one is: none while one is
    /// ahead; none past the bound of the heaps kept (the miss flags then
    /// cleared: no miss is left to exempt a heap later); none for an ask
    /// already answered (a heap installed and taken up since, the heap placed
    /// in not yet three quarters used).
    fn wanted(&mut self) -> Option<Reason> {
        if self.next.is_some() {
            return None;
        }
        if !self.may_grow() {
            (self.missed_owned, self.missed_uploaded) = (false, false);
            return None;
        }
        match &self.now {
            _ if self.missed_owned => Some(Reason::OwnedMiss),
            _ if self.missed_uploaded => Some(Reason::UploadedMiss),
            None => Some(Reason::Prewarm),
            Some(n) if n.next * 4 > HEAP * 3 => Some(Reason::Early),
            Some(_) => None,
        }
    }
}

impl Reason {
    fn counter(self) -> usize {
        use crate::ahead::counter::*;
        match self {
            Reason::OwnedMiss => COPY_HEAP_OWNED_MISS,
            Reason::UploadedMiss => COPY_HEAP_UPLOADED_MISS,
            Reason::Prewarm => COPY_HEAP_PREWARM,
            Reason::Early => COPY_HEAP_EARLY,
        }
    }
}

/// Set while the budget refuses heaps made ahead, so that a refusal is
/// counted once (its retries apart).
static REFUSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `crate::ahead`'s job: the next heap of the card's pool, made ahead and
/// installed as `next`, if one is still wanted and may be made.
///
/// After a buffer object's copy missed, early, and at the start, a heap is
/// held against the card's budget while it is made
/// (`crate::cardmem::reserve`); a refusal waits but at the start, where the
/// ask is let go. After an owned copy's miss, only the bound of the heaps
/// kept applies, as before.
pub(crate) fn make_ahead() -> crate::ahead::Step {
    use crate::ahead::Step;
    use crate::cardmem::Reserve;
    let Some(reason) = slabs().wanted() else { return Step::Done };
    let reservation = if reason == Reason::OwnedMiss {
        None
    } else {
        // A refusal waits (the ask kept) after a miss and early on (`wanted` says early only
        // while the heap placed in is past three quarters, so the retries end with an install, a
        // miss or the bound); at the start it is let go. Without figures nothing is waited for:
        // the copies are committed as before, and the next miss asks again.
        let wait = if reason == Reason::Prewarm { Step::Done } else { Step::Later };
        match crate::cardmem::reserve(HEAP) {
            Reserve::Granted(r) => Some(r),
            Reserve::NoFigures => {
                crate::ahead::count(crate::ahead::counter::COPY_NO_FIGURES);
                return Step::Done;
            }
            Reserve::Refused => {
                crate::ahead::count(if REFUSING.swap(true, Relaxed) {
                    crate::ahead::counter::COPY_REFUSED_RETRIES
                } else {
                    crate::ahead::counter::COPY_REFUSED
                });
                return wait;
            }
        }
    };
    // (`reservation` is given back if this returns or unwinds before the commit.)
    let Some(heap) = make_default() else { return Step::Failed };
    let surplus = {
        let mut s = slabs();
        if s.next.is_some() {
            Some(heap)
        } else {
            let counts = s.counts;
            counts.kept.fetch_add(HEAP, Relaxed);
            s.next = Some((heap, Arc::new(Book { counts })));
            (s.missed_owned, s.missed_uploaded) = (false, false);
            None
        }
    };
    match surplus {
        None => {
            if let Some(r) = reservation {
                r.commit();
            }
            REFUSING.store(false, Relaxed);
            crate::ahead::count(reason.counter());
        }
        Some(heap) => {
            drop(reservation);
            drop(heap);
            crate::ahead::count(crate::ahead::counter::COPY_HEAP_SURPLUS);
        }
    }
    Step::Done
}

/// [`make_default`] on the placing thread (without `LARP_COPIES_PLACED` or
/// its thread), counted.
fn make_inline() -> Option<ID3D12Heap> {
    crate::ahead::count(crate::ahead::counter::COPY_HEAP_INLINE);
    make_default()
}

/// Whether a copy of `kind` is placed here at all: an owned copy while
/// `owned_slab` ([`on`], asked only for one); a buffer object's copy always.
fn takes(kind: CopyKind, owned_slab: impl FnOnce() -> bool) -> bool {
    match kind {
        CopyKind::Owned => owned_slab(),
        CopyKind::Uploaded => true,
    }
}

/// `LARP_OWNED_SLAB=0` (or `off`/`false`/`no`): every owned copy committed
/// on its own, as before (rdna2-hybrid valve for A/B; read once).
fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("LARP_OWNED_SLAB").is_ok_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
        });
        tracing::info!(on, "owned copies: small ones placed in shared heaps (LARP_OWNED_SLAB)");
        on
    })
}

/// A heap of the card's pool, at the priority its committed copies have
/// (`Host::uav_buffer`'s).
fn make_default() -> Option<ID3D12Heap> {
    make_heap(
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        crate::residency::Priority::Elevated,
        &DEFAULT_COUNTS,
        &DEFAULT_SAID,
        "host copies of title memory",
    )
}

/// A heap of the shared pool: the PC's memory, mapped write-back, at the
/// priority its committed copies have (`Host::shared_buffer`'s).
fn make_shared() -> Option<ID3D12Heap> {
    make_heap(
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        },
        crate::residency::Priority::Low,
        &SHARED_COUNTS,
        &SHARED_SAID,
        "host copies of mirrored title buffers (shared)",
    )
}

/// Per pool: whether a refused heap was said already, so each pool says so
/// once.
static DEFAULT_SAID: std::sync::Once = std::sync::Once::new();
static SHARED_SAID: std::sync::Once = std::sync::Once::new();

/// A heap of [`HEAP`] bytes of `properties` for buffers only, counted in the
/// copies' pool (`crate::hostmem`), at residency `priority`; `counts` and
/// `label` say which pool's.
fn make_heap(
    properties: D3D12_HEAP_PROPERTIES,
    priority: crate::residency::Priority,
    counts: &Counts,
    said: &'static std::sync::Once,
    label: &'static str,
) -> Option<ID3D12Heap> {
    let host = crate::host::host()?;
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP,
        Properties: properties,
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let making = std::time::Instant::now();
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    larp_core::hitches::add_since(larp_core::hitches::Counter::HeapsMade, larp_core::hitches::Counter::HeapMakeUs, making);
    let Some(heap) = made.as_ref().ok().and(heap) else {
        said.call_once(|| {
            tracing::warn!(error = ?made.err(), "host copies: no heap to place them in ({label}): each is made on its own (said once)")
        });
        return None;
    };
    crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
    crate::residency::set_heap(&host.device, &heap, priority);
    crate::host::name(&heap, || label.to_owned());
    tracing::debug!(
        live_mb = counts.live.load(Relaxed) >> 20,
        kept_mb = (counts.kept.load(Relaxed) + HEAP) >> 20,
        "host copies: a heap made ({label})"
    );
    Some(heap)
}

#[cfg(test)]
impl<H: Clone> Slabs<H> {
    /// The pool of the card's copies with no heap (its counts are the
    /// process's: a test gives its own).
    const EMPTY: Self = Slabs::new(&DEFAULT_COUNTS);

    /// [`place_in`] on a pool the test holds: [`Slabs::try_place`], with
    /// [`Miss::Ask`] of `kind` if `ahead`, else [`Miss::Make`], whose heap
    /// `make` gives is installed at once ([`Slabs::install`]); a heap not
    /// wanted is dropped.
    fn place(&mut self, size: u64, kind: CopyKind, make: impl FnOnce() -> Option<H>, ahead: bool) -> Placing<H> {
        let out = self.try_place(size, if ahead { Miss::Ask(kind) } else { Miss::Make });
        if !out.make {
            return out;
        }
        match make() {
            Some(heap) => self.install(size, heap).0,
            None => Placing { make: false, ..out },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts() -> &'static Counts {
        Box::leak(Box::default())
    }

    #[test]
    fn copies_are_placed_one_after_another_on_64_kib() {
        assert_eq!(fit(0, 1), Some((0, ALIGN)));
        assert_eq!(fit(ALIGN, 3 * ALIGN), Some((ALIGN, 4 * ALIGN)));
        assert_eq!(fit(ALIGN + 1, ALIGN), Some((2 * ALIGN, 3 * ALIGN)));
    }

    #[test]
    fn a_copy_that_does_not_fit_asks_for_a_new_heap() {
        assert_eq!(fit(HEAP - ALIGN, ALIGN), Some((HEAP - ALIGN, HEAP)));
        assert_eq!(fit(HEAP - ALIGN, ALIGN + 1), None);
        assert_eq!(fit(HEAP, 1), None);
        assert_eq!(fit(u64::MAX - 1, ALIGN), None);
    }

    /// `LARP_OWNED_SLAB=0` commits the owned copies only: a buffer object's copy is placed
    /// whatever it says, and does not read it.
    #[test]
    fn the_owned_slab_switch_gates_owned_copies_only() {
        assert!(takes(CopyKind::Owned, || true));
        assert!(!takes(CopyKind::Owned, || false));
        assert!(takes(CopyKind::Uploaded, || false));
        assert!(takes(CopyKind::Uploaded, || unreachable!("LARP_OWNED_SLAB read for a buffer object's copy")));
    }

    #[test]
    fn the_largest_copy_fits_a_fresh_heap_many_times() {
        const { assert!(LARGEST <= HEAP / 16) };
        assert_eq!(fit(0, LARGEST), Some((0, LARGEST)));
    }

    #[test]
    fn copies_and_heaps_are_counted_until_let_go() {
        let c = counts();
        let mut slabs = Slabs::<u32> { counts: c, ..Slabs::EMPTY };
        let a = slabs.place(1, CopyKind::Owned, || Some(1), false).placed.unwrap();
        let b = slabs.place(ALIGN + 1, CopyKind::Owned, || unreachable!(), false).placed.unwrap();
        assert_eq!((a.0, a.1, b.0, b.1), (1, 0, 1, ALIGN));
        assert_eq!(
            (c.live.load(Relaxed), c.kept.load(Relaxed)),
            (3 * ALIGN, HEAP)
        );
        assert!(slabs.place(LARGEST + 1, CopyKind::Owned, || unreachable!(), false).placed.is_none());
        drop((a, b));
        assert_eq!(c.live.load(Relaxed), 0);
        // The heap placed in now is still kept.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        slabs.now = None;
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// Installs a heap made ahead, as `make_ahead` does.
    fn install(slabs: &mut Slabs<u32>, heap: u32) {
        slabs.counts.kept.fetch_add(HEAP, Relaxed);
        slabs.next = Some((heap, Arc::new(Book { counts: slabs.counts })));
        (slabs.missed_owned, slabs.missed_uploaded) = (false, false);
    }

    /// Ahead, no heap is made by a placement: a miss with nothing ahead is committed, asks (an
    /// owned copy's urgently), and keeps the heap placed in for smaller copies.
    #[test]
    fn ahead_a_miss_commits_and_asks() {
        let c = counts();
        let mut slabs = Slabs::<u32> { counts: c, ..Slabs::EMPTY };
        let first = slabs.place(1, CopyKind::Uploaded, || unreachable!(), true);
        assert!(first.placed.is_none());
        assert_eq!(first.ask, Ask::Plain);
        assert!(slabs.missed_uploaded && !slabs.missed_owned);
        let owned = slabs.place(1, CopyKind::Owned, || unreachable!(), true);
        assert_eq!(owned.ask, Ask::Now);
        assert!(slabs.missed_owned);
        // A heap is installed; the next copy takes it, and the flags were cleared.
        install(&mut slabs, 7);
        let p = slabs.place(LARGEST, CopyKind::Uploaded, || unreachable!(), true);
        assert_eq!(p.placed.as_ref().map(|p| (p.0, p.1)), Some((7, 0)));
        assert!(p.gone.is_none());
        assert!(!slabs.missed_owned && !slabs.missed_uploaded);
        // Fill most of it: a large copy misses, and a small one still fits the heap kept.
        let mut alive = vec![p.placed.unwrap().2];
        for _ in 0..14 {
            alive.push(slabs.place(LARGEST, CopyKind::Uploaded, || unreachable!(), true).placed.unwrap().2);
        }
        // 64 KiB left.
        alive.push(slabs.place(LARGEST - ALIGN, CopyKind::Uploaded, || unreachable!(), true).placed.unwrap().2);
        let miss = slabs.place(LARGEST, CopyKind::Uploaded, || unreachable!(), true);
        assert!(miss.placed.is_none());
        let small = slabs.place(ALIGN, CopyKind::Uploaded, || unreachable!(), true);
        assert_eq!(small.placed.as_ref().map(|p| p.0), Some(7));
    }

    /// The early ask is made once per heap placed in, three quarters on, and again for the next.
    #[test]
    fn ahead_the_early_ask_is_once_per_heap() {
        let c = counts();
        let mut slabs = Slabs::<u32> { counts: c, ..Slabs::EMPTY };
        install(&mut slabs, 1);
        let mut asks = 0;
        let mut alive = Vec::new();
        for _ in 0..16 {
            let p = slabs.place(LARGEST, CopyKind::Uploaded, || unreachable!(), true);
            asks += (p.ask == Ask::Plain) as u32;
            alive.push(p.placed.unwrap().2);
        }
        assert_eq!(asks, 1);
        // The next heap: its first copy displaces heap 1 (handed back) and the ask is armed again.
        install(&mut slabs, 2);
        let p = slabs.place(LARGEST, CopyKind::Uploaded, || unreachable!(), true);
        assert_eq!(p.gone, Some(1));
        assert!(!slabs.early_asked);
    }

    /// A miss after a refused or failed refill asks again: no latch stops it.
    #[test]
    fn ahead_a_miss_asks_again_after_a_refusal() {
        let c = counts();
        let mut slabs = Slabs::<u32> { counts: c, ..Slabs::EMPTY };
        assert_eq!(slabs.place(1, CopyKind::Uploaded, || unreachable!(), true).ask, Ask::Plain);
        // (The worker was refused: nothing installed.)
        assert_eq!(slabs.place(1, CopyKind::Uploaded, || unreachable!(), true).ask, Ask::Plain);
        // Past the bound of the heaps kept, nothing is asked.
        c.kept.store(4 * HEAP + SLACK, Relaxed);
        assert_eq!(slabs.place(1, CopyKind::Uploaded, || unreachable!(), true).ask, Ask::No);
        c.kept.store(0, Relaxed);
    }

    /// Which reason a heap is made for, if one is.
    #[test]
    fn the_reason_of_a_heap() {
        let mut slabs = Slabs::<u32> { counts: counts(), ..Slabs::EMPTY };
        assert_eq!(slabs.wanted(), Some(Reason::Prewarm));
        slabs.missed_uploaded = true;
        assert_eq!(slabs.wanted(), Some(Reason::UploadedMiss));
        slabs.missed_owned = true;
        assert_eq!(slabs.wanted(), Some(Reason::OwnedMiss));
        (slabs.missed_owned, slabs.missed_uploaded) = (false, false);
        // One ahead: none.
        install(&mut slabs, 1);
        assert_eq!(slabs.wanted(), None);
        // Taken up: an ask queued meanwhile finds the heap barely used, and makes none.
        let mut alive = vec![slabs.place(ALIGN, CopyKind::Owned, || unreachable!(), true).placed.unwrap().2];
        assert_eq!(slabs.wanted(), None);
        // Three quarters on: early.
        while slabs.now.as_ref().is_some_and(|n| n.next * 4 <= HEAP * 3) {
            alive.push(slabs.place(LARGEST, CopyKind::Owned, || unreachable!(), true).placed.unwrap().2);
        }
        assert_eq!(slabs.wanted(), Some(Reason::Early));
    }

    /// A miss past the bound of the heaps kept notes nothing: a later miss of the other kind gets
    /// its own reason (and gate), not the first one's.
    #[test]
    fn a_miss_past_the_bound_leaves_no_stale_reason() {
        let c = counts();
        let mut slabs = Slabs::<u32> { counts: c, ..Slabs::EMPTY };
        c.kept.store(4 * HEAP + SLACK, Relaxed);
        let owned = slabs.place(1, CopyKind::Owned, || unreachable!(), true);
        assert_eq!(owned.ask, Ask::No);
        assert!(!slabs.missed_owned);
        c.kept.store(0, Relaxed);
        let uploaded = slabs.place(1, CopyKind::Uploaded, || unreachable!(), true);
        assert_eq!(uploaded.ask, Ask::Plain);
        assert_eq!(slabs.wanted(), Some(Reason::UploadedMiss));
        // And the worker, finding the bound reached, clears the misses noted.
        slabs.missed_owned = true;
        c.kept.store(4 * HEAP + SLACK, Relaxed);
        assert_eq!(slabs.wanted(), None);
        assert!(!slabs.missed_owned && !slabs.missed_uploaded);
        c.kept.store(0, Relaxed);
    }

    /// The heap let go for a new one comes back to the caller (to be
    /// dropped after the lock); its share of the heaps kept goes at once.
    /// Where no new heap may be made, the heap placed in stays (for
    /// smaller copies) and nothing is handed back.
    #[test]
    fn the_heap_let_go_is_handed_back() {
        let c = counts();
        let mut slabs = Slabs::<u32> { counts: c, ..Slabs::EMPTY };
        let first = slabs.place(LARGEST, CopyKind::Owned, || Some(1), false);
        assert!(first.gone.is_none());
        let (_, _, keep) = first.placed.unwrap();
        // Fill heap 1, then one more: heap 2 is made and heap 1 handed back.
        let mut alive = vec![keep];
        while slabs.now.as_ref().is_some_and(|n| fit(n.next, LARGEST).is_some()) {
            alive.push(slabs.place(LARGEST, CopyKind::Owned, || unreachable!(), false).placed.unwrap().2);
        }
        let second = slabs.place(LARGEST, CopyKind::Owned, || Some(2), false);
        assert_eq!(second.gone, Some(1));
        assert_eq!(second.placed.as_ref().map(|p| (p.0, p.1)), Some((2, 0)));
        drop(alive);
        drop(second);
        // Heap 1 had no copy left: only heap 2 is kept.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        // No new heap may be made (nothing alive, the bound reached): no heap
        // is made, the copy is committed, and heap 2 stays.
        c.kept.store(4 * HEAP + SLACK, Relaxed);
        while slabs.now.as_ref().is_some_and(|n| fit(n.next, LARGEST).is_some()) {
            drop(slabs.place(LARGEST, CopyKind::Owned, || unreachable!(), false));
        }
        let refused = slabs.place(LARGEST, CopyKind::Owned, || unreachable!(), false);
        assert!(refused.placed.is_none());
        assert!(refused.gone.is_none());
        assert_eq!(slabs.now.as_ref().map(|n| n.heap), Some(2));
        assert!(slabs.place(ALIGN, CopyKind::Owned, || unreachable!(), false).placed.is_none());
        c.kept.store(HEAP, Relaxed);
    }

    /// Two placements miss at once and each makes a heap with the lock let go: the first
    /// installed takes its copy, and the second places in it and hands its own heap back, unused
    /// and never counted, to drop after the lock. A heap made while the bound was reached
    /// meanwhile is handed back too, and the heap placed in stays (upstream #5400's test, on
    /// this pool).
    #[test]
    fn heaps_made_unlocked_at_once_keep_the_first_installed_and_now_when_capped() {
        let c = counts();
        let slabs = Mutex::new(Slabs::<u32>::new(c));
        // Two threads miss at once: each is told to make a heap.
        assert!(slabs.lock().unwrap().try_place(ALIGN, Miss::Make).make);
        assert!(slabs.lock().unwrap().try_place(ALIGN, Miss::Make).make);
        let mut g = slabs.lock().unwrap();
        let (first, unwanted) = g.install(ALIGN, 101);
        assert_eq!(first.placed.as_ref().map(|p| (p.0, p.1)), Some((101, 0)));
        assert!(unwanted.is_none() && first.gone.is_none());
        // The second finds heap 101 in place and places there; 202 comes back.
        let (second, unwanted) = g.install(ALIGN, 202);
        assert_eq!(second.placed.as_ref().map(|p| (p.0, p.1)), Some((101, ALIGN)));
        assert!(second.gone.is_none());
        assert_eq!(unwanted, Some(202));
        assert_eq!((c.live.load(Relaxed), c.kept.load(Relaxed)), (2 * ALIGN, HEAP));
        drop(g);

        // The bound reached while the heap was made: the heap placed in (full) stays, and the
        // heap made comes back unused.
        c.kept.fetch_add(HEAP, Relaxed);
        let full = Now { heap: 303, next: HEAP, book: Arc::new(Book { counts: c }) };
        let mut capped = Slabs::<u32> { now: Some(full), ..Slabs::new(c) };
        c.kept.store(2 * c.live.load(Relaxed) + SLACK, Relaxed);
        let miss = capped.try_place(ALIGN, Miss::Make);
        assert!(miss.placed.is_none() && !miss.make);
        assert_eq!(capped.now.as_ref().map(|n| n.heap), Some(303));
        let (late, unwanted) = capped.install(ALIGN, 404);
        assert!(late.placed.is_none() && late.gone.is_none());
        assert_eq!(unwanted, Some(404));
        assert_eq!(capped.now.as_ref().map(|n| n.heap), Some(303));
        drop((first, second));
        c.kept.store(2 * HEAP, Relaxed);
    }

    /// The card's pool and the shared pool count apart: each static pool has counts of its own,
    /// and a placement in one pool moves its counts alone (shown on pools the test holds, the
    /// statics' counts being the process's).
    #[test]
    fn the_card_and_shared_pools_keep_independent_counts() {
        assert!(std::ptr::eq(slabs().counts, &DEFAULT_COUNTS));
        assert!(std::ptr::eq(
            SHARED_SLABS.lock().unwrap_or_else(|e| e.into_inner()).counts,
            &SHARED_COUNTS
        ));
        assert!(!std::ptr::eq(&DEFAULT_COUNTS, &SHARED_COUNTS));
        let (card, shared) = (counts(), counts());
        let card_slabs = Mutex::new(Slabs::<u32>::new(card));
        let shared_slabs = Mutex::new(Slabs::<u32>::new(shared));
        let (got, ask, not_wanted) = place_in(&shared_slabs, ALIGN, Miss::Make, || Some(77));
        let got = got.unwrap();
        assert_eq!((got.0, got.1, ask, not_wanted), (77, 0, Ask::No, false));
        assert_eq!((card.live.load(Relaxed), card.kept.load(Relaxed)), (0, 0));
        assert_eq!((shared.live.load(Relaxed), shared.kept.load(Relaxed)), (ALIGN, HEAP));
        // The shared pool past its bound (no heap may be made for it) holds the card's pool back
        // in nothing.
        shared.kept.store(4 * HEAP + SLACK, Relaxed);
        let no_room = Mutex::new(Slabs::<u32>::new(shared));
        assert!(place_in(&no_room, ALIGN, Miss::Make, || unreachable!()).0.is_none());
        let on_card = place_in(&card_slabs, ALIGN, Miss::Make, || Some(1)).0.unwrap();
        assert_eq!((on_card.0, on_card.1), (1, 0));
        assert_eq!((card.live.load(Relaxed), card.kept.load(Relaxed)), (ALIGN, HEAP));
        shared.kept.store(HEAP, Relaxed);
        drop((got, on_card));
        drop((card_slabs, shared_slabs));
        assert_eq!((card.live.load(Relaxed), card.kept.load(Relaxed)), (0, 0));
        assert_eq!((shared.live.load(Relaxed), shared.kept.load(Relaxed)), (0, 0));
    }

    /// `LARP_COPIES_PLACED`'s heaps made ahead and the heaps the placing thread makes unlocked
    /// meet in one pool (the switch off, or its thread gone, while one was ahead): a heap ahead
    /// is taken before one is made, and a heap made unlocked gives way to one installed ahead
    /// meanwhile, which is counted in the heaps kept and against the card's budget already; the
    /// heap made is handed back, never counted. Without the thread a buffer object's copy that
    /// finds no room has a heap made, as an owned one, not committed.
    #[test]
    fn a_heap_made_unlocked_gives_way_to_one_made_ahead() {
        let c = counts();
        let mut slabs = Slabs::<u32>::new(c);
        let first = slabs.try_place(LARGEST, Miss::Make);
        assert!(first.make && first.placed.is_none() && first.ask == Ask::No);
        // Heap 7 installed ahead while heap 5 was made.
        install(&mut slabs, 7);
        let (p, unwanted) = slabs.install(LARGEST, 5);
        assert_eq!(p.placed.as_ref().map(|p| (p.0, p.1)), Some((7, 0)));
        assert!(p.gone.is_none() && slabs.next.is_none());
        assert_eq!(unwanted, Some(5));
        assert_eq!(c.kept.load(Relaxed), HEAP);
        let mut alive = vec![p.placed.unwrap().2];
        while slabs.now.as_ref().is_some_and(|n| fit(n.next, LARGEST).is_some()) {
            alive.push(slabs.place(LARGEST, CopyKind::Uploaded, || unreachable!(), false).placed.unwrap().2);
        }
        // Heap 7 full, heap 9 ahead: taken with no heap made, heap 7 handed back.
        install(&mut slabs, 9);
        let p = slabs.place(LARGEST, CopyKind::Uploaded, || unreachable!(), false);
        assert_eq!(p.placed.as_ref().map(|p| (p.0, p.1)), Some((9, 0)));
        assert_eq!(p.gone, Some(7));
        // Heap 7 is kept by its copies alone, heap 9 by its own and as the one placed in.
        assert_eq!(c.kept.load(Relaxed), 2 * HEAP);
        drop(alive);
        assert_eq!(c.kept.load(Relaxed), HEAP);
    }

    /// A range let go is never placed again, in either pool: the copies let go (their buffers
    /// retired once the card is done with them, `crate::host::retire`, or held meanwhile by an
    /// early send, `crate::host::heap_early`) leave their ranges behind, and the next copy goes
    /// after them, in the heap placed in or a new one, made zeroed. So no copy is placed over
    /// bytes a submission may still read or write.
    #[test]
    fn a_range_let_go_is_never_placed_again() {
        for miss in [Miss::Make, Miss::Ask(CopyKind::Uploaded)] {
            let slabs = Mutex::new(Slabs::<u32>::new(counts()));
            if miss != Miss::Make {
                install(&mut slabs.lock().unwrap(), 1);
            }
            let a = place_in(&slabs, ALIGN, miss, || Some(1)).0.unwrap();
            assert_eq!((a.0, a.1), (1, 0));
            drop(a);
            let mut at = Vec::new();
            for _ in 0..HEAP / ALIGN {
                if let Some((heap, offset, placed)) = place_in(&slabs, ALIGN, miss, || Some(2)).0 {
                    at.push((heap, offset));
                    drop(placed);
                }
            }
            assert_eq!(at.first(), Some(&(1, ALIGN)), "{miss:?}");
            assert!(!at.contains(&(1, 0)), "{miss:?}");
            let mut seen = at.clone();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), at.len(), "a range placed twice: {miss:?}");
        }
    }

    /// Places 200,000 copies of 64 KiB, the `n`th let go `life(n)` copies
    /// later (never for `None`), and checks after each that the heaps kept
    /// stay within twice the most copies alive so far, the slack and the
    /// heap being filled. Returns the copies placed, those left to commit,
    /// and the bytes of copies alive and of heaps kept at the end. With
    /// `ahead`, no heap is made by a placement; an ask is answered at once,
    /// as the thread of memory made ahead would, where `wanted` says so.
    fn churn(life: impl Fn(u32) -> Option<u32>, ahead: bool) -> (u32, u32, u64, u64) {
        let c = counts();
        let mut slabs = Slabs::<u32> { counts: c, ..Slabs::EMPTY };
        let mut alive: std::collections::BTreeMap<u32, Vec<Placed>> = Default::default();
        let mut forever = Vec::new();
        let (mut placed, mut committed, mut most) = (0, 0, 0);
        for n in 0..200_000u32 {
            alive.remove(&n);
            let p = slabs.place(ALIGN, CopyKind::Owned, || Some(n), ahead);
            if p.ask != Ask::No && slabs.wanted().is_some() {
                install(&mut slabs, n);
            }
            match p.placed {
                Some((_, _, p)) => {
                    placed += 1;
                    match life(n) {
                        Some(l) => alive.entry(n + l.max(1)).or_default().push(p),
                        None => forever.push(p),
                    }
                }
                None => committed += 1,
            }
            let (live, kept) = (c.live.load(Relaxed), c.kept.load(Relaxed));
            most = most.max(live);
            assert!(
                kept <= 2 * most + SLACK + HEAP,
                "kept {kept} most alive {most} at {n}"
            );
        }
        (
            placed,
            committed,
            c.live.load(Relaxed),
            c.kept.load(Relaxed),
        )
    }

    /// Copies let go after a few hundred others, as a frame's are: all are
    /// placed.
    #[test]
    fn short_lived_copies_are_all_placed() {
        let (placed, committed, _, kept) = churn(|n| Some(200 + n % 300), false);
        assert_eq!((placed, committed), (200_000, 0));
        // The copies of about two heaps alive at the end.
        assert!(kept <= 3 * HEAP, "kept {kept}");
        // Ahead: only the first copy (no heap yet) is committed; the heap ahead
        // is counted too, so up to one more is kept.
        let (placed, committed, _, kept) = churn(|n| Some(200 + n % 300), true);
        assert_eq!((placed, committed), (199_999, 1));
        assert!(kept <= 4 * HEAP, "kept {kept}");
    }

    /// Lifetimes from one copy to about 100,000, spread: the heaps kept stay
    /// within the bound, and every copy is placed or committed.
    #[test]
    fn staggered_lifetimes_stay_within_the_bound() {
        for ahead in [false, true] {
            let (placed, committed, _, _) = churn(|n| Some(n.wrapping_mul(2_654_435_761) % 100_000), ahead);
            assert_eq!(placed + committed, 200_000);
        }
    }

    /// One copy in seven kept for good pins every heap: past the bound the
    /// rest are committed on their own, and the heaps kept stay within it.
    #[test]
    fn copies_kept_for_good_fall_back_to_their_own_buffers() {
        for ahead in [false, true] {
            let (placed, committed, _, _) = churn(|n| (n % 7 != 0).then_some(300), ahead);
            assert!(
                placed > 0 && committed > 0,
                "placed {placed} committed {committed} ahead {ahead}"
            );
        }
    }

    /// The debug layer's stored messages of severity warning or worse, as
    /// text; the queue is emptied.
    fn warnings_or_worse(queue: &windows::Win32::Graphics::Direct3D12::ID3D12InfoQueue) -> Vec<String> {
        use windows::Win32::Graphics::Direct3D12::{D3D12_MESSAGE, D3D12_MESSAGE_SEVERITY_WARNING};
        let mut said = Vec::new();
        // SAFETY: each message is read into a buffer of the size the queue
        // reports, then the queue is emptied.
        unsafe {
            for i in 0..queue.GetNumStoredMessages() {
                let mut size = 0;
                if queue.GetMessage(i, None, &mut size).is_err() || size == 0 {
                    continue;
                }
                let mut buffer = vec![0u64; size.div_ceil(8)];
                let message = buffer.as_mut_ptr().cast::<D3D12_MESSAGE>();
                if queue.GetMessage(i, Some(message), &mut size).is_ok() {
                    let m = &*message;
                    if m.Severity.0 <= D3D12_MESSAGE_SEVERITY_WARNING.0 {
                        let text = std::slice::from_raw_parts(m.pDescription, m.DescriptionByteLength);
                        said.push(format!("{}: {}", m.Severity.0, String::from_utf8_lossy(text).trim_end_matches('\0')));
                    }
                }
            }
            queue.ClearStoredMessages();
        }
        said
    }

    /// Copies placed in both pools, as `crate::shadow` places them
    /// (`uploaded_copy`: a device-local unordered-access buffer;
    /// `mirrored`: a mapped `WRITE_BACK` L0 buffer), held by their heaps,
    /// past more than one heap each, then let go out of order: the debug
    /// layer says nothing. Run alone: the host is made with the debug layer
    /// on, and the pools' counts are the process's. The card's pool's heaps
    /// are made by the placing thread here (`LARP_COPIES_PLACED=0`), so that
    /// every placement has one; a heap made ahead is made alike
    /// ([`make_default`]). (Upstream #5400's test.)
    #[test]
    #[ignore = "requires D3D12 with the debug layer (Graphics Tools); run alone"]
    fn placed_copies_of_both_pools_draw_no_debug_layer_message() {
        use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
        use windows::core::Interface;
        // SAFETY: set before the host is made, on the one test thread that uses it.
        unsafe {
            std::env::set_var("LARP_D3D12_DEBUG", "1");
            std::env::set_var("LARP_COPIES_PLACED", "0");
        }
        let host = crate::host::host().expect("a D3D12 host");
        let queue: windows::Win32::Graphics::Direct3D12::ID3D12InfoQueue =
            host.device.cast().expect("the debug layer's messages");
        let _ = warnings_or_worse(&queue);
        let sizes = [ALIGN, 300 << 10, LARGEST, 5 << 10, 700 << 10];
        let (mut default_heaps, mut shared_heaps) = (Vec::new(), Vec::new());
        let mut copies: Vec<(ID3D12Resource, Placed)> = Vec::new();
        for i in 0..48 {
            let size = sizes[i % sizes.len()];
            let (heap, offset, placed) = place(size, CopyKind::Uploaded).expect("a default heap");
            let buffer = host.uav_buffer_from(&heap, offset, size).expect("a placed buffer");
            assert!(crate::poolheap::hold(&buffer, &heap));
            if !default_heaps.iter().any(|h: &ID3D12Heap| h.as_raw() == heap.as_raw()) {
                default_heaps.push(heap.clone());
            }
            copies.push((buffer, placed));

            let (heap, offset, placed) = place_shared(size).expect("a shared heap");
            let (buffer, data) = host.shared_buffer_from(&heap, offset, size).expect("a placed mapped buffer");
            assert!(crate::poolheap::hold(&buffer, &heap));
            // SAFETY: the mapping covers `size` bytes; a heap's range is
            // zeroed when made and never placed twice.
            unsafe {
                assert_eq!(*data, 0, "a fresh range starts zeroed");
                std::ptr::write_bytes(data, i as u8 + 1, size as usize);
                assert_eq!(*data.add(size as usize - 1), i as u8 + 1);
            }
            if !shared_heaps.iter().any(|h: &ID3D12Heap| h.as_raw() == heap.as_raw()) {
                shared_heaps.push(heap.clone());
            }
            copies.push((buffer, placed));
        }
        assert!(default_heaps.len() > 1, "the copies did not pass one default heap");
        assert!(shared_heaps.len() > 1, "the copies did not pass one shared heap");
        // The heaps live on only in the copies that hold them.
        drop(default_heaps);
        drop(shared_heaps);
        assert_eq!(warnings_or_worse(&queue), Vec::<String>::new(), "placing");
        // Out of order: every third, then the rest from the back.
        let mut rest = Vec::new();
        for (i, copy) in copies.into_iter().enumerate() {
            if i % 3 == 0 {
                drop(copy);
            } else {
                rest.push(copy);
            }
        }
        while let Some(copy) = rest.pop() {
            drop(copy);
        }
        assert_eq!(warnings_or_worse(&queue), Vec::<String>::new(), "letting go");
        // SAFETY: the device made above.
        assert!(unsafe { host.device.GetDeviceRemovedReason() }.is_ok());
        // The control, last: a placement off 64 KiB, which the layer reports.
        let (heap, offset, _placed) = place(ALIGN, CopyKind::Uploaded).expect("a default heap");
        assert!(host.uav_buffer_from(&heap, offset + 256, ALIGN).is_none());
        assert!(!warnings_or_worse(&queue).is_empty(), "the debug layer is not on: the test told nothing");
    }
}
