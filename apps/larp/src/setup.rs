//! `larp setup`: the console model for this PC, picked by how much memory
//! its graphics card has, and kept as the settings menu's choice
//! (`console` in the menu's own file beside `settings.ini`). `larp run`
//! without `--console` starts the title as that console, so one launcher
//! (`docs/launchers/Play.cmd`) serves every card instead of a Series S and a
//! Series X copy of each.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::Console;

/// From here on the card gets Series X: 16 GB cards, as the setup guide and
/// the troubleshooting table say (8-12 GB cards removed the device on Series X
/// until moved to Series S). Cards sold as 16 GB report a little less than
/// 16,384 MB of their own memory (the driver and the firmware keep some), so
/// the line is drawn at 15 GiB: far above the 12 GB cards (about 12,272 MB).
const SERIES_X_FROM_MB: u64 = 15 * 1024;

/// The console for a card with `own_mb` MB of its own memory, and why.
fn pick(own_mb: u64) -> (Console, &'static str) {
    if own_mb >= SERIES_X_FROM_MB {
        (Console::SeriesX, "the card has 16 GB or more, room for the Series X's textures and geometry")
    } else {
        (
            Console::SeriesS,
            "the card has less than 16 GB; the Series S's smaller texture and geometry budget keeps it from running out",
        )
    }
}

fn value(console: Console) -> &'static str {
    match console {
        Console::SeriesX => "series-x",
        Console::SeriesS => "series-s",
    }
}

fn name(console: Console) -> &'static str {
    match console {
        Console::SeriesX => "Series X",
        Console::SeriesS => "Series S",
    }
}

/// `larp setup`: `game` is the title's executable (as `larp run` is given
/// it) or its folder. With `if_unset`, a console already chosen (in F10 or
/// by an earlier setup) is kept and the card is not asked: what a launcher
/// runs at every start, so a choice made since stays.
pub fn run(game: &Path, dry_run: bool, if_unset: bool) -> Result<()> {
    let settings = settings_file(game)?;
    let menu = settings.with_file_name("menu_style.ini");
    if if_unset && let Some(series_s) = larp_hle::settings::chosen_console(&settings) {
        let chosen = if series_s { Console::SeriesS } else { Console::SeriesX };
        println!("console        {}, chosen earlier: kept (F10 > Display > Console changes it)", name(chosen));
        return Ok(());
    }
    let Some((card, own_mb)) = card() else {
        bail!(
            "the graphics card's memory could not be read, so no console is picked; choose it in F10 > Display > Console, \
             or give `larp run` --console series-x or series-s"
        );
    };
    let (console, why) = pick(own_mb);
    println!("card           {card}, {own_mb} MB of its own memory");
    println!("console        {}: {why}", name(console));
    if dry_run {
        println!("dry run        nothing written (would write console = {} to {})", value(console), menu.display());
        return Ok(());
    }
    larp_hle::settings::choose_console(&settings, console == Console::SeriesS)
        .with_context(|| format!("writing {}", menu.display()))?;
    println!("saved          console = {} in {}", value(console), menu.display());
    println!("               `larp run` without --console starts as the {}; F10 > Display > Console changes it", name(console));
    Ok(())
}

/// The title's settings file, where `larp run` finds it: under the data
/// directory, by the title id in the `MicrosoftGame.config` beside the
/// executable. Nothing is made here, so a dry run leaves no folder behind.
fn settings_file(game: &Path) -> Result<PathBuf> {
    let dir = if game.is_dir() { game } else { game.parent().unwrap_or(Path::new(".")) };
    let manifest = dir.join("MicrosoftGame.config");
    let text = std::fs::read_to_string(&manifest)
        .with_context(|| format!("reading {} (is this the game's executable or folder?)", manifest.display()))?;
    // `larp run` keeps a title without an id under `00000000`; a manifest
    // without one is no game's, so nothing is written for it.
    let id = larp_hle::runtime::Title::from_manifest(&text).id;
    if id == 0 {
        bail!("{} names no title id (Game/TitleId)", manifest.display());
    }
    let cfg = larp_core::Config::load()?;
    let settings = cfg.data_dir.join(format!("{id:08X}")).join("settings.ini");
    larp_core::ensure_outside_repo(&settings)?;
    Ok(settings)
}

/// The first hardware adapter in the system's high-performance order, the
/// one the host device is made on (`larp_gpu` `create_host_device`): its
/// name and its own memory in MB.
#[cfg(windows)]
fn card() -> Option<(String, u64)> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory2, IDXGIAdapter1, IDXGIFactory6, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS,
        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
    };
    // SAFETY: a new factory, and its adapters' descriptions filled into our structures.
    let desc = unsafe {
        let factory = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        (0..)
            .map_while(|i| {
                factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).ok()
            })
            .filter_map(|adapter| adapter.GetDesc1().ok())
            .find(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)?
    };
    let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
    let name = String::from_utf16_lossy(&desc.Description[..end]).trim().to_owned();
    Some((name, (desc.DedicatedVideoMemory >> 20) as u64))
}

/// Off Windows there is no DXGI to ask.
#[cfg(not(windows))]
fn card() -> Option<(String, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::{pick, value, SERIES_X_FROM_MB};

    #[test]
    fn sixteen_gb_cards_get_series_x_and_smaller_ones_series_s() {
        let console = |mb| value(pick(mb).0);
        // 24, 20 and 16 GB cards as they report themselves, a little under the
        // size on the box (an RX 9070 / 9070 XT reports about 16,304 MB).
        assert_eq!(console(24_560), "series-x");
        assert_eq!(console(20_464), "series-x");
        assert_eq!(console(16_304), "series-x");
        assert_eq!(console(15_872), "series-x");
        // 12 GB, 10 GB, 8 GB, 6 GB, and a card that reports none of its own.
        assert_eq!(console(12_272), "series-s");
        assert_eq!(console(10_240), "series-s");
        assert_eq!(console(8_188), "series-s");
        assert_eq!(console(6_144), "series-s");
        assert_eq!(console(0), "series-s");
        assert_eq!(console(SERIES_X_FROM_MB - 1), "series-s");
    }
}
