//! The local time zone's UTC offset at an instant, so the savings dashboard can bucket by local
//! day without a date-time dependency. On Unix it asks `localtime_r`, which honours `TZ` and
//! `/etc/localtime`; elsewhere the offset is 0 (UTC).

/// Seconds east of UTC in the local time zone at `ts` (seconds since the Unix epoch). 0 when
/// the zone can't be determined.
#[cfg(unix)]
pub fn local_offset(ts: i64) -> i64 {
    // `time_t` is narrower than i64 on some targets, where this conversion can fail.
    #[allow(clippy::useless_conversion)]
    let Some(t) = libc::time_t::try_from(ts).ok() else {
        return 0;
    };
    // SAFETY: `tm` is a plain C struct of integers and a pointer, for which all zeroes is valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers come from live references, and `localtime_r` writes only to `tm`.
    let filled = unsafe { libc::localtime_r(&t, &mut tm) };
    if filled.is_null() {
        return 0;
    }
    // `tm_gmtoff` is a C long, narrower than i64 on some targets.
    #[allow(clippy::unnecessary_cast)]
    let offset = tm.tm_gmtoff as i64;
    offset
}

/// Seconds east of UTC at `ts`: 0, as only Unix zones are read.
#[cfg(not(unix))]
pub fn local_offset(_ts: i64) -> i64 {
    0
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn offsets_are_in_range() {
        for ts in [0, 1_750_000_000] {
            let offset = local_offset(ts);
            assert!((-50_400..=50_400).contains(&offset), "{ts}: {offset}");
        }
    }
}
