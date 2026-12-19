//! A startup trace for measuring how fast the window shows: with `NEX_TRACE_STARTUP=1` set,
//! [`mark`] prints the time since the first mark and since the previous one to stderr, e.g.
//! `nex startup:   41.3 ms (+12.0 ms) config loaded`. Unset (the usual case), a mark costs
//! one relaxed atomic load.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

/// 0: not looked at yet; 1: off; 2: on.
static STATE: AtomicU8 = AtomicU8::new(0);
/// The labels [`mark_first`] has marked.
static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
/// The first mark's time and the last one's.
static TIMES: Mutex<Option<(Instant, Instant)>> = Mutex::new(None);

fn enabled() -> bool {
    match STATE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = std::env::var_os("NEX_TRACE_STARTUP").is_some_and(|v| !v.is_empty() && v != "0");
            STATE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
            on
        }
    }
}

/// Note that startup reached `label` (see the module docs).
pub fn mark(label: &str) {
    if !enabled() {
        return;
    }
    let now = Instant::now();
    let mut times = TIMES.lock().unwrap_or_else(|e| e.into_inner());
    let (start, last) = times.get_or_insert((now, now));
    let total = now.duration_since(*start).as_secs_f64() * 1e3;
    let step = now.duration_since(*last).as_secs_f64() * 1e3;
    *last = now;
    eprintln!("nex startup: {total:8.1} ms (+{step:.1} ms) {label}");
}

/// [`mark`], only the first time it's called with `label`: for points a loop passes many
/// times (the first frame).
pub fn mark_first(label: &'static str) {
    if !enabled() {
        return;
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.contains(&label) {
        seen.push(label);
        drop(seen);
        mark(label);
    }
}

/// Whether [`mark_first`] has marked `label` (always `false` with the trace off).
pub fn seen(label: &str) -> bool {
    enabled() && SEEN.lock().unwrap_or_else(|e| e.into_inner()).contains(&label)
}
