//! Opt-in pipeline diagnostics.
//!
//! Shot detection applies many filters (window fitting, 3D reconstruction
//! priors, rim distance, residual RMS). When a match yields far fewer shots
//! than the footage contains, the useful question is *which* filter rejected
//! the flights. Every filter bumps a counter here and `dump()` prints the
//! histogram, so the pipeline can be profiled without recompiling.
//!
//! Enabled by setting `SHOTCOACH_DIAG=1`; a no-op otherwise.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

static ENABLED: OnceLock<bool> = OnceLock::new();
static COUNTERS: OnceLock<Mutex<BTreeMap<&'static str, u64>>> = OnceLock::new();

/// Whether diagnostics were enabled at startup (`SHOTCOACH_DIAG`).
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| {
        std::env::var("SHOTCOACH_DIAG")
            .map(|v| !v.is_empty() && v != "0")
            .unwrap_or(false)
    })
}

fn counters() -> &'static Mutex<BTreeMap<&'static str, u64>> {
    COUNTERS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Record one rejection (or acceptance) under `key`.
pub fn bump(key: &'static str) {
    if !enabled() {
        return;
    }
    if let Ok(mut m) = counters().lock() {
        *m.entry(key).or_insert(0) += 1;
    }
}

/// Record `n` occurrences under `key`.
pub fn bump_n(key: &'static str, n: usize) {
    if !enabled() || n == 0 {
        return;
    }
    if let Ok(mut m) = counters().lock() {
        *m.entry(key).or_insert(0) += n as u64;
    }
}

/// Print one per-flight diagnostic line (window time + reject reason).
pub fn log(args: std::fmt::Arguments) {
    if enabled() {
        eprintln!("[diaglog] {args}");
    }
}

/// Print every counter collected so far, sorted by key.
pub fn dump(title: &str) {
    if !enabled() {
        return;
    }
    if let Ok(m) = counters().lock() {
        if m.is_empty() {
            eprintln!("[diag] {title}: no counters");
            return;
        }
        eprintln!("[diag] {title}");
        for (k, v) in m.iter() {
            eprintln!("[diag]   {k:<40} {v:>8}");
        }
    }
    dump_samples(title);
}

/// Reset counters (useful between benchmark runs).
pub fn reset() {
    if !enabled() {
        return;
    }
    if let Ok(mut m) = counters().lock() {
        m.clear();
    }
    if let Ok(mut s) = samples().lock() {
        s.clear();
    }
}

// ── Numeric samples ────────────────────────────────────────────────────────
/// Rejections carry values (release position, apex, rim distance, rms).
/// Counters alone cannot tell a wrong threshold from a broken reconstruction,
/// so rejected flights also record the metric that broke them.
static SAMPLES: OnceLock<Mutex<BTreeMap<&'static str, Vec<f64>>>> = OnceLock::new();

fn samples() -> &'static Mutex<BTreeMap<&'static str, Vec<f64>>> {
    SAMPLES.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Record a numeric sample under `key` (e.g. `"x0"`, `"apex"`, `"rms"`).
pub fn sample(key: &'static str, value: f64) {
    if !enabled() || !value.is_finite() {
        return;
    }
    if let Ok(mut m) = samples().lock() {
        m.entry(key).or_default().push(value);
    }
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let pos = (q * (sorted.len() - 1) as f64).clamp(0.0, (sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
    }
}

/// Print p10/p50/p90 of every recorded sample group.
pub fn dump_samples(title: &str) {
    if !enabled() {
        return;
    }
    if let Ok(m) = samples().lock() {
        if m.is_empty() {
            return;
        }
        eprintln!("[diag] {title} (n / p10 / p50 / p90 / min / max)");
        for (k, v) in m.iter() {
            let mut s = v.clone();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            eprintln!(
                "[diag]   {:<28} n={:<6} {:>9.3} {:>9.3} {:>9.3} {:>9.3} {:>9.3}",
                k,
                s.len(),
                quantile(&s, 0.1),
                quantile(&s, 0.5),
                quantile(&s, 0.9),
                s.first().copied().unwrap_or(f64::NAN),
                s.last().copied().unwrap_or(f64::NAN),
            );
        }
    }
}
