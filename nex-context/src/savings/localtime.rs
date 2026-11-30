//! The local time zone's UTC offset at an instant, read from the system's TZif data, so the
//! savings dashboard can bucket by local day without a date-time dependency.
//!
//! STUB: a later part writes it.

/// Seconds east of UTC in the local time zone at `ts` (seconds since the Unix epoch). 0 when
/// the zone can't be determined.
pub fn local_offset(ts: i64) -> i64 {
    let _ = ts;
    0
}
