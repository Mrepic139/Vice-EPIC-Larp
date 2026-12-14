//! What the layer gives the run's hitch recorder (`larp_core::hitches`):
//! the counts it keeps already, read at each present ([`sample`]), and its
//! state when a long frame's record is built ([`gauges`]).
//!
//! The counts that have no total of their own (the frame line takes its
//! sums to zero every second) are added to the recorder's where they are
//! counted, with `larp_core::hitches::add`.

use std::sync::atomic::Ordering::Relaxed;

use larp_core::hitches::{COUNTERS, Counter, Gauges};

/// Gives the recorder [`sample`] and [`gauges`], once.
pub(crate) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        larp_core::hitches::sample_with(sample);
        larp_core::hitches::gauges_with(gauges);
    });
}

/// The layer's own totals, at every present of the title's: loads only.
fn sample(now: &mut [u64; COUNTERS]) {
    let [compiled, loaded, ..] = crate::pipeline::host_counts();
    now[Counter::PipelinesCompiled as usize] = compiled;
    now[Counter::PipelinesLoaded as usize] = loaded;
    now[Counter::PipelineDriverUs as usize] = crate::pipeline::in_play_driver_us();
    now[Counter::ShaderTranslateUs as usize] = crate::pipeline::TRANSLATION_NS[0].load(Relaxed) / 1000;
    now[Counter::Draws as usize] = crate::draw::drawn();
}

/// Bytes as whole MB.
fn mb(bytes: u64) -> u64 {
    bytes >> 20
}

/// The layer's state for a record: only when a frame was long, or the file
/// is written. The card's memory is as the layer last asked the system for
/// its own use (`crate::cardmem::last_figures`): no query is made here.
fn gauges() -> Gauges {
    let figures = crate::cardmem::last_figures();
    let pool = crate::pager::pressure_sample();
    Gauges {
        vram_used_mb: figures.map(|f| mb(f.used)),
        vram_budget_mb: figures.map(|f| mb(f.budget)),
        pool_used_mb: pool.map(|p| mb(p.1)),
        pool_budget_mb: pool.map(|p| mb(p.2)),
        pressure: Some(u64::from(crate::cardmem::pressure_level())),
        pipelines_queued: Some(crate::pipeline::making()),
        commit_free_mb: crate::host::available_commit_headroom().map(mb),
        device_lost: crate::host::device_removed(),
        card_clock: crate::host::card_clock_watched(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample fills the layer's own totals and leaves the recorder's.
    #[test]
    fn the_sample_leaves_what_the_recorder_counts_itself() {
        let mut now = [u64::MAX; COUNTERS];
        sample(&mut now);
        for filled in [
            Counter::PipelinesCompiled,
            Counter::PipelinesLoaded,
            Counter::PipelineDriverUs,
            Counter::ShaderTranslateUs,
            Counter::Draws,
        ] {
            assert_ne!(now[filled as usize], u64::MAX, "{filled:?}");
        }
        assert_eq!(now.iter().filter(|&&n| n == u64::MAX).count(), COUNTERS - 5);
        assert_eq!(mb(3 << 20), 3);
    }
}
