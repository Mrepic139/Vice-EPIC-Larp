//! A static look inside a downloaded mod file: what kind of file it is and
//! what Windows functions it asks for, in plain words. Nothing is run and
//! nothing is loaded: the bytes are read as data, with every offset and
//! count checked against the file and against a ceiling, so a file made to
//! mislead a reader gets "could not be read", never a long wait or a panic.
//!
//! What it says is what the file *can* do by the functions it imports, not
//! what it does: a mod with nothing listed here is not thereby harmless (a
//! file can find functions at run time without importing them), and one
//! with a line listed may have a good reason for it.

/// The most bytes a file may have to be looked at.
pub const MAX_FILE: usize = 256 << 20;
/// Ceilings on what a file may claim.
const MAX_SECTIONS: usize = 96;
const MAX_DLLS: usize = 512;
const MAX_FUNCTIONS: usize = 20_000;
const MAX_NAME: usize = 256;
/// The DLL names kept for the Info panel.
const DLLS_KEPT: usize = 40;

/// What a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A 64-bit Windows DLL: what the game can load.
    Dll64,
    /// A 64-bit Windows program (not a DLL).
    Program64,
    /// A 32-bit Windows file: the game cannot load it.
    Bits32,
    /// A Windows file for another kind of processor.
    OtherMachine,
    /// Not a Windows program or DLL at all.
    NotWindows,
    /// It starts like one, but is cut short or does not add up.
    Damaged(&'static str),
}

/// What a file can do, by what it imports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    Internet,
    StartPrograms,
    Passwords,
    Keyboard,
    WindowsSettings,
    OtherPrograms,
}

impl Capability {
    pub const ALL: [Capability; 6] = [
        Capability::Internet,
        Capability::StartPrograms,
        Capability::Passwords,
        Capability::Keyboard,
        Capability::WindowsSettings,
        Capability::OtherPrograms,
    ];

    /// As the sheet says it: "can", never "does".
    pub fn words(self) -> &'static str {
        match self {
            Capability::Internet => "can use the internet",
            Capability::StartPrograms => "can start other programs",
            Capability::Passwords => "can read saved passwords",
            Capability::Keyboard => "can watch the keyboard everywhere",
            Capability::WindowsSettings => "can change Windows settings",
            Capability::OtherPrograms => "can write into other programs",
        }
    }

    /// One that asks for a second click before installing.
    pub fn strong(self) -> bool {
        self == Capability::Passwords
    }

    fn key(self) -> &'static str {
        match self {
            Capability::Internet => "internet",
            Capability::StartPrograms => "programs",
            Capability::Passwords => "passwords",
            Capability::Keyboard => "keyboard",
            Capability::WindowsSettings => "settings",
            Capability::OtherPrograms => "other-programs",
        }
    }

    fn parse(key: &str) -> Option<Capability> {
        Capability::ALL.into_iter().find(|c| c.key() == key)
    }
}

/// The DLLs whose import alone means the internet.
const INTERNET_DLLS: &[&str] = &["ws2_32", "wsock32", "wininet", "winhttp", "urlmon"];
/// The DLL that holds Windows' saved passwords.
const PASSWORD_DLLS: &[&str] = &["vaultcli"];

/// The capability a function's name stands for, if any. `A`/`W`/`Ex`
/// endings are covered by matching the start.
fn of_function(name: &str) -> Option<Capability> {
    let starts = |list: &[&str]| list.iter().any(|p| name.starts_with(p));
    let exact = |list: &[&str]| list.contains(&name);
    if starts(&["CryptUnprotectData", "CredEnumerate", "CredRead"]) {
        Some(Capability::Passwords)
    } else if starts(&["CreateProcess", "ShellExecute"]) || exact(&["WinExec", "system", "_wsystem", "_popen", "_wpopen"]) {
        Some(Capability::StartPrograms)
    } else if starts(&["SetWindowsHookEx"]) {
        Some(Capability::Keyboard)
    } else if starts(&["RegSetValue", "RegSetKeyValue", "RegCreateKey", "RegDeleteKey", "RegDeleteValue", "RegDeleteTree", "SHSetValue"]) {
        Some(Capability::WindowsSettings)
    } else if starts(&["WriteProcessMemory", "CreateRemoteThread", "NtWriteVirtualMemory", "VirtualAllocEx", "QueueUserAPC"]) {
        Some(Capability::OtherPrograms)
    } else if starts(&["URLDownloadToFile", "InternetOpen", "WinHttpOpen", "WSAStartup"]) {
        Some(Capability::Internet)
    } else {
        None
    }
}

/// Section names packers leave.
const PACKER_SECTIONS: &[&str] = &[
    "UPX0", "UPX1", "UPX2", ".aspack", ".adata", ".themida", ".vmp0", ".vmp1", ".vmp2", ".MPRESS1", ".MPRESS2", ".petite", ".enigma1",
    ".enigma2", ".nsp0", ".nsp1", ".packed", ".winlice", ".boom",
];

/// Code this random-looking is packed or encrypted (plain code sits near
/// 6 bits a byte; compressed data near 8).
const PACKED_ENTROPY: f64 = 7.2;
/// A section smaller than this says nothing by its entropy.
const ENTROPY_FLOOR: usize = 4096;
/// A DLL with this much code and fewer imports than [`FEW_IMPORTS`] finds
/// its functions some other way.
const MUCH_CODE: u64 = 128 * 1024;
const FEW_IMPORTS: usize = 4;

/// What the look found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub kind: Kind,
    pub size: u64,
    /// What it can do, each once, in [`Capability::ALL`]'s order.
    pub can: Vec<Capability>,
    /// Why it looks packed; empty when it does not.
    pub packed: Vec<String>,
    /// It has a signature block. Whether the signature is good is not
    /// checked.
    pub signature_block: bool,
    /// The DLLs it imports, lower case without `.dll`, the first few.
    pub dlls: Vec<String>,
    /// How many functions it imports by name or number.
    pub functions: usize,
}

impl Facts {
    fn of(kind: Kind, size: u64) -> Self {
        Self { kind, size, can: Vec::new(), packed: Vec::new(), signature_block: false, dlls: Vec::new(), functions: 0 }
    }

    /// What the file is, in a few words.
    pub fn kind_words(&self) -> String {
        match &self.kind {
            Kind::Dll64 => "A 64-bit Windows DLL".into(),
            Kind::Program64 => "A 64-bit Windows program, not a DLL: the game does not load it".into(),
            Kind::Bits32 => "A 32-bit Windows file: the game cannot load it".into(),
            Kind::OtherMachine => "A Windows file for another kind of processor: the game cannot load it".into(),
            Kind::NotWindows => "Not a Windows DLL: the game cannot load it".into(),
            Kind::Damaged(why) => format!("Could not be read as a Windows DLL ({why})"),
        }
    }

    /// The reasons this file asks for a second click, in plain words.
    pub fn strong(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.kind != Kind::Dll64 {
            out.push(self.kind_words());
        }
        for c in &self.can {
            if c.strong() {
                out.push(format!("It {}", c.words()));
            }
        }
        if !self.packed.is_empty() {
            out.push(format!("It looks packed, so what it holds cannot be seen ({})", self.packed.join("; ")));
        }
        out
    }

    /// One line for the state file: the facts that matter after the
    /// install, apart by `,`.
    pub fn to_line(&self) -> String {
        let mut parts: Vec<String> = self.can.iter().map(|c| c.key().to_owned()).collect();
        if !self.packed.is_empty() {
            parts.push("packed".into());
        }
        if self.signature_block {
            parts.push("signature-block".into());
        }
        parts.join(",")
    }

    /// The capabilities a state-file line names; a word it does not know is
    /// passed over.
    pub fn caps_of_line(line: &str) -> Vec<Capability> {
        line.split(',').filter_map(|w| Capability::parse(w.trim())).collect()
    }
}

// ---------------------------------------------------------------- reader ---

/// The bytes, read only through checked steps.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.0.get(at..at.checked_add(2)?)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.0.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&self, at: usize) -> Option<u64> {
        let b = self.0.get(at..at.checked_add(8)?)?;
        Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    /// A NUL-ended name of printable ASCII at `at`, [`MAX_NAME`] at most.
    fn name(&self, at: usize) -> Option<String> {
        let rest = self.0.get(at..)?;
        let rest = &rest[..rest.len().min(MAX_NAME + 1)];
        let end = rest.iter().position(|&b| b == 0)?;
        let name = &rest[..end];
        (!name.is_empty() && name.iter().all(|b| (0x21..0x7f).contains(b)))
            .then(|| String::from_utf8_lossy(name).into_owned())
    }
}

#[derive(Clone, Copy)]
struct Section {
    name: [u8; 8],
    virtual_size: u32,
    virtual_at: u32,
    raw_size: u32,
    raw_at: u32,
    flags: u32,
}

impl Section {
    fn name(&self) -> String {
        let end = self.name.iter().position(|&b| b == 0).unwrap_or(8);
        String::from_utf8_lossy(&self.name[..end]).into_owned()
    }

    fn code(&self) -> bool {
        // IMAGE_SCN_CNT_CODE | IMAGE_SCN_MEM_EXECUTE
        self.flags & 0x2000_0020 != 0
    }
}

/// Where the address `rva` is in the file, by the section that holds it.
fn file_at(sections: &[Section], rva: u32, len: usize) -> Option<usize> {
    for s in sections {
        let span = s.virtual_size.max(s.raw_size);
        if rva >= s.virtual_at && u64::from(rva) < u64::from(s.virtual_at) + u64::from(span) {
            let within = rva - s.virtual_at;
            if within >= s.raw_size {
                return None;
            }
            let at = usize::try_from(u64::from(s.raw_at) + u64::from(within)).ok()?;
            return (at < len).then_some(at);
        }
    }
    None
}

/// Bits a byte of `data`, 0 to 8.
fn entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for &b in data {
        counts[usize::from(b)] += 1;
    }
    let n = data.len() as f64;
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = c as f64 / n;
            -p * p.log2()
        })
        .sum()
}

/// What `bytes` is, and what it can do by its imports.
pub fn look(bytes: &[u8]) -> Facts {
    let size = bytes.len() as u64;
    if bytes.len() > MAX_FILE {
        return Facts::of(Kind::Damaged("it is too large to look at"), size);
    }
    let b = Bytes(bytes);
    if b.u16(0) != Some(0x5A4D) {
        return Facts::of(Kind::NotWindows, size);
    }
    let damaged = |why| Facts::of(Kind::Damaged(why), size);
    let Some(pe) = b.u32(0x3C).and_then(|v| usize::try_from(v).ok()) else {
        return damaged("its header is cut short");
    };
    if b.u32(pe) != Some(0x0000_4550) {
        return if pe.checked_add(4).is_some_and(|end| end <= bytes.len()) {
            Facts::of(Kind::NotWindows, size)
        } else {
            damaged("its header points past its end")
        };
    }
    let coff = pe + 4;
    let (Some(machine), Some(section_count), Some(optional_size), Some(characteristics)) =
        (b.u16(coff), b.u16(coff + 2), b.u16(coff + 16), b.u16(coff + 18))
    else {
        return damaged("its header is cut short");
    };
    let optional = coff + 20;
    let Some(magic) = b.u16(optional) else {
        return damaged("its header is cut short");
    };
    if magic == 0x10B || machine == 0x014C {
        return Facts::of(Kind::Bits32, size);
    }
    if machine != 0x8664 {
        return Facts::of(Kind::OtherMachine, size);
    }
    if magic != 0x20B {
        return damaged("its header is not a 64-bit one");
    }
    let section_count = usize::from(section_count);
    if section_count == 0 || section_count > MAX_SECTIONS {
        return damaged("its section count makes no sense");
    }
    let optional_size = usize::from(optional_size);
    let table = optional + optional_size;
    let mut sections = Vec::with_capacity(section_count);
    for i in 0..section_count {
        let at = table + i * 40;
        let (Some(name), Some(virtual_size), Some(virtual_at), Some(raw_size), Some(raw_at), Some(flags)) =
            (bytes.get(at..at + 8), b.u32(at + 8), b.u32(at + 12), b.u32(at + 16), b.u32(at + 20), b.u32(at + 36))
        else {
            return damaged("its section table is cut short");
        };
        let mut n = [0u8; 8];
        n.copy_from_slice(name);
        sections.push(Section { name: n, virtual_size, virtual_at, raw_size, raw_at, flags });
    }

    let kind = if characteristics & 0x2000 != 0 { Kind::Dll64 } else { Kind::Program64 };
    let mut facts = Facts::of(kind, size);

    // The data directories the optional header really holds.
    let dir_count = b.u32(optional + 108).map_or(0, |n| n.min(16) as usize);
    let dir = |i: usize| -> Option<(u32, u32)> {
        let at = optional + 112 + i * 8;
        if i >= dir_count || at + 8 > optional + optional_size {
            return None;
        }
        Some((b.u32(at)?, b.u32(at + 4)?))
    };

    // The certificate table's "address" is a place in the file.
    if let Some((at, len)) = dir(4)
        && at != 0
        && len >= 8
        && u64::from(at) + u64::from(len) <= size
    {
        facts.signature_block = true;
    }

    let mut dlls: Vec<String> = Vec::new();
    let mut can: Vec<Capability> = Vec::new();
    let mut functions = 0usize;
    let mut cut = false;
    // The import table (20 bytes a DLL: lookup table, -, -, name, address
    // table) and the delay-load one (32 bytes: attributes, name, -, address
    // table, name table).
    for (index, step, name_at, thunks_at, fallback_at) in [(1usize, 20usize, 12usize, 0usize, 16usize), (13, 32, 4, 16, 12)] {
        let Some((rva, _)) = dir(index) else { continue };
        if rva == 0 {
            continue;
        }
        let Some(mut at) = file_at(&sections, rva, bytes.len()) else {
            cut = true;
            continue;
        };
        for _ in 0..MAX_DLLS {
            let (Some(name_rva), Some(thunks), Some(fallback)) = (b.u32(at + name_at), b.u32(at + thunks_at), b.u32(at + fallback_at))
            else {
                cut = true;
                break;
            };
            if name_rva == 0 && thunks == 0 && fallback == 0 {
                break;
            }
            if dlls.len() >= MAX_DLLS {
                cut = true;
                break;
            }
            let dll = file_at(&sections, name_rva, bytes.len()).and_then(|p| b.name(p));
            let Some(dll) = dll else {
                cut = true;
                at += step;
                continue;
            };
            let lower = dll.to_ascii_lowercase();
            let stem = lower.strip_suffix(".dll").unwrap_or(&lower).to_owned();
            if INTERNET_DLLS.contains(&stem.as_str()) {
                can.push(Capability::Internet);
            }
            if PASSWORD_DLLS.contains(&stem.as_str()) {
                can.push(Capability::Passwords);
            }
            if !dlls.contains(&stem) {
                dlls.push(stem);
            }
            let list = if thunks != 0 { thunks } else { fallback };
            if let Some(mut t) = file_at(&sections, list, bytes.len()) {
                loop {
                    if functions >= MAX_FUNCTIONS {
                        cut = true;
                        break;
                    }
                    let Some(entry) = b.u64(t) else {
                        cut = true;
                        break;
                    };
                    if entry == 0 {
                        break;
                    }
                    functions += 1;
                    // The top bit: by number, with no name to read.
                    if entry >> 63 == 0
                        && let Ok(hint) = u32::try_from(entry)
                        && let Some(p) = file_at(&sections, hint, bytes.len())
                        && let Some(name) = b.name(p + 2)
                        && let Some(c) = of_function(&name)
                    {
                        can.push(c);
                    }
                    t += 8;
                }
            } else if list != 0 {
                cut = true;
            }
            at += step;
        }
    }
    can.sort();
    can.dedup();
    facts.can = can;
    facts.functions = functions;
    dlls.truncate(DLLS_KEPT);
    facts.dlls = dlls;

    // Packed? By the names packers leave, by code that reads as noise, and
    // by much code with next to no imports.
    let mut packed = Vec::new();
    let mut code_bytes = 0u64;
    for s in &sections {
        let name = s.name();
        if PACKER_SECTIONS.iter().any(|p| p.eq_ignore_ascii_case(&name)) {
            packed.push(format!("a section named {name}"));
        }
        if !s.code() {
            continue;
        }
        let (start, len) = (s.raw_at as usize, s.raw_size as usize);
        let Some(data) = start.checked_add(len).and_then(|end| bytes.get(start..end)) else {
            continue;
        };
        code_bytes += data.len() as u64;
        if data.len() >= ENTROPY_FLOOR && entropy(data) >= PACKED_ENTROPY {
            packed.push(format!("its code in {name} reads as noise"));
        }
    }
    if code_bytes >= MUCH_CODE && functions < FEW_IMPORTS {
        packed.push(if functions == 0 { "no imports at all".to_owned() } else { format!("only {functions} imports") });
    }
    if cut {
        packed.push("its import table does not add up".to_owned());
    }
    packed.dedup();
    facts.packed = packed;
    facts
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A hand-built 64-bit PE: one section at RVA 0x1000 holding an import
    /// table for `imports` (a DLL and its functions; a function starting
    /// with `#` is by number), then `code` filling the rest.
    pub(crate) struct Pe {
        pub dll: bool,
        pub machine: u16,
        pub magic: u16,
        pub imports: Vec<(&'static str, Vec<&'static str>)>,
        pub code: Vec<u8>,
        pub section: &'static str,
        pub signature: bool,
    }

    impl Default for Pe {
        fn default() -> Self {
            Self { dll: true, machine: 0x8664, magic: 0x20B, imports: Vec::new(), code: vec![0x90; 64], section: ".text", signature: false }
        }
    }

    impl Pe {
        pub(crate) fn build(&self) -> Vec<u8> {
            const RVA: u32 = 0x1000;
            const RAW: u32 = 0x400;
            // The section's bytes: descriptors, then names and thunks, then code.
            let mut body = vec![0u8; (self.imports.len() + 1) * 20];
            for (i, (dll, funcs)) in self.imports.iter().enumerate() {
                let name_at = body.len() as u32;
                body.extend_from_slice(dll.as_bytes());
                body.push(0);
                let mut entries = Vec::new();
                for f in funcs {
                    if let Some(n) = f.strip_prefix('#') {
                        entries.push((1u64 << 63) | n.parse::<u64>().unwrap());
                    } else {
                        entries.push(u64::from(RVA + body.len() as u32));
                        body.extend_from_slice(&[0, 0]);
                        body.extend_from_slice(f.as_bytes());
                        body.push(0);
                    }
                }
                let thunks_at = body.len() as u32;
                for e in entries {
                    body.extend_from_slice(&e.to_le_bytes());
                }
                body.extend_from_slice(&0u64.to_le_bytes());
                let d = i * 20;
                body[d..d + 4].copy_from_slice(&(RVA + thunks_at).to_le_bytes());
                body[d + 12..d + 16].copy_from_slice(&(RVA + name_at).to_le_bytes());
                body[d + 16..d + 20].copy_from_slice(&(RVA + thunks_at).to_le_bytes());
            }
            body.extend_from_slice(&self.code);

            let mut f = vec![0u8; RAW as usize];
            f[0] = b'M';
            f[1] = b'Z';
            f[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
            let pe = 0x80;
            f[pe..pe + 4].copy_from_slice(b"PE\0\0");
            let coff = pe + 4;
            f[coff..coff + 2].copy_from_slice(&self.machine.to_le_bytes());
            f[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
            f[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes());
            let chars: u16 = if self.dll { 0x2022 } else { 0x0022 };
            f[coff + 18..coff + 20].copy_from_slice(&chars.to_le_bytes());
            let opt = coff + 20;
            f[opt..opt + 2].copy_from_slice(&self.magic.to_le_bytes());
            f[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
            if !self.imports.is_empty() {
                f[opt + 112 + 8..opt + 112 + 12].copy_from_slice(&RVA.to_le_bytes());
                f[opt + 112 + 12..opt + 112 + 16].copy_from_slice(&(((self.imports.len() + 1) * 20) as u32).to_le_bytes());
            }
            let sec = opt + 240;
            let mut name = [0u8; 8];
            name[..self.section.len()].copy_from_slice(self.section.as_bytes());
            f[sec..sec + 8].copy_from_slice(&name);
            f[sec + 8..sec + 12].copy_from_slice(&(body.len() as u32).to_le_bytes());
            f[sec + 12..sec + 16].copy_from_slice(&RVA.to_le_bytes());
            f[sec + 16..sec + 20].copy_from_slice(&(body.len() as u32).to_le_bytes());
            f[sec + 20..sec + 24].copy_from_slice(&RAW.to_le_bytes());
            f[sec + 36..sec + 40].copy_from_slice(&0x6000_0020u32.to_le_bytes());
            f.extend_from_slice(&body);
            if self.signature {
                let at = f.len() as u32;
                f.extend_from_slice(&[0u8; 16]);
                f[opt + 112 + 32..opt + 112 + 36].copy_from_slice(&at.to_le_bytes());
                f[opt + 112 + 36..opt + 112 + 40].copy_from_slice(&16u32.to_le_bytes());
            }
            f
        }
    }

    /// Bytes that read as noise (a fixed sequence: no clock, no chance).
    pub(crate) fn noise(n: usize) -> Vec<u8> {
        let mut x: u32 = 0x1234_5678;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 8) as u8
            })
            .collect()
    }

    #[test]
    fn a_plain_dll_is_a_64_bit_dll_with_nothing_listed() {
        let pe = Pe { imports: vec![("KERNEL32.dll", vec!["GetModuleHandleW", "VirtualProtect", "Sleep", "GetTickCount64"])], ..Pe::default() };
        let f = look(&pe.build());
        assert_eq!(f.kind, Kind::Dll64);
        assert_eq!(f.can, []);
        assert_eq!(f.dlls, ["kernel32"]);
        assert_eq!(f.functions, 4);
        assert!(f.packed.is_empty() && !f.signature_block);
        assert!(f.strong().is_empty());
        assert_eq!(f.to_line(), "");
    }

    #[test]
    fn imports_become_capabilities_each_once_in_order() {
        let pe = Pe {
            imports: vec![
                ("ADVAPI32.dll", vec!["RegSetValueExW", "RegOpenKeyExW", "RegCreateKeyExA"]),
                ("USER32.dll", vec!["SetWindowsHookExW", "GetAsyncKeyState"]),
                ("WS2_32.dll", vec!["#115", "#3"]),
                ("KERNEL32.dll", vec!["CreateProcessW", "WriteProcessMemory", "CreateRemoteThread", "ReadFile"]),
                ("SHELL32.dll", vec!["ShellExecuteExW"]),
                ("CRYPT32.dll", vec!["CryptUnprotectData"]),
            ],
            ..Pe::default()
        };
        let f = look(&pe.build());
        assert_eq!(f.kind, Kind::Dll64);
        assert_eq!(f.can, Capability::ALL);
        assert_eq!(f.functions, 13);
        // Only the saved passwords ask for a second click.
        assert_eq!(f.strong(), ["It can read saved passwords"]);
        assert_eq!(Facts::caps_of_line(&f.to_line()), Capability::ALL);
    }

    #[test]
    fn each_capability_comes_from_its_own_imports() {
        let one = |dll: &'static str, f: &'static str| look(&Pe { imports: vec![(dll, vec![f])], ..Pe::default() }.build()).can;
        for dll in ["ws2_32.dll", "WSOCK32.DLL", "WININET.dll", "winhttp.dll", "urlmon.dll"] {
            assert_eq!(one(dll, "#1"), [Capability::Internet], "{dll}");
        }
        for f in ["CreateProcessA", "CreateProcessW", "CreateProcessAsUserW", "ShellExecuteA", "ShellExecuteExW", "WinExec", "system"] {
            assert_eq!(one("x.dll", f), [Capability::StartPrograms], "{f}");
        }
        for f in ["CryptUnprotectData", "CredEnumerateW", "CredReadW"] {
            assert_eq!(one("x.dll", f), [Capability::Passwords], "{f}");
        }
        assert_eq!(one("vaultcli.dll", "VaultOpenVault"), [Capability::Passwords]);
        assert_eq!(one("x.dll", "SetWindowsHookExA"), [Capability::Keyboard]);
        for f in ["RegSetValueExW", "RegCreateKeyExW", "RegDeleteKeyW", "RegDeleteValueA", "SHSetValueW"] {
            assert_eq!(one("x.dll", f), [Capability::WindowsSettings], "{f}");
        }
        for f in ["WriteProcessMemory", "CreateRemoteThread", "CreateRemoteThreadEx", "VirtualAllocEx"] {
            assert_eq!(one("x.dll", f), [Capability::OtherPrograms], "{f}");
        }
        // What every mod uses is not listed.
        for f in ["GetAsyncKeyState", "RegOpenKeyExW", "RegQueryValueExW", "ReadProcessMemory", "VirtualProtect", "LoadLibraryW", "systemx"] {
            assert_eq!(one("x.dll", f), [], "{f}");
        }
    }

    #[test]
    fn what_is_not_a_64_bit_dll_is_named() {
        assert_eq!(look(b"").kind, Kind::NotWindows);
        assert_eq!(look(b"PK\x03\x04 a zip").kind, Kind::NotWindows);
        assert_eq!(look(b"#!/bin/sh\n").kind, Kind::NotWindows);
        assert_eq!(look(&Pe { dll: false, ..Pe::default() }.build()).kind, Kind::Program64);
        assert_eq!(look(&Pe { machine: 0x014C, magic: 0x10B, ..Pe::default() }.build()).kind, Kind::Bits32);
        assert_eq!(look(&Pe { machine: 0xAA64, ..Pe::default() }.build()).kind, Kind::OtherMachine);
        let f = look(&Pe { dll: false, ..Pe::default() }.build());
        assert_eq!(f.strong().len(), 1);
        assert!(f.strong()[0].contains("not a DLL"));
    }

    #[test]
    fn a_signature_block_is_seen_but_not_called_good() {
        let f = look(&Pe { signature: true, ..Pe::default() }.build());
        assert!(f.signature_block);
        assert_eq!(f.to_line(), "signature-block");
        // One that points past the file is not one.
        let mut bytes = Pe { signature: true, ..Pe::default() }.build();
        let n = bytes.len();
        bytes.truncate(n - 8);
        assert!(!look(&bytes).signature_block);
    }

    #[test]
    fn packed_files_are_told_by_name_noise_and_missing_imports() {
        let f = look(&Pe { section: "UPX1", ..Pe::default() }.build());
        assert_eq!(f.packed, ["a section named UPX1"]);
        assert_eq!(f.strong().len(), 1);

        let f = look(&Pe { code: noise(200 * 1024), imports: vec![("KERNEL32.dll", vec!["LoadLibraryA", "GetProcAddress"])], ..Pe::default() }.build());
        assert_eq!(f.packed, ["its code in .text reads as noise", "only 2 imports"]);

        // Plain code of the same size, with the imports a DLL has: not packed.
        let code: Vec<u8> = (0..200 * 1024).map(|i| [0x48u8, 0x8B, 0x05, 0x00, 0xC3, 0x90, 0xE8, 0x0F][i % 8]).collect();
        let f = look(&Pe { code, imports: vec![("KERNEL32.dll", vec!["A", "B", "C", "D", "E"])], ..Pe::default() }.build());
        assert_eq!(f.packed, Vec::<String>::new());
        // A small file's noise says nothing.
        let f = look(&Pe { code: noise(1024), ..Pe::default() }.build());
        assert!(f.packed.is_empty());
    }

    #[test]
    fn every_truncation_of_a_real_layout_is_read_without_a_panic() {
        let pe = Pe {
            imports: vec![("KERNEL32.dll", vec!["CreateProcessW", "Sleep"]), ("WS2_32.dll", vec!["#1"])],
            signature: true,
            ..Pe::default()
        };
        let whole = pe.build();
        for n in 0..whole.len() {
            let f = look(&whole[..n]);
            assert!(f.functions <= 3, "cut at {n}");
            assert_eq!(f.size, n as u64);
        }
        assert_eq!(look(&whole).can, [Capability::Internet, Capability::StartPrograms]);
    }

    #[test]
    fn every_byte_flipped_is_read_without_a_panic() {
        let pe = Pe { imports: vec![("ADVAPI32.dll", vec!["RegSetValueExW"]), ("x.dll", vec!["#7", "WinExec"])], ..Pe::default() };
        let whole = pe.build();
        for at in 0..whole.len() {
            for v in [0x00, 0xFF, 0x80, 0x7F] {
                let mut bytes = whole.clone();
                bytes[at] = v;
                let f = look(&bytes);
                assert!(f.functions <= MAX_FUNCTIONS && f.dlls.len() <= DLLS_KEPT);
            }
        }
    }

    #[test]
    fn lying_headers_and_huge_counts_stop_at_the_ceilings() {
        let whole = Pe { imports: vec![("KERNEL32.dll", vec!["Sleep"])], ..Pe::default() }.build();
        let (coff, opt) = (0x84usize, 0x98usize);
        // 65535 sections.
        let mut b = whole.clone();
        b[coff + 2..coff + 4].copy_from_slice(&0xFFFFu16.to_le_bytes());
        assert_eq!(look(&b).kind, Kind::Damaged("its section count makes no sense"));
        // A header that points past the end.
        let mut b = whole.clone();
        b[0x3C..0x40].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        assert!(matches!(look(&b).kind, Kind::Damaged(_)));
        // An optional header that claims to be huge: the section table is past the end.
        let mut b = whole.clone();
        b[coff + 16..coff + 18].copy_from_slice(&0xFFFFu16.to_le_bytes());
        assert_eq!(look(&b).kind, Kind::Damaged("its section table is cut short"));
        // An import table at an address no section holds.
        let mut b = whole.clone();
        b[opt + 120..opt + 124].copy_from_slice(&0x7FFF_0000u32.to_le_bytes());
        let f = look(&b);
        assert_eq!((f.kind.clone(), f.functions), (Kind::Dll64, 0));
        assert_eq!(f.packed, ["its import table does not add up"]);
        // A section that claims four gigabytes: nothing is read past the file.
        let mut b = whole.clone();
        let sec = opt + 240;
        b[sec + 8..sec + 12].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        b[sec + 16..sec + 20].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        let _ = look(&b);
        // An import table that never ends: descriptors that all point at
        // themselves, and a thunk list with no zero. It stops at the ceilings.
        let mut body = Vec::new();
        for _ in 0..3000 {
            let mut d = [0u8; 20];
            d[0..4].copy_from_slice(&0x1000u32.to_le_bytes());
            d[12..16].copy_from_slice(&0x1000u32.to_le_bytes());
            d[16..20].copy_from_slice(&0x1000u32.to_le_bytes());
            body.extend_from_slice(&d);
        }
        let mut b = Pe { code: body.clone(), imports: Vec::new(), ..Pe::default() }.build();
        // The import directory points at the code (the build's own table is one empty entry of 20 bytes).
        b[opt + 120..opt + 124].copy_from_slice(&(0x1000u32 + 20).to_le_bytes());
        b[opt + 124..opt + 128].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        let f = look(&b);
        assert!(f.functions <= MAX_FUNCTIONS);
        assert!(f.dlls.len() <= DLLS_KEPT);
        assert!(f.packed.iter().any(|p| p == "its import table does not add up"));
    }

    #[test]
    fn names_that_are_not_names_are_not_shown() {
        // A DLL name with control bytes in it is not kept.
        let mut bytes = Pe { imports: vec![("KERNEL32.dll", vec!["Sleep"])], ..Pe::default() }.build();
        let at = bytes.windows(8).position(|w| w == b"KERNEL32").unwrap();
        bytes[at] = 0x07;
        let f = look(&bytes);
        assert!(f.dlls.is_empty());
        // A name with no end within the ceiling is not one.
        let long = vec![b'A'; MAX_NAME + 50];
        assert_eq!(Bytes(&long).name(0), None);
    }

    #[test]
    fn the_wording_says_can_and_never_more() {
        for c in Capability::ALL {
            assert!(c.words().starts_with("can "), "{c:?}");
        }
        let all = Capability::ALL.iter().map(|c| c.words()).collect::<Vec<_>>().join(" ");
        for word in ["safe", "verified", "virus", "clean", "does "] {
            assert!(!all.contains(word), "{word}");
        }
    }

    #[test]
    fn entropy_is_zero_for_one_value_and_eight_for_all() {
        assert_eq!(entropy(&[]), 0.0);
        assert_eq!(entropy(&[7; 4096]), 0.0);
        let all: Vec<u8> = (0..=255u8).cycle().take(4096).collect();
        assert!((entropy(&all) - 8.0).abs() < 1e-9);
    }
}
