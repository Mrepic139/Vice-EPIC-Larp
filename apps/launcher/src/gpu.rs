//! The graphics card the game will run on, as `larp.exe` picks it (the
//! first high-performance hardware adapter), and what that means for the
//! console and settings the launcher recommends.

/// The card the launcher found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    /// Memory of its own, in MB.
    pub vram_mb: u64,
    /// The driver package's version as DXGI gives it (`a.b.c.d` in four
    /// 16-bit parts, [`Card::driver_text`]): the number larp's pipeline
    /// folders are named by. None when Windows does not say.
    pub driver: Option<u64>,
}

pub const AMD: u32 = 0x1002;
pub const NVIDIA: u32 = 0x10de;
pub const INTEL: u32 = 0x8086;

/// The line `larp setup` draws: Series X from 15 GiB of the card's own
/// memory (16 GB cards report a little under 16,384 MB), Series S below.
pub const SERIES_X_FROM_MB: u64 = 15 * 1024;

impl Card {
    pub fn vendor_name(&self) -> &'static str {
        match self.vendor {
            AMD => "AMD",
            NVIDIA => "NVIDIA",
            INTEL => "Intel",
            _ => "Other",
        }
    }

    /// The console `larp setup` would pick for this card.
    pub fn recommended_console(&self) -> &'static str {
        if self.vram_mb >= SERIES_X_FROM_MB {
            "series-x"
        } else {
            "series-s"
        }
    }

    /// The upscaler and frame generator that suit the card.
    pub fn recommended_upscaler(&self) -> &'static str {
        if self.vendor == NVIDIA { "dlss" } else { "fsr" }
    }

    /// The driver's version as Windows shows it (`32.0.21001.9024`), as
    /// the Shaders card names it (`crate::prep::protocol::Card`).
    pub fn driver_text(&self) -> Option<String> {
        let driver = self.driver?;
        Some(crate::prep::protocol::Card { adapter: "", driver, mode: "" }.driver_text())
    }

    /// The AMD generation, by PCI device id (as `larp_gpu::amdgen`).
    pub fn amd_generation(&self) -> Option<&'static str> {
        (self.vendor == AMD)
            .then(|| amd_generation(self.device))
            .flatten()
    }

    /// One line about the card for the home page.
    pub fn summary(&self) -> String {
        let generation = self
            .amd_generation()
            .map(|g| format!(", {g}"))
            .unwrap_or_default();
        format!(
            "{} ({}{generation}), {:.1} GB of its own memory",
            self.name,
            self.vendor_name(),
            self.vram_mb as f64 / 1024.0
        )
    }

    /// Advice for this card, shown under its name.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        match self.vendor {
            AMD => {
                if self.amd_generation() == Some("RDNA 4") {
                    notes.push(
                        "RX 9000 series: ViceLarp carries the larp-amd fixes for this card (split joins, tile maps after copies, released render targets). FSR 4 upscaling and FSR frame generation are the best fit."
                            .into(),
                    );
                } else {
                    notes.push(
                        "AMD card: FSR upscaling and FSR frame generation are the best fit.".into(),
                    );
                }
                notes.push("Keep the Adrenalin driver current: older drivers lack the byte-offset views larp uses.".into());
            }
            NVIDIA => {
                notes.push("NVIDIA card: run the shader heap fix once (Tools) to prevent 0x887A0005 device-lost crashes.".into());
            }
            INTEL => {
                notes.push(
                    "Intel graphics: start with Series S, 1080p and a 30 or 60 fps cap.".into(),
                );
            }
            _ => {}
        }
        if crate::potato::suits(self.vram_mb) {
            notes.push(
                "6 GB of card memory or less: Potato mode (Graphics page) is made for this card; it asks before it changes anything."
                    .into(),
            );
        } else if self.vram_mb < 8 * 1024 {
            notes.push(
                "Less than 8 GB of card memory: Series S at 1080p or lower is the safe choice."
                    .into(),
            );
        }
        notes
    }
}

/// The AMD generation of a PCI device id; `None` for ids outside the known
/// ranges.
pub fn amd_generation(device: u32) -> Option<&'static str> {
    match device {
        0x7310..=0x737f => Some("RDNA 1"),
        0x73a0..=0x73ef | 0x73ff | 0x7420..=0x743f => Some("RDNA 2"),
        // 0x73f0: the RX 7600M XT, a Navi 33 inside Navi 23's ids.
        0x73f0 | 0x7440..=0x749f => Some("RDNA 3"),
        0x7500..=0x75ff => Some("RDNA 4"),
        _ => None,
    }
}

/// The first high-performance hardware adapter, and the primary display's
/// refresh rate.
#[cfg(windows)]
pub fn detect() -> (Option<Card>, Option<u32>) {
    (first_card(), refresh_hz())
}

/// The preview's stand-in: an RX 9070 XT on a 165 Hz display, or with
/// `LARPCITY_PREVIEW_CARD=4gb` an RX 6500 XT (4 GB) on a 60 Hz one, or
/// with `LARPCITY_PREVIEW_CARD=laptop` a laptop card with a long name on a
/// 240 Hz one.
#[cfg(not(windows))]
pub fn detect() -> (Option<Card>, Option<u32>) {
    if std::env::var("LARPCITY_PREVIEW_CARD").as_deref() == Ok("4gb") {
        let card = Card {
            name: "AMD Radeon RX 6500 XT".into(),
            vendor: AMD,
            device: 0x743f,
            vram_mb: 4_080,
            driver: Some(PREVIEW_DRIVER),
        };
        return (Some(card), Some(60));
    }
    if std::env::var("LARPCITY_PREVIEW_CARD").as_deref() == Ok("laptop") {
        let card = Card {
            name: "NVIDIA GeForce RTX 5090 D Laptop GPU".into(),
            vendor: NVIDIA,
            device: 0x2c58,
            vram_mb: 24_463,
            driver: Some(PREVIEW_DRIVER),
        };
        return (Some(card), Some(240));
    }
    let card = Card {
        name: "AMD Radeon RX 9070 XT".into(),
        vendor: AMD,
        device: 0x7550,
        vram_mb: 16_304,
        driver: Some(PREVIEW_DRIVER),
    };
    (Some(card), Some(165))
}

/// The preview card's driver: 32.0.21001.9024.
#[cfg(not(windows))]
const PREVIEW_DRIVER: u64 = 0x0020_0000_5209_2340;

/// The driver of the card [`detect`] finds, as larp names its pipelines'
/// folder by it (DXGI's `CheckInterfaceSupport`, the driver package's
/// version): a driver update changes it. Asks Windows only, makes no
/// device. None when Windows does not say.
#[cfg(windows)]
pub fn driver() -> Option<u64> {
    first_adapter()?.1.driver
}

/// The preview's stand-in driver.
#[cfg(not(windows))]
pub fn driver() -> Option<u64> {
    Some(PREVIEW_DRIVER)
}

/// The PC's own memory in GiB, rounded down as `larp.exe` counts it for its
/// compile workers (`larp_gpu::pipeline::make::total_ram_gib`); none when
/// Windows does not say.
#[cfg(windows)]
pub fn ram_gib() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a sized MEMORYSTATUSEX the call fills in.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    (status.ullTotalPhys > 0).then_some(status.ullTotalPhys >> 30)
}

/// Not known off Windows (the preview).
#[cfg(not(windows))]
pub fn ram_gib() -> Option<u64> {
    None
}

#[cfg(windows)]
fn first_card() -> Option<Card> {
    first_adapter().map(|(_, card)| card)
}

/// The first high-performance hardware adapter and what the launcher shows
/// of it: the card the game runs on, and the one the FSR pre-check asks
/// about (`crate::fsrprobe`).
#[cfg(windows)]
pub fn first_adapter() -> Option<(windows::Win32::Graphics::Dxgi::IDXGIAdapter1, Card)> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS,
        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIDevice, IDXGIFactory6,
    };
    use windows::core::Interface;
    // SAFETY: plain DXGI queries on objects this function owns.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        for i in 0..16 {
            let Ok(adapter) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                i,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            ) else {
                break;
            };
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            // The driver package's version, as larp reads it for its
            // pipeline folders (shared by the card's D3D9 to D3D12 drivers).
            let driver = adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok().map(|v| v as u64);
            let card = Card {
                name: String::from_utf16_lossy(&desc.Description[..end])
                    .trim()
                    .to_owned(),
                vendor: desc.VendorId,
                device: desc.DeviceId,
                vram_mb: (desc.DedicatedVideoMemory >> 20) as u64,
                driver,
            };
            return Some((adapter, card));
        }
        None
    }
}

/// The primary display's refresh rate now (also read by the Tools page's
/// "This PC" panel, `crate::telemetry`).
#[cfg(windows)]
pub fn refresh_hz() -> Option<u32> {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    use windows::core::PCWSTR;
    // SAFETY: a query of the primary display into a zeroed DEVMODEW of the
    // size its dmSize names.
    unsafe {
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = size_of::<DEVMODEW>() as u16;
        let ok = EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut mode).as_bool();
        let hz = mode.dmDisplayFrequency;
        (ok && (24..=1000).contains(&hz)).then_some(hz)
    }
}

/// The primary display's size in pixels now (`crate::fitscreen`).
#[cfg(windows)]
pub fn display_size() -> Option<(u32, u32)> {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    use windows::core::PCWSTR;
    // SAFETY: a query of the primary display into a zeroed DEVMODEW of the
    // size its dmSize names.
    unsafe {
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = size_of::<DEVMODEW>() as u16;
        let ok = EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut mode).as_bool();
        let size = (mode.dmPelsWidth, mode.dmPelsHeight);
        (ok && (320..=16_384).contains(&size.0) && (200..=16_384).contains(&size.1)).then_some(size)
    }
}

/// The preview's stand-in, beside [`detect`]'s: 2560x1440, or 1920x1080
/// with `LARPCITY_PREVIEW_CARD=4gb`, or 2560x1600 with `laptop`.
#[cfg(not(windows))]
pub fn display_size() -> Option<(u32, u32)> {
    match std::env::var("LARPCITY_PREVIEW_CARD").as_deref() {
        Ok("4gb") => Some((1920, 1080)),
        Ok("laptop") => Some((2560, 1600)),
        _ => Some((2560, 1440)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(vendor: u32, device: u32, vram_mb: u64) -> Card {
        Card {
            name: "card".into(),
            vendor,
            device,
            vram_mb,
            driver: None,
        }
    }

    #[test]
    fn the_rx_9070_is_rdna4_and_gets_series_x() {
        // RX 9070 / 9070 XT: Navi 48, 16 GB (reported a little under 16,384 MB).
        let c = card(AMD, 0x7550, 16_304);
        assert_eq!(c.amd_generation(), Some("RDNA 4"));
        assert_eq!(c.recommended_console(), "series-x");
        assert_eq!(c.recommended_upscaler(), "fsr");
        assert!(c.notes()[0].starts_with("RX 9000"));
    }

    #[test]
    fn consoles_follow_larp_setup() {
        for (mb, want) in [
            (24_560, "series-x"),
            (15_872, "series-x"),
            (12_272, "series-s"),
            (8_188, "series-s"),
            (0, "series-s"),
        ] {
            assert_eq!(card(NVIDIA, 0x2684, mb).recommended_console(), want, "{mb}");
        }
    }

    #[test]
    fn generations_by_device_id() {
        assert_eq!(amd_generation(0x731f), Some("RDNA 1"));
        assert_eq!(amd_generation(0x73bf), Some("RDNA 2"));
        assert_eq!(amd_generation(0x744c), Some("RDNA 3"));
        assert_eq!(amd_generation(0x73f0), Some("RDNA 3"));
        assert_eq!(amd_generation(0x7590), Some("RDNA 4"));
        assert_eq!(amd_generation(0x1638), None);
        assert_eq!(card(NVIDIA, 0x7550, 1).amd_generation(), None);
    }

    #[test]
    fn the_driver_reads_as_windows_shows_it() {
        let mut c = card(AMD, 0x7550, 16_304);
        assert_eq!(c.driver_text(), None);
        c.driver = Some(0x0020_0000_5209_2340);
        assert_eq!(c.driver_text().as_deref(), Some("32.0.21001.9024"));
    }
}
