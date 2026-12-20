//! Right-to-left line breaks for the Arabic game text (`crate::gametext`).
//!
//! The pack's strings are stored as they look: shaped, the last word on the
//! left. The title's text boxes (Scaleform) wrap from the left, so a string
//! wider than its box gets its end on the first line and its start on the
//! second, and a box that cuts long text puts its `...` over the start of
//! the sentence. One hook on the function that lays a box out
//! (title+0xeb3c40, Scaleform's `DocView::Format`) puts that right:
//!
//! 1. the title lays the box out; with one line per paragraph and nothing
//!    cut, that is the result and nothing else happens;
//! 2. else it lays the box out again with each paragraph in reading order:
//!    the lines then break where they should, and the glyphs' widths say
//!    how much fits;
//! 3. each line is turned to how it looks, on its own, and the box is laid
//!    out a last time with those lines: the spaces inside a line go as
//!    no-break spaces, so it breaks where step 2 did. Where the box cuts
//!    the text, the cut mark stands at the left end of the last line that
//!    shows and nothing follows it, so the title adds no mark of its own.
//!
//! Lines the title sets to the left then end together on the right, within
//! the width of the widest: the text takes the room it took, so what stands
//! behind or beside it still fits.
//!
//! The paragraphs' own text and styles are in place again before the hook
//! returns: only the laid out lines differ. Text without shaped
//! Arabic, text being typed and boxes that shrink their text are the
//! title's own, untouched. Should the last layout not break as planned, the
//! title's is used.
//!
//! What the title's structures hold was read from its code and compared
//! with text boxes of the running game.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

/// `DocView::Format(view)`.
pub const FORMAT_RVA: usize = 0x0eb_3c40;
/// push r15; push r14; push r13; push r12; push rsi; push rdi; push rbp;
/// push rbx; sub rsp, 0xb58.
pub const FORMAT_CODE: &[u8] =
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x58, 0x0B, 0, 0];
/// The whole pushes of it the detour displaces.
const DISPLACED: usize = 6;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// Boxes laid out right to left, and those left as the title had them
/// because the last layout did not break as planned.
static DONE: AtomicU64 = AtomicU64::new(0);
static GIVEN_UP: AtomicU64 = AtomicU64::new(0);

/// How many boxes were laid out right to left so far.
pub fn boxes() -> u64 {
    DONE.load(Relaxed)
}

/// Places the hook.
///
/// # Safety
/// `base` is the mapped title image of `size` bytes; no title thread runs
/// yet.
pub unsafe fn place(base: usize, size: usize) -> Result<(), String> {
    if FORMAT_RVA + FORMAT_CODE.len() > size {
        return Err("the image is smaller than the site".into());
    }
    let site = base + FORMAT_RVA;
    // SAFETY: inside the mapped image (checked above).
    if unsafe { std::slice::from_raw_parts(site as *const u8, FORMAT_CODE.len()) } != FORMAT_CODE {
        return Err("the code is not as expected".into());
    }
    // SAFETY: the bytes are whole pushes (checked above); the caller's
    // promise for the rest.
    unsafe { larp_loader::detour(site, &FORMAT_CODE[..DISPLACED], &[], format as *const () as usize, &ORIGINAL) }
        .map_err(|e| e.to_string())
}

unsafe extern "system" fn format(view: *mut u8) -> usize {
    type Original = unsafe extern "system" fn(*mut u8) -> usize;
    // SAFETY: the detour stored the original, with this signature, before
    // the title could call here.
    let original: Original = unsafe { std::mem::transmute(ORIGINAL.load(Relaxed)) };
    // SAFETY: the title's own call, once or more, with its own argument.
    unsafe { lay_out(view, |view| original(view)) }
}

// The title's structures (bytes from each one's start).
const VIEW_DOCUMENT: usize = 0x10;
const VIEW_EDITOR: usize = 0x20;
const VIEW_LINES: usize = 0x50;
const VIEW_FIRST_LINE: usize = 0x70;
/// The box less its borders: left, top, right, bottom (f32, 1/20 pixel).
const VIEW_BOX: usize = 0x80;
const VIEW_LINES_FLAGS: usize = 0x94;
const VIEW_CUT_MARK: usize = 0xC4;
/// Bit 2 several lines, bit 3 word wrap.
const VIEW_WRAP: usize = 0x14E;
/// Bits 4 and 5: shrink the text to its box.
const VIEW_SHRINK: usize = 0x151;
/// Bit 4: cut long text with [`VIEW_CUT_MARK`].
const VIEW_CUT: usize = 0x152;
/// Bit 1: lay every paragraph out again.
const VIEW_STALE: usize = 0x153;

const DOCUMENT_PARAGRAPHS: usize = 0x18;

const PARAGRAPH_FORMAT: usize = 0x18;
const PARAGRAPH_RUNS: usize = 0x20;
const PARAGRAPH_START: usize = 0x38;
const PARAGRAPH_ID: usize = 0x40;

/// A paragraph format's margins (four u16, pixels) and its flags (bits 9 and
/// 10 the alignment).
const FORMAT_MARGINS: usize = 0x18;
const FORMAT_FLAGS: usize = 0x24;
const ALIGN_MASK: u32 = 3 << 9;
const ALIGN_LEFT: u32 = 0;
const ALIGN_RIGHT: u32 = 1 << 9;

const LINE_X: usize = 0x0C;

const SPACE: u16 = 0x20;
const NO_BREAK_SPACE: u16 = 0xA0;

/// More than any box holds; past these the memory is not what it should be.
const MOST_PARAGRAPHS: usize = 1024;
const MOST_CHARACTERS: usize = 16384;
const MOST_LINES: usize = 4096;

/// # Safety
/// `at` is readable for a `T`.
unsafe fn get<T: Copy>(at: usize) -> T {
    // SAFETY: the caller's promise; any alignment.
    unsafe { (at as *const T).read_unaligned() }
}

/// # Safety
/// `at` is writable for a `T`.
unsafe fn put<T: Copy>(at: usize, value: T) {
    // SAFETY: the caller's promise; any alignment.
    unsafe { (at as *mut T).write_unaligned(value) }
}

/// A presentation form, as the shaped pack's text is made of.
pub fn shaped(c: u16) -> bool {
    matches!(c, 0xFB50..=0xFDFF | 0xFE70..=0xFEFC)
}

/// Arabic that is not a digit: no left-to-right stretch goes across it.
fn arabic(c: u16) -> bool {
    shaped(c) || matches!(c, 0x600..=0x65F | 0x66A..=0x6FF)
}

/// What a line's edge is measured to: nothing is drawn for the others.
fn drawn(c: u16) -> bool {
    c > SPACE && c != NO_BREAK_SPACE
}

/// A letter or digit that reads left to right inside Arabic text.
pub fn left_to_right(c: u16) -> bool {
    matches!(c, 0x30..=0x39 | 0x41..=0x5A | 0x61..=0x7A | 0xC0..=0xD6 | 0xD8..=0xF6 | 0xF8..=0x24F | 0x370..=0x52F | 0x660..=0x669)
}

/// The order that turns a line from how it looks to how it reads, or back
/// (twice is the line itself): the last character first, with each stretch
/// from a left-to-right letter to the last one before any Arabic kept as it
/// is.
pub fn turned(line: &[u16]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..line.len()).rev().collect();
    let mut i = 0;
    while i < order.len() {
        if !left_to_right(line[order[i]]) {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        for j in i + 1..order.len() {
            let c = line[order[j]];
            if arabic(c) {
                break;
            }
            if left_to_right(c) {
                end = j + 1;
            }
        }
        order[i..end].reverse();
        i = end;
    }
    order
}

/// One character of a text to lay out, and the character of the paragraph
/// whose style it takes.
type Styled = (u16, usize);

/// A stretch of one style, as the title's array holds it.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
struct Run {
    at: i64,
    len: u64,
    style: usize,
}

/// A paragraph of a box.
struct Paragraph {
    at: usize,
    id: u32,
    start: usize,
    text: Vec<u16>,
    /// The text less its end marks.
    body: usize,
    /// The style of each character; empty when one style covers them all.
    styles: Vec<usize>,
    format: usize,
    arabic: bool,
}

impl Paragraph {
    /// # Safety
    /// `at` is one of the title's paragraphs.
    unsafe fn read(at: usize) -> Option<Paragraph> {
        // SAFETY: the caller's promise; the lengths are checked against
        // what a text box can hold.
        unsafe {
            let (text, len) = (get::<usize>(at), get::<usize>(at + 8));
            if len > MOST_CHARACTERS || (text == 0 && len != 0) {
                return None;
            }
            let text: Vec<u16> = (0..len).map(|i| get(text + i * 2)).collect();
            let body = text.iter().rposition(|&c| c >= SPACE).map_or(0, |i| i + 1);
            let (runs, count) = (get::<usize>(at + PARAGRAPH_RUNS), get::<usize>(at + PARAGRAPH_RUNS + 8));
            if count > len || (runs == 0 && count != 0) {
                return None;
            }
            let runs: Vec<Run> = (0..count).map(|i| get(runs + i * size_of::<Run>())).collect();
            let whole = runs.len() == 1 && runs[0].at == 0 && runs[0].len >= len as u64;
            let styles = if whole { Vec::new() } else { styles(&runs, len).unwrap_or_default() };
            let arabic = (whole || !styles.is_empty()) && text[..body].iter().filter(|&&c| shaped(c)).count() > 1;
            Some(Paragraph {
                at,
                id: get(at + PARAGRAPH_ID),
                start: get(at + PARAGRAPH_START),
                text,
                body,
                styles,
                format: get(at + PARAGRAPH_FORMAT),
                arabic,
            })
        }
    }

    /// The text in reading order, its end marks at the end.
    fn reading(&self) -> Vec<Styled> {
        let tail = (self.body..self.text.len()).map(|i| (self.text[i], i));
        turned(&self.text[..self.body]).into_iter().map(|i| (self.text[i], i)).chain(tail).collect()
    }

    /// Nothing to see, at the same length.
    fn blank(&self) -> Vec<Styled> {
        self.text.iter().enumerate().map(|(i, &c)| (if i < self.body { SPACE } else { c }, i)).collect()
    }

    /// Just the cut mark, to learn its width, at the same length.
    fn marked(&self, mark: u16) -> Vec<Styled> {
        let mut text = self.blank();
        if let Some(first) = text.first_mut() {
            *first = (mark, turned(&self.text[..self.body])[0]);
        }
        text
    }
}

/// The style of each of `len` characters; `None` unless the runs cover them.
fn styles(runs: &[Run], len: usize) -> Option<Vec<usize>> {
    let mut styles = vec![0; len];
    for run in runs {
        let from = usize::try_from(run.at).ok()?;
        let to = from.checked_add(usize::try_from(run.len).ok()?)?.min(len);
        styles.get_mut(from..to)?.fill(run.style);
    }
    (!styles.contains(&0)).then_some(styles)
}

/// The runs of a text whose characters have these styles.
fn runs(styles: impl Iterator<Item = usize>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (i, style) in styles.enumerate() {
        match runs.last_mut() {
            Some(last) if last.style == style => last.len += 1,
            _ => runs.push(Run { at: i as i64, len: 1, style }),
        }
    }
    runs
}

/// A laid out line.
struct Line {
    at: usize,
    paragraph: u32,
    /// Its characters in the box's text.
    text: Range<usize>,
    /// Its lower edge.
    bottom: i64,
    /// The width of each of its characters.
    advances: Vec<i64>,
}

impl Line {
    /// # Safety
    /// `at` is one of the title's laid out lines.
    unsafe fn read(at: usize) -> Line {
        // SAFETY: the caller's promise. The top bit of the first word says
        // which of the title's two line layouts this is.
        unsafe {
            let wide = get::<i32>(at) >= 0;
            let (glyphs, from, len, paragraph) = if wide {
                (get::<u32>(at + 4) as usize, get::<u32>(at + 8) as usize, get::<u32>(at + 0x20) as usize, get(at + 0x1C))
            } else {
                let place = get::<u32>(at + 8);
                (usize::from(get::<u8>(at + 0x1C)), (place & 0xFF_FFFF) as usize, (place >> 24) as usize, get(at + 4))
            };
            let height = if wide { i64::from(get::<i32>(at + 0x18)) } else { i64::from(get::<u16>(at + 0x16)) };
            let len = len.min(MOST_CHARACTERS);
            let first = at + if wide { 0x2A } else { 0x1E };
            let mut advances = Vec::with_capacity(len);
            for i in 0..glyphs.min(MOST_CHARACTERS) {
                // Glyph, advance, characters (top 4 bits) and size, flags.
                let [_, advance, covers, flags] = get::<[u16; 4]>(first + i * 8);
                let advance = if flags & 0x40 != 0 { -i64::from(advance) } else { i64::from(advance) };
                for n in 0..covers >> 12 {
                    advances.push(if n == 0 { advance } else { 0 });
                }
            }
            advances.resize(len, 0);
            let y = i64::from(get::<i32>(at + 0x10));
            Line { at, paragraph, text: from..from + len, bottom: y + height, advances }
        }
    }

    /// Its characters in its paragraph, whose text has `len`.
    fn within(&self, start: usize, len: usize) -> Range<usize> {
        let from = self.text.start.saturating_sub(start).min(len);
        from..(from + self.text.len()).min(len)
    }

    /// How far it is drawn, when `text` are its characters.
    fn extent(&self, text: impl Iterator<Item = u16>) -> i64 {
        let (mut sum, mut extent) = (0, 0);
        for (c, advance) in text.zip(&self.advances) {
            sum += advance;
            if drawn(c) {
                extent = sum;
            }
        }
        extent
    }
}

/// A box's laid out lines.
///
/// # Safety
/// `view` is one of the title's text boxes, laid out.
unsafe fn lines(view: usize) -> Option<Vec<Line>> {
    // SAFETY: the caller's promise.
    unsafe {
        let (data, count) = (get::<usize>(view + VIEW_LINES), get::<usize>(view + VIEW_LINES + 8));
        if count > MOST_LINES || (data == 0 && count != 0) {
            return None;
        }
        Some((0..count).map(|i| Line::read(get(data + i * 8))).collect())
    }
}

/// The box as the title sees it after a layout.
struct Box_ {
    width: i64,
    height: i64,
    wraps: bool,
    mark: Option<u16>,
    all_shown: bool,
}

impl Box_ {
    /// # Safety
    /// `view` is one of the title's text boxes.
    unsafe fn read(view: usize) -> Box_ {
        // SAFETY: the caller's promise.
        unsafe {
            let [left, top, right, bottom] = get::<[f32; 4]>(view + VIEW_BOX);
            let mark = get::<u16>(view + VIEW_CUT_MARK);
            let cuts = get::<u8>(view + VIEW_CUT) & 0x10 != 0 && mark != 0 && get::<u32>(view + VIEW_FIRST_LINE) == 0;
            Box_ {
                width: (right - left) as i64,
                height: (bottom - top) as i64,
                wraps: get::<u8>(view + VIEW_WRAP) & 8 != 0,
                mark: cuts.then_some(mark),
                all_shown: get::<u8>(view + VIEW_LINES_FLAGS) & 4 != 0,
            }
        }
    }

    /// How many of `lines` show (the title's own test: the first always,
    /// then those that end inside the box, with a pixel to spare).
    fn shown(&self, lines: &[Line]) -> usize {
        if self.all_shown {
            return lines.len();
        }
        lines.iter().enumerate().position(|(i, l)| i > 0 && l.bottom > self.height + 20).unwrap_or(lines.len())
    }
}

/// The lines of `paragraph`, as ranges of its characters; `None` unless
/// they cover it in order.
fn ranges(paragraph: &Paragraph, lines: &[Line]) -> Option<Vec<Range<usize>>> {
    let mut next = 0;
    let mut ranges = Vec::new();
    for line in lines.iter().filter(|l| l.paragraph == paragraph.id) {
        let from = line.text.start.checked_sub(paragraph.start)?;
        if from != next {
            return None;
        }
        next = from + line.text.len();
        ranges.push(from..next);
    }
    (next == paragraph.text.len() && !ranges.is_empty()).then_some(ranges)
}

/// Where a paragraph's text is cut: in its line `line`, which with the mark
/// may be `room` wide.
struct Cut {
    line: usize,
    room: i64,
    mark: u16,
}

/// `text` (in reading order) as it should look when its lines are `ranges`,
/// at the same length: each line turned, its inner spaces no-break ones. A
/// cut line keeps the words that fit and its mark, and nothing comes after.
fn looking(text: &[Styled], body: usize, ranges: &[Range<usize>], advances: &[i64], cut: Option<&Cut>) -> Vec<Styled> {
    let mut out: Vec<Styled> = Vec::with_capacity(text.len());
    let line = |out: &mut Vec<Styled>, range: Range<usize>| {
        let characters: Vec<u16> = text[range.clone()].iter().map(|s| s.0).collect();
        out.extend(turned(&characters).into_iter().map(|i| {
            let (c, style) = text[range.start + i];
            (if c == SPACE { NO_BREAK_SPACE } else { c }, style)
        }));
    };
    let trimmed = |from: usize, to: usize| from + text[from..to].iter().rposition(|s| s.0 != SPACE).map_or(0, |i| i + 1);
    for (n, range) in ranges.iter().enumerate() {
        let (from, to) = (range.start.min(body), range.end.min(body));
        let mut end = trimmed(from, to);
        match cut.filter(|c| c.line == n) {
            None => {
                line(&mut out, from..end);
                out.extend_from_slice(&text[end..to]);
            }
            Some(cut) => {
                // A whole paragraph before the cut has no character to spare
                // for the mark: it gives its last word, too.
                while end > from && (end == body || advances[from..end].iter().sum::<i64>() > cut.room) {
                    end = match text[from..end].iter().rposition(|s| s.0 == SPACE) {
                        Some(space) => trimmed(from, from + space),
                        None => end - 1,
                    };
                }
                let style = text.get(end.max(from + 1) - 1).map_or(0, |s| s.1);
                out.push((cut.mark, style));
                line(&mut out, from..end);
                out.resize(body, (SPACE, style));
                break;
            }
        }
    }
    out.truncate(body);
    out.extend_from_slice(&text[body..]);
    out
}

/// Texts of ours in the title's paragraphs, theirs back when dropped.
struct Swapped {
    saved: Vec<(usize, usize, usize)>,
    _texts: Vec<Vec<u16>>,
    _runs: Vec<Vec<Run>>,
}

impl Swapped {
    fn new() -> Swapped {
        Swapped { saved: Vec::new(), _texts: Vec::new(), _runs: Vec::new() }
    }

    /// # Safety
    /// `at` is a field of one of the title's paragraphs, which outlives
    /// `self`.
    unsafe fn set(&mut self, at: usize, value: usize) {
        // SAFETY: the caller's promise.
        unsafe {
            self.saved.push((at, get(at), value));
            put(at, value);
        }
    }

    /// # Safety
    /// `paragraph` is still one of the title's, which outlives `self`.
    unsafe fn text(&mut self, paragraph: &Paragraph, text: &[Styled]) {
        debug_assert_eq!(text.len(), paragraph.text.len());
        let characters: Vec<u16> = text.iter().map(|s| s.0).chain([0]).collect();
        // SAFETY: the caller's promise; ours are kept until `drop`, which
        // puts the title's back first.
        unsafe { self.set(paragraph.at, characters.as_ptr() as usize) };
        self._texts.push(characters);
        if !paragraph.styles.is_empty() {
            let runs = runs(text.iter().map(|s| paragraph.styles[s.1]));
            // SAFETY: as above.
            unsafe {
                self.set(paragraph.at + PARAGRAPH_RUNS, runs.as_ptr() as usize);
                self.set(paragraph.at + PARAGRAPH_RUNS + 8, runs.len());
            }
            self._runs.push(runs);
        }
    }
}

impl Drop for Swapped {
    fn drop(&mut self) {
        for &(at, theirs, ours) in self.saved.iter().rev() {
            // SAFETY: as `set`; a field the title changed meanwhile is its
            // own again already.
            unsafe {
                if get::<usize>(at) == ours {
                    put(at, theirs);
                }
            }
        }
    }
}

/// Lays `view` out with `original` (the title's function), right to left
/// where its text is shaped Arabic; what `original` returned last.
///
/// # Safety
/// `view` is the title's text box and `original` its layout function.
unsafe fn lay_out(view: *mut u8, original: impl Fn(*mut u8) -> usize) -> usize {
    let result = original(view);
    // SAFETY: the caller's promise.
    unsafe { right_to_left(view as usize, || original(view)) }.unwrap_or(result)
}

/// The rest of [`lay_out`], after the title's own layout; `None` when that
/// one stands.
///
/// # Safety
/// As [`lay_out`]; `view` is laid out.
unsafe fn right_to_left(view: usize, original: impl Fn() -> usize) -> Option<usize> {
    // SAFETY (whole function): the caller's promise; the title's layout
    // function only reads the paragraphs, so they stay valid across calls.
    unsafe {
        let document = get::<usize>(view + VIEW_DOCUMENT);
        let wrap = get::<u8>(view + VIEW_WRAP);
        let shrinks = get::<u8>(view + VIEW_SHRINK) & 0x30 != 0 && wrap & 0xC != 0xC;
        if document == 0 || shrinks || get::<usize>(view + VIEW_EDITOR) != 0 {
            return None;
        }
        let (data, count) = (get::<usize>(document + DOCUMENT_PARAGRAPHS), get::<usize>(document + DOCUMENT_PARAGRAPHS + 8));
        if data == 0 || count > MOST_PARAGRAPHS {
            return None;
        }
        let paragraphs: Vec<Paragraph> = (0..count).map(|i| Paragraph::read(get(data + i * 8))).collect::<Option<_>>()?;
        if !paragraphs.iter().any(|p| p.arabic) {
            return None;
        }
        let of = |line: &Line| paragraphs.iter().position(|p| p.id == line.paragraph);
        let is_arabic = |line: &Line| of(line).is_some_and(|i| paragraphs[i].arabic);
        // How far a line is drawn when the paragraphs hold `texts`.
        let extent = |line: &Line, texts: &dyn Fn(usize, usize) -> u16| {
            of(line).map_or(0, |i| {
                let range = line.within(paragraphs[i].start, paragraphs[i].text.len());
                line.extent(range.map(|at| texts(i, at)))
            })
        };

        // 1. Is the title's own layout right already?
        let own = |i: usize, at: usize| paragraphs[i].text[at];
        let first = lines(view)?;
        let the_box = Box_::read(view);
        let shown = the_box.shown(&first);
        let too_wide = |width: i64| !the_box.wraps && width > the_box.width;
        let cut = the_box.mark.is_some()
            && (first[..shown].iter().any(|l| is_arabic(l) && too_wide(extent(l, &own)))
                || (shown > 0 && is_arabic(&first[shown - 1]) && first[shown..].iter().any(|l| extent(l, &own) > 0)));
        let several = first.iter().filter(|l| is_arabic(l) && extent(l, &own) > 0).count() > 1;
        if !cut && !(the_box.wraps && several) {
            return None;
        }

        let run = |texts: &dyn Fn(usize) -> Option<Vec<Styled>>| {
            let mut swapped = Swapped::new();
            for (i, p) in paragraphs.iter().enumerate() {
                if let Some(text) = texts(i) {
                    swapped.text(p, &text);
                }
            }
            put(view + VIEW_STALE, get::<u8>(view + VIEW_STALE) | 2);
            original()
        };
        let give_up = || {
            GIVEN_UP.fetch_add(1, Relaxed);
            Some(run(&|_| None))
        };

        // 2. In reading order: where the lines break, how wide it all is.
        let reading: Vec<Vec<Styled>> = paragraphs.iter().map(Paragraph::reading).collect();
        run(&|i| paragraphs[i].arabic.then(|| reading[i].clone()));
        let Some(read) = lines(view) else { return give_up() };
        let the_box = Box_::read(view);
        let shown = the_box.shown(&read);
        let mut breaks = Vec::with_capacity(paragraphs.len());
        for p in &paragraphs {
            match ranges(p, &read) {
                Some(r) => breaks.push(r),
                None => return give_up(),
            }
        }

        // Which paragraphs are cut, and in which of their lines.
        let now = |i: usize, at: usize| if paragraphs[i].arabic { reading[i][at].0 } else { paragraphs[i].text[at] };
        let mut cuts: Vec<Option<usize>> = vec![None; paragraphs.len()];
        let mut nothing_after = paragraphs.len();
        if the_box.mark.is_some() {
            for line in read[..shown].iter().filter(|l| is_arabic(l) && !the_box.wraps && extent(l, &now) > the_box.width) {
                if let Some(i) = of(line) {
                    cuts[i] = Some(0);
                }
            }
            if shown > 0 && is_arabic(&read[shown - 1]) && read[shown..].iter().any(|l| extent(l, &now) > 0) {
                if let Some(last) = of(&read[shown - 1]) {
                    cuts[last] = Some(read[..shown].iter().filter(|l| l.paragraph == paragraphs[last].id).count() - 1);
                    nothing_after = last + 1;
                }
            }
        }
        let margins = |p: &Paragraph| match p.format {
            0 => 0,
            format => get::<[u16; 4]>(format + FORMAT_MARGINS).iter().map(|&m| i64::from(m as i16).abs() * 20).sum::<i64>(),
        };
        let mut mark_width = 0;
        if let (Some(mark), Some(p)) = (the_box.mark, cuts.iter().position(Option::is_some)) {
            run(&|i| (i == p).then(|| paragraphs[p].marked(mark)));
            let lines = lines(view).unwrap_or_default();
            let line = lines.iter().find(|l| l.paragraph == paragraphs[p].id);
            mark_width = line.and_then(|l| l.advances.first().copied()).unwrap_or(0);
        }

        // 3. Each line as it looks.
        let texts: Vec<Vec<Styled>> = paragraphs
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if i >= nothing_after {
                    return p.blank();
                }
                if !p.arabic {
                    return p.text.iter().copied().zip(0..).collect();
                }
                let advances: Vec<i64> =
                    read.iter().filter(|l| l.paragraph == p.id).flat_map(|l| l.advances.iter().copied()).collect();
                let room = the_box.width - margins(p) - mark_width;
                let cut = cuts[i].zip(the_box.mark).map(|(line, mark)| Cut { line, room, mark });
                looking(&reading[i], p.body, &breaks[i], &advances, cut.as_ref())
            })
            .collect();
        let result = run(&|i| (paragraphs[i].arabic || i >= nothing_after).then(|| texts[i].clone()));

        // Did it break as planned?
        let Some(last) = lines(view) else { return give_up() };
        for (i, p) in paragraphs.iter().enumerate().filter(|(i, p)| p.arabic && *i < nothing_after) {
            let planned = &breaks[i];
            let as_planned = ranges(p, &last).is_some_and(|got| match cuts[i] {
                None => got == *planned,
                // The spaces after the cut may go on to lines of their own.
                Some(cut) => {
                    let end = texts[i].iter().rposition(|s| drawn(s.0)).map_or(0, |at| at + 1);
                    got.len() > cut && got[..cut] == planned[..cut] && got[cut].start == planned[cut].start && got[cut].end >= end
                }
            });
            if !as_planned {
                tracing::debug!(?planned, "game text: a box did not break as planned; left as the game has it");
                return give_up();
            }
        }

        // The lines end together on the right. The title counts the space
        // that ends a line when it sets it to the right.
        let ours = |i: usize, at: usize| texts[i][at].0;
        let alignment = |line: &Line| match of(line).map(|i| paragraphs[i].format) {
            None | Some(0) => ALIGN_MASK,
            Some(format) => get::<u32>(format + FORMAT_FLAGS) & ALIGN_MASK,
        };
        let shown = Box_::read(view).shown(&last);
        let left = |l: &Line| the_box.wraps && is_arabic(l) && alignment(l) == ALIGN_LEFT;
        let widest = last[..shown].iter().filter(|l| left(l)).map(|l| extent(l, &ours)).max().unwrap_or(0);
        for line in last.iter().filter(|l| is_arabic(l)) {
            let drawn = extent(line, &ours);
            let shift = if drawn == 0 {
                0
            } else if left(line) {
                (widest - drawn).max(0)
            } else if alignment(line) == ALIGN_RIGHT {
                line.advances.iter().sum::<i64>() - drawn
            } else {
                0
            };
            if shift != 0 {
                put(line.at + LINE_X, get::<i32>(line.at + LINE_X).saturating_add(shift as i32));
            }
        }
        DONE.fetch_add(1, Relaxed);
        Some(result)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::Cell;

    /// Latin capitals and digits stay; small letters stand for Arabic ones.
    fn letter(c: char) -> char {
        if c.is_ascii_lowercase() { char::from_u32(0xFE8D + (c as u32 - 'a' as u32)).unwrap() } else { c }
    }

    /// How a sentence looks on one line, in presentation forms.
    pub fn look(s: &str) -> String {
        let text: Vec<u16> = s.chars().map(|c| letter(c) as u16).collect();
        String::from_utf16(&turned(&text).into_iter().map(|i| text[i]).collect::<Vec<_>>()).unwrap()
    }

    /// The inverse of [`letter`], the cut mark as `_`.
    fn plain(text: &[u16]) -> String {
        text.iter()
            .map(|&c| match c {
                0xFE8D..=0xFEA6 => char::from(b'a' + (c - 0xFE8D) as u8),
                NO_BREAK_SPACE => ' ',
                0x2026 => '_',
                c => char::from_u32(u32::from(c)).unwrap(),
            })
            .collect()
    }

    const LETTER: i32 = 100;
    const BLANK: i32 = 50;
    const END: i32 = 30;
    const HEIGHT: i32 = 200;

    fn advance(c: u16) -> i32 {
        match c {
            SPACE | NO_BREAK_SPACE => BLANK,
            c if c < SPACE => END,
            _ => LETTER,
        }
    }

    /// A text box in memory as the title has it, and a layout that breaks,
    /// places and cuts lines as the title's does.
    struct Title {
        view: Vec<u64>,
        document: Vec<u64>,
        paragraphs: Vec<Vec<u64>>,
        slots: Vec<u64>,
        texts: Vec<Vec<u16>>,
        runs: Vec<Vec<Run>>,
        formats: Vec<Vec<u64>>,
        lines: std::cell::RefCell<(Vec<Vec<u64>>, Vec<u64>)>,
        /// Lay lines out in the title's short form.
        short: bool,
        /// Break one character early when there is a no-break space.
        contrary: bool,
        calls: Cell<usize>,
    }

    impl Title {
        fn new(paragraphs: &[&str], width: i32, rows: i32, wraps: bool, cuts: bool) -> Title {
            let mut title = Title {
                view: vec![0; 0x160 / 8],
                document: vec![0; 8],
                paragraphs: Vec::new(),
                slots: Vec::new(),
                texts: Vec::new(),
                runs: Vec::new(),
                formats: Vec::new(),
                lines: Default::default(),
                short: false,
                contrary: false,
                calls: Cell::new(0),
            };
            let mut start = 0;
            for (i, p) in paragraphs.iter().enumerate() {
                let end = if i + 1 == paragraphs.len() { 0 } else { 13 };
                let text: Vec<u16> = p.encode_utf16().chain([end]).collect();
                let runs = vec![Run { at: 0, len: text.len() as u64, style: 0x1000 }];
                let mut paragraph = vec![0u64; 9];
                paragraph[7] = start as u64;
                paragraph[8] = 7 + i as u64;
                start += text.len();
                title.texts.push(text);
                title.runs.push(runs);
                title.formats.push(vec![0; 5]);
                title.paragraphs.push(paragraph);
            }
            title.link();
            unsafe {
                let view = title.at();
                put(view + VIEW_BOX, [40f32, 40.0, 40.0 + width as f32, 40.0 + (rows * HEIGHT) as f32]);
                put::<u8>(view + VIEW_WRAP, if wraps { 0xC } else { 0 });
                if cuts {
                    put::<u16>(view + VIEW_CUT_MARK, 0x2026);
                    put::<u8>(view + VIEW_CUT, 0x10);
                }
            }
            title
        }

        /// Points the structures at each other.
        fn link(&mut self) {
            for (i, p) in self.paragraphs.iter_mut().enumerate() {
                p[0] = self.texts[i].as_ptr() as u64;
                p[1] = self.texts[i].len() as u64;
                p[3] = self.formats[i].as_ptr() as u64;
                p[4] = self.runs[i].as_ptr() as u64;
                p[5] = self.runs[i].len() as u64;
            }
            self.slots = self.paragraphs.iter().map(|p| p.as_ptr() as u64).collect();
            self.document[3] = self.slots.as_ptr() as u64;
            self.document[4] = self.slots.len() as u64;
            self.view[2] = self.document.as_ptr() as u64;
        }

        fn align(&self, paragraph: usize, align: u32) {
            unsafe { put(self.formats[paragraph].as_ptr() as usize + FORMAT_FLAGS, align) };
        }

        fn at(&self) -> usize {
            self.view.as_ptr() as usize
        }

        /// The title's function: breaks after a space or `-`, else where
        /// the box ends; a line's spaces may stand past its end.
        fn format(&self) -> usize {
            self.calls.set(self.calls.get() + 1);
            let view = self.at();
            let (mut lines, mut y) = (Vec::new(), 0);
            unsafe {
                assert_eq!(get::<u8>(view + VIEW_STALE) & 2, if self.calls.get() == 1 { 0 } else { 2 });
                put(view + VIEW_STALE, get::<u8>(view + VIEW_STALE) & !3);
                let width = get::<f32>(view + VIEW_BOX + 8) - get::<f32>(view + VIEW_BOX);
                let wraps = get::<u8>(view + VIEW_WRAP) & 8 != 0;
                for p in &self.paragraphs {
                    let at = p.as_ptr() as usize;
                    let (text, len) = (get::<usize>(at), get::<usize>(at + 8));
                    let text: Vec<u16> = (0..len).map(|i| get(text + i * 2)).collect();
                    let align = get::<u32>(get::<usize>(at + PARAGRAPH_FORMAT) + FORMAT_FLAGS) & ALIGN_MASK;
                    let mut from = 0;
                    while from < len {
                        let (mut to, mut sum, mut good) = (from, 0, None);
                        while to < len {
                            let c = text[to];
                            if wraps && c > SPACE && (sum + advance(c)) as f32 > width && to > from {
                                to = good.unwrap_or(to);
                                break;
                            }
                            sum += advance(c);
                            to += 1;
                            if c == SPACE || c == 0x2D {
                                good = Some(to);
                            }
                        }
                        if self.contrary && to - from > 1 && text.contains(&NO_BREAK_SPACE) {
                            to -= 1;
                        }
                        let sum: i32 = text[from..to].iter().map(|&c| advance(c)).sum();
                        let x = if align == ALIGN_RIGHT { width as i32 - sum } else { 0 };
                        lines.push(self.line(p, &text[from..to], from, x, y, sum));
                        y += HEIGHT;
                        from = to;
                    }
                }
                let slots: Vec<u64> = lines.iter().map(|l: &Vec<u64>| l.as_ptr() as u64).collect();
                put(view + VIEW_LINES, slots.as_ptr() as u64);
                put(view + VIEW_LINES + 8, slots.len() as u64);
                *self.lines.borrow_mut() = (lines, slots);
            }
            self.calls.get()
        }

        unsafe fn line(&self, p: &[u64], text: &[u16], from: usize, x: i32, y: i32, width: i32) -> Vec<u64> {
            let line = vec![0u64; 8 + text.len()];
            let at = line.as_ptr() as usize;
            let from = p[7] as u32 + from as u32;
            unsafe {
                if self.short {
                    put::<u32>(at, 0x8000_0000);
                    put::<u32>(at + 4, p[8] as u32);
                    put::<u32>(at + 8, from | (text.len() as u32) << 24);
                    put::<[u16; 2]>(at + 0x14, [width as u16, HEIGHT as u16]);
                    put::<u8>(at + 0x1C, text.len() as u8);
                } else {
                    put::<u32>(at + 4, text.len() as u32);
                    put::<u32>(at + 8, from);
                    put::<[i32; 2]>(at + 0x14, [width, HEIGHT]);
                    put::<u32>(at + 0x1C, p[8] as u32);
                    put::<u32>(at + 0x20, text.len() as u32);
                }
                put::<[i32; 2]>(at + LINE_X, [x, y]);
                let first = at + if self.short { 0x1E } else { 0x2A };
                for (i, &c) in text.iter().enumerate() {
                    put::<[u16; 4]>(first + i * 8, [c, advance(c) as u16, 1 << 12, 0]);
                }
            }
            line
        }

        /// What the box shows: each line that is drawn, with the title's own
        /// cut mark (`...`) over what it cuts, and where it starts and ends.
        fn shows(&self) -> Vec<(String, i32, i32)> {
            unsafe {
                let the_box = Box_::read(self.at());
                let lines = lines(self.at()).unwrap();
                let glyphs = |l: &Line| -> Vec<u16> {
                    let first = l.at + if self.short { 0x1E } else { 0x2A };
                    (0..l.text.len()).map(|i| get(first + i * 8)).collect()
                };
                let shown = the_box.shown(&lines);
                let hidden = lines[shown..].iter().any(|l| glyphs(l).iter().any(|&c| drawn(c)));
                let mut out = Vec::new();
                for (i, line) in lines[..shown].iter().enumerate() {
                    let x = get::<i32>(line.at + LINE_X);
                    let mut text = Vec::new();
                    let (mut end, mut over) = (x, false);
                    for c in glyphs(line) {
                        if i64::from(end + advance(c)) > the_box.width && drawn(c) {
                            over = true;
                            break;
                        }
                        end += advance(c);
                        text.push(c);
                    }
                    while text.last().is_some_and(|&c| !drawn(c)) {
                        end -= advance(text.pop().unwrap());
                    }
                    let mut text = plain(&text);
                    if the_box.mark.is_some() && (over || (hidden && i + 1 == shown)) {
                        text.pop();
                        text.push_str("...");
                    }
                    out.push((text, x, end));
                }
                out
            }
        }

        /// Lays the box out through the hook; what it then shows.
        fn hooked(&self) -> Vec<String> {
            let before: Vec<Vec<u64>> = self.paragraphs.clone();
            let result = unsafe { lay_out(self.at() as *mut u8, |view| {
                assert_eq!(view as usize, self.at());
                self.format()
            }) };
            assert_eq!(result, self.calls.get(), "the last layout's result is the one to return");
            assert_eq!(before, self.paragraphs_now(), "the paragraphs are the title's again");
            self.shows().into_iter().map(|l| l.0).collect()
        }

        fn paragraphs_now(&self) -> Vec<Vec<u64>> {
            self.paragraphs.iter().map(|p| (0..p.len()).map(|i| unsafe { get(p.as_ptr() as usize + i * 8) }).collect()).collect()
        }

        fn untouched(&self) -> Vec<String> {
            self.format();
            self.shows().into_iter().map(|l| l.0).collect()
        }
    }

    /// The words of a line as it reads.
    fn reads(line: &str) -> String {
        let text: Vec<u16> = line.chars().map(|c| if c == '_' { 0x2026 } else { letter(c) as u16 }).collect();
        plain(&turned(&text).into_iter().map(|i| text[i]).collect::<Vec<_>>())
    }

    #[test]
    fn a_line_turns_back_to_itself_and_keeps_latin_and_numbers() {
        assert_eq!(look("ab CD 12 ef"), format!("{} CD 12 {}", look("ef"), look("ab")));
        for s in ["", "a", "ab", "ab CD 12 ef", "12 (AB) cd.", "ab 5, 6", "A-B, cd (12)"] {
            let text: Vec<u16> = s.chars().map(|c| letter(c) as u16).collect();
            let once: Vec<u16> = turned(&text).into_iter().map(|i| text[i]).collect();
            let twice: Vec<u16> = turned(&once).into_iter().map(|i| once[i]).collect();
            assert_eq!(twice, text, "{s}");
        }
        // Arabic punctuation parts numbers.
        let list: Vec<u16> = "1\u{60C} 2".encode_utf16().collect();
        let turned: Vec<u16> = turned(&list).into_iter().map(|i| list[i]).collect();
        assert_eq!(String::from_utf16(&turned).unwrap(), "2 \u{60C}1");
    }

    /// The phone's notification: two lines' room, the sentence too long for
    /// one.
    #[test]
    fn a_sentence_wider_than_its_box_starts_on_the_first_line() {
        for short in [false, true] {
            let mut title = Title::new(&[&look("abc de fgh ijk lm")], 1100, 2, true, true);
            title.short = short;
            // What the title does alone: the end of the sentence first.
            assert_eq!(title.untouched().iter().map(|l| reads(l)).collect::<Vec<_>>(), ["fgh ijk lm", "abc de"]);
            title.calls.set(0);
            assert_eq!(title.hooked().iter().map(|l| reads(l)).collect::<Vec<_>>(), ["abc de fgh", "ijk lm"]);
            // Both lines end at the same place on the right.
            let shows = title.shows();
            assert_eq!((shows[0].1, shows[0].2), (0, 900));
            assert_eq!(shows[1].2, 900);
        }
    }

    /// The last word of the second line, first on it as it looks, has room
    /// on the first one: it stays where it reads.
    #[test]
    fn a_short_last_word_does_not_go_up_a_line() {
        let title = Title::new(&[&look("abc de fgh ijk m")], 1100, 2, true, true);
        assert_eq!(title.hooked().iter().map(|l| reads(l)).collect::<Vec<_>>(), ["abc de fgh", "ijk m"]);
    }

    /// The text hooks place this one, and join the pack's lines only then.
    #[test]
    fn the_text_hooks_place_this_one() {
        let source = include_str!("gametext.rs").split("#[cfg(test)]").next().unwrap();
        let placed = source.find("match unsafe { crate::textlines::place(base, size) }").expect("not placed");
        let joins: Vec<usize> = source.match_indices("JOINS.store(").map(|(at, _)| at).collect();
        assert_eq!(joins.len(), 1);
        assert!(source[placed..joins[0]].trim_end().ends_with("Ok(()) =>"));
    }

    #[test]
    fn a_text_that_is_cut_keeps_its_start_and_has_the_mark_on_the_left() {
        let title = Title::new(&[&look("abc de fgh ijk lm nop qrs tuv")], 1000, 2, true, true);
        assert!(title.untouched()[1].ends_with("..."));
        title.calls.set(0);
        let shows = title.hooked();
        assert_eq!(shows[0], plain(&look("abc de fgh").encode_utf16().collect::<Vec<_>>()));
        assert_eq!(shows[1], format!("_{}", plain(&look("ijk lm nop").encode_utf16().collect::<Vec<_>>())));
        // A last line with no room for the mark gives its last word up.
        let title = Title::new(&[&look("abc de fgh ijk lm nop qrs tuv")], 900, 2, true, true);
        assert_eq!(title.hooked()[1], format!("_{}", plain(&look("ijk lm").encode_utf16().collect::<Vec<_>>())));
    }

    #[test]
    fn one_long_line_is_cut_at_its_end() {
        let title = Title::new(&[&look("abc de fgh ijk")], 850, 1, false, true);
        assert!(title.untouched()[0].ends_with("..."));
        title.calls.set(0);
        assert_eq!(title.hooked(), [format!("_{}", plain(&look("abc de").encode_utf16().collect::<Vec<_>>()))]);
        // One word alone is cut inside.
        let title = Title::new(&[&look("abcdefghij")], 500, 1, false, true);
        assert_eq!(title.hooked(), ["_dcba"]);
        // The end mark is no reason to cut: the title does not either.
        let title = Title::new(&[&look("abc de")], 550, 1, false, true);
        assert_eq!(title.hooked(), title.shows().iter().map(|l| l.0.clone()).collect::<Vec<_>>());
        assert_eq!(title.calls.get(), 1);
    }

    #[test]
    fn what_is_right_already_is_laid_out_once() {
        for (text, width, wraps) in [
            (look("abc de"), 2000, true),
            ("ENGLISH TEXT IN TWO LINES".to_owned(), 900, true),
            (look("abc de fgh ijk"), 800, false),
        ] {
            let title = Title::new(&[&text], width, 2, wraps, wraps);
            let alone = title.untouched();
            title.calls.set(0);
            assert_eq!(title.hooked(), alone);
            assert_eq!(title.calls.get(), 1);
        }
    }

    #[test]
    fn text_being_typed_or_shrunk_is_the_titles() {
        for (field, value) in [(VIEW_EDITOR, 1u8), (VIEW_SHRINK, 0x10)] {
            let title = Title::new(&[&look("abc de fgh ijk lm")], 1100, 2, true, true);
            unsafe {
                put(title.at() + VIEW_WRAP, 8u8);
                put(title.at() + field, value);
            }
            title.hooked();
            assert_eq!(title.calls.get(), 1, "{field:#x}");
        }
    }

    #[test]
    fn paragraphs_keep_their_order_and_those_after_the_cut_are_gone() {
        let (one, two) = (look("abc de fgh"), look("ijk lm"));
        let title = Title::new(&[&one, &two, "END"], 800, 8, true, true);
        assert_eq!(title.hooked().iter().map(|l| reads(l)).collect::<Vec<_>>(), ["abc de", "fgh", "ijk lm", "END"]);
        let title = Title::new(&[&one, &two, "END"], 800, 2, true, true);
        assert_eq!(title.hooked(), [plain(&look("abc de").encode_utf16().collect::<Vec<_>>()), "_gf".into()]);
    }

    #[test]
    fn each_word_keeps_its_style() {
        let mut title = Title::new(&[&look("abc de fgh ijk lm")], 1100, 2, true, true);
        // "fgh", as it looks: after "ml kji ".
        title.runs[0] = vec![
            Run { at: 0, len: 7, style: 0x1000 },
            Run { at: 7, len: 3, style: 0x2000 },
            Run { at: 10, len: 8, style: 0x1000 },
        ];
        title.link();
        let (seen, text) = (Cell::new(Vec::new()), Cell::new(Vec::new()));
        unsafe {
            lay_out(title.at() as *mut u8, |_| {
                let p = title.paragraphs[0].as_ptr() as usize;
                let (runs, count) = (get::<usize>(p + PARAGRAPH_RUNS), get::<usize>(p + PARAGRAPH_RUNS + 8));
                let runs: Vec<Run> = (0..count).map(|i| get(runs + i * 24)).collect();
                let chars = get::<usize>(p);
                text.set((0..18).map(|i| get::<u16>(chars + i * 2)).collect());
                seen.set(styles(&runs, 18).unwrap());
                title.format()
            });
        }
        let coloured: Vec<u16> =
            text.take().into_iter().zip(seen.take()).filter(|(_, style)| *style == 0x2000).map(|(c, _)| c).collect();
        assert_eq!(plain(&coloured), "hgf");
    }

    #[test]
    fn a_layout_that_goes_another_way_is_given_back() {
        let mut title = Title::new(&[&look("abc de fgh ijk lm")], 1100, 2, true, true);
        let alone = title.untouched();
        title.contrary = true;
        title.calls.set(0);
        assert_eq!(title.hooked(), alone);
    }

    #[test]
    fn text_set_to_the_right_ends_at_the_edge() {
        let title = Title::new(&[&look("abc de fgh ijk lm")], 1100, 2, true, true);
        title.align(0, ALIGN_RIGHT | 1);
        title.hooked();
        assert_eq!(title.shows().iter().map(|l| l.2).collect::<Vec<_>>(), [1100, 1100]);
    }

    #[test]
    fn the_hook_is_not_placed_on_other_code() {
        let image = vec![0u8; FORMAT_RVA + 64];
        let base = image.as_ptr() as usize;
        assert!(unsafe { place(base, image.len()) }.unwrap_err().contains("not as expected"));
        assert!(unsafe { place(base, 64) }.unwrap_err().contains("smaller"));
        assert_eq!(FORMAT_CODE[..DISPLACED], [0x41, 0x57, 0x41, 0x56, 0x41, 0x55]);
    }
}
