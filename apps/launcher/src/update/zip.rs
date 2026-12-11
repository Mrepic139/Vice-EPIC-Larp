//! A small zip reader, enough for ViceLarp's packages and careful with any
//! other zip: the end record (searched in the last 64 KiB), the central
//! directory, and each file's data found through its local header, stored
//! or deflated (`miniz_oxide`), its CRC-32 checked as it is unpacked.
//!
//! Sizes and the method are the central directory's. Anything else is
//! refused with a plain reason: other methods, encryption, Zip64, a zip
//! split in parts, a name that could land outside the folder it is unpacked
//! into, more than [`MAX_TOTAL`] unpacked, or a file claiming to unpack to
//! more than deflate can make of its size.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

use super::{Error, safe_path};
use crate::crc32::Crc32;

const END_SIG: u32 = 0x0605_4b50;
const DIR_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;
const END_LEN: u64 = 22;
const DIR_LEN: usize = 46;
const LOCAL_LEN: u64 = 30;
/// The longest comment a zip can end with.
const MAX_COMMENT: u64 = 0xFFFF;
/// The most one zip may unpack to, all its files together.
pub const MAX_TOTAL: u64 = 4 << 30;
/// A central directory larger than this is no package's.
const MAX_DIRECTORY: u64 = 64 << 20;
/// Deflate makes at most about 1032 bytes of one; a file claiming more is
/// damaged or made to fill the disk.
const MAX_RATIO: u64 = 1100;
/// Read and unpacked in pieces this size.
const PIECE: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Stored,
    Deflated,
}

/// A file (or folder) in the zip, as its central directory has it.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Its path, with `/` between parts (`safe_path`).
    pub name: String,
    /// A folder's entry (its name ended in `/`): nothing to unpack.
    pub dir: bool,
    pub method: Method,
    pub crc: u32,
    pub packed: u64,
    pub size: u64,
    /// Where its local header starts.
    header: u64,
}

/// An open zip: the file and where its central directory starts (no file's
/// data may run into it).
pub struct Zip {
    file: File,
    directory_at: u64,
}

fn le16(b: &[u8], at: usize) -> u64 {
    u64::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn le32(b: &[u8], at: usize) -> u64 {
    u64::from(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]))
}

fn unreadable(what: impl Into<String>) -> Error {
    Error::Unreadable(what.into())
}

impl Zip {
    /// Opens `path` and reads its central directory: the zip and its
    /// entries, in their order there.
    pub fn open(path: &Path) -> Result<(Zip, Vec<Entry>), Error> {
        let file =
            File::open(path).map_err(|e| unreadable(format!("it could not be opened ({e})")))?;
        let len = file
            .metadata()
            .map_err(|e| unreadable(format!("it could not be read ({e})")))?
            .len();
        if len < END_LEN {
            return Err(unreadable("it is too short to be a zip"));
        }
        let mut zip = Zip {
            file,
            directory_at: 0,
        };
        let tail_len = len.min(END_LEN + MAX_COMMENT);
        let tail = zip.read_at(len - tail_len, tail_len)?;
        let end = find_end(&tail).ok_or_else(|| unreadable("it is not a zip (no end record)"))?;
        let rec = &tail[end..];
        let (disk, dir_disk) = (le16(rec, 4), le16(rec, 6));
        let (here, count) = (le16(rec, 8), le16(rec, 10));
        let (dir_size, dir_at) = (le32(rec, 12), le32(rec, 16));
        if here == 0xFFFF || count == 0xFFFF || dir_size == 0xFFFF_FFFF || dir_at == 0xFFFF_FFFF {
            return Err(unreadable(
                "it is a Zip64 archive, which the updater does not read",
            ));
        }
        if disk != 0 || dir_disk != 0 || here != count {
            return Err(unreadable("it is split in several parts"));
        }
        let end_at = len - tail_len + end as u64;
        if dir_at + dir_size > end_at {
            return Err(unreadable("its directory is cut off"));
        }
        if dir_size > MAX_DIRECTORY {
            return Err(unreadable("its directory is too large for a package"));
        }
        zip.directory_at = dir_at;
        let dir = zip.read_at(dir_at, dir_size)?;
        let entries = entries(&dir, count as usize)?;
        Ok((zip, entries))
    }

    fn read_at(&mut self, at: u64, len: u64) -> Result<Vec<u8>, Error> {
        let mut buf = vec![0u8; len as usize];
        self.file
            .seek(SeekFrom::Start(at))
            .and_then(|_| self.file.read_exact(&mut buf))
            .map_err(|e| unreadable(format!("it could not be read ({e})")))?;
        Ok(buf)
    }

    /// Where `entry`'s data starts: after its local header's name and extra
    /// field, whose lengths may differ from the central directory's.
    fn data_at(&mut self, entry: &Entry) -> Result<u64, Error> {
        if entry.header + LOCAL_LEN > self.directory_at {
            return Err(unreadable(format!(
                "{} is not where its directory says",
                entry.name
            )));
        }
        let head = self.read_at(entry.header, LOCAL_LEN)?;
        if le32(&head, 0) != u64::from(LOCAL_SIG) {
            return Err(unreadable(format!(
                "{} is not where its directory says",
                entry.name
            )));
        }
        let at = entry.header + LOCAL_LEN + le16(&head, 26) + le16(&head, 28);
        if at + entry.packed > self.directory_at {
            return Err(unreadable(format!(
                "{} runs into the zip's directory",
                entry.name
            )));
        }
        Ok(at)
    }

    /// Unpacks `entry`, handing each piece to `sink`, and checks its size
    /// and CRC-32 at the end: a piece already handed over may be from a
    /// damaged file, so `sink` keeps nothing for good until this returns.
    pub fn stream(
        &mut self,
        entry: &Entry,
        mut sink: impl FnMut(&[u8]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let at = self.data_at(entry)?;
        let read_error =
            |e: std::io::Error| unreadable(format!("{} could not be read ({e})", entry.name));
        self.file.seek(SeekFrom::Start(at)).map_err(read_error)?;
        let mut input = (&mut self.file).take(entry.packed);
        let mut out = Out {
            entry,
            crc: Crc32::default(),
            total: 0,
        };
        let mut buf = vec![0u8; PIECE];
        match entry.method {
            Method::Stored => loop {
                let n = input.read(&mut buf).map_err(read_error)?;
                if n == 0 {
                    break;
                }
                out.put(&buf[..n], &mut sink)?;
            },
            Method::Deflated => {
                let mut state = InflateState::new_boxed(DataFormat::Raw);
                let mut unpacked = vec![0u8; PIECE];
                let (mut from, mut to) = (0, 0);
                // All of the file's packed bytes have been read.
                let mut drained = false;
                let mut idle = 0;
                loop {
                    if from == to && !drained {
                        to = input.read(&mut buf).map_err(read_error)?;
                        from = 0;
                        drained = to == 0;
                    }
                    let r = inflate(&mut state, &buf[from..to], &mut unpacked, MZFlush::None);
                    from += r.bytes_consumed;
                    out.put(&unpacked[..r.bytes_written], &mut sink)?;
                    let stalled = r.bytes_consumed == 0 && r.bytes_written == 0;
                    idle = if stalled { idle + 1 } else { 0 };
                    match r.status {
                        Ok(MZStatus::StreamEnd) => break,
                        // Waiting for input that is not there: cut short.
                        Ok(_) | Err(MZError::Buf) => {
                            if (drained && stalled) || idle > 2 {
                                return Err(Error::Damaged(format!(
                                    "{} is cut short in the zip",
                                    entry.name
                                )));
                            }
                        }
                        Err(_) => {
                            return Err(Error::Damaged(format!(
                                "{} is damaged in the zip",
                                entry.name
                            )));
                        }
                    }
                }
            }
        }
        if out.total != entry.size {
            return Err(Error::Damaged(format!(
                "{} unpacks to {} bytes, not the {} the zip says",
                entry.name, out.total, entry.size
            )));
        }
        if out.crc.value() != entry.crc {
            return Err(Error::Damaged(format!(
                "{} fails its CRC check",
                entry.name
            )));
        }
        Ok(())
    }

    /// `entry` whole, checked, if it is at most `most` bytes.
    pub fn read(&mut self, entry: &Entry, most: u64) -> Result<Vec<u8>, Error> {
        if entry.size > most {
            return Err(unreadable(format!(
                "{} is larger than it can be",
                entry.name
            )));
        }
        let mut data = Vec::with_capacity(entry.size as usize);
        self.stream(entry, |piece| {
            data.extend_from_slice(piece);
            Ok(())
        })?;
        Ok(data)
    }
}

/// What has come out of an entry so far.
struct Out<'a> {
    entry: &'a Entry,
    crc: Crc32,
    total: u64,
}

impl Out<'_> {
    fn put(
        &mut self,
        piece: &[u8],
        sink: &mut impl FnMut(&[u8]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if piece.is_empty() {
            return Ok(());
        }
        self.total += piece.len() as u64;
        if self.total > self.entry.size {
            return Err(Error::Damaged(format!(
                "{} unpacks to more than the {} bytes the zip says",
                self.entry.name, self.entry.size
            )));
        }
        self.crc.update(piece);
        sink(piece)
    }
}

/// Where the end record starts in `tail` (the file's last bytes): the last
/// signature whose comment ends the file, or failing that one whose comment
/// fits.
fn find_end(tail: &[u8]) -> Option<usize> {
    let last = tail.len().checked_sub(END_LEN as usize)?;
    let mut loose = None;
    for at in (0..=last).rev() {
        if le32(tail, at) != u64::from(END_SIG) {
            continue;
        }
        let ends = at + END_LEN as usize + le16(tail, at + 20) as usize;
        if ends == tail.len() {
            return Some(at);
        }
        if ends <= tail.len() && loose.is_none() {
            loose = Some(at);
        }
    }
    loose
}

/// The `count` entries of the central directory `dir`.
fn entries(dir: &[u8], count: usize) -> Result<Vec<Entry>, Error> {
    let mut out = Vec::with_capacity(count.min(4096));
    let mut at = 0;
    let mut total = 0u64;
    for _ in 0..count {
        if at + DIR_LEN > dir.len() || le32(dir, at) != u64::from(DIR_SIG) {
            return Err(unreadable("its directory is damaged"));
        }
        let flags = le16(dir, at + 8);
        let method = le16(dir, at + 10);
        let crc = le32(dir, at + 16) as u32;
        let packed = le32(dir, at + 20);
        let size = le32(dir, at + 24);
        let name_len = le16(dir, at + 28) as usize;
        let extra_len = le16(dir, at + 30) as usize;
        let comment_len = le16(dir, at + 32) as usize;
        let first_disk = le16(dir, at + 34);
        let header = le32(dir, at + 42);
        let next = at + DIR_LEN + name_len + extra_len + comment_len;
        if next > dir.len() {
            return Err(unreadable("its directory is damaged"));
        }
        let raw = String::from_utf8_lossy(&dir[at + DIR_LEN..at + DIR_LEN + name_len]).into_owned();
        // Bit 0: encrypted; bit 6: strong encryption.
        if flags & 0x41 != 0 {
            return Err(unreadable(format!("{raw} is encrypted")));
        }
        if packed == 0xFFFF_FFFF
            || size == 0xFFFF_FFFF
            || header == 0xFFFF_FFFF
            || first_disk == 0xFFFF
        {
            return Err(unreadable(format!(
                "{raw} is stored as Zip64, which the updater does not read"
            )));
        }
        let method = match method {
            0 => Method::Stored,
            8 => Method::Deflated,
            m => {
                return Err(unreadable(format!(
                    "{raw} is packed with method {m}; the updater reads stored and deflated files only"
                )));
            }
        };
        let dir_entry = raw.ends_with('/') || raw.ends_with('\\');
        let name = safe_path(&raw).ok_or_else(|| Error::UnsafeName(raw.clone()))?;
        if method == Method::Stored && packed != size {
            return Err(unreadable(format!("{name}: its two sizes differ")));
        }
        if method == Method::Deflated && size > packed.saturating_mul(MAX_RATIO) + 1024 {
            return Err(unreadable(format!(
                "{name} claims to unpack to more than deflate can make"
            )));
        }
        total += size;
        if total > MAX_TOTAL {
            return Err(unreadable("it unpacks to more than 4 GB"));
        }
        out.push(Entry {
            name,
            dir: dir_entry,
            method,
            crc,
            packed,
            size,
            header,
        });
        at = next;
    }
    Ok(out)
}
