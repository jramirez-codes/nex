//! The local time zone's UTC offset at an instant, read from the system's TZif data, so the
//! savings dashboard can bucket by local day without a date-time dependency.
//!
//! The zone is the file `TZ` names (`/etc/localtime` when unset). Its transitions cover the
//! past; the POSIX rule in its footer covers everything after the last one. A `TZ` that names
//! no file is read as such a rule. Only Unix reads files: elsewhere the offset is 0.

use std::path::PathBuf;
use std::sync::OnceLock;

const DAY: i64 = 86_400;

/// Seconds east of UTC in the local time zone at `ts` (seconds since the Unix epoch). 0 when
/// the zone can't be determined.
pub fn local_offset(ts: i64) -> i64 {
    static ZONE: OnceLock<Option<Zone>> = OnceLock::new();
    ZONE.get_or_init(load_zone).as_ref().map_or(0, |zone| zone_offset(zone, ts))
}

/// The local zone: from its file, else from `TZ` read as a rule.
fn load_zone() -> Option<Zone> {
    if cfg!(not(unix)) {
        return None;
    }
    match zone_file().and_then(|file| std::fs::read(file).ok()) {
        Some(bytes) => parse_tzif(&bytes),
        None => parse_posix(std::env::var("TZ").ok()?.as_str()).map(rule_zone),
    }
}

/// A zone that follows `rule` at every instant: its one transition is before all of them.
fn rule_zone(rule: Rule) -> Zone {
    Zone { transitions: vec![i64::MIN], idx: vec![0], types: vec![(0, false)], footer: Some(rule) }
}

/// The TZif file of the local zone, going by `TZ`.
fn zone_file() -> Option<PathBuf> {
    if cfg!(not(unix)) {
        return None;
    }
    let Some(tz) = std::env::var_os("TZ") else {
        return Some(PathBuf::from("/etc/localtime"));
    };
    // Set but empty is UTC (POSIX, glibc): no file, so the caller falls back to UTC.
    if tz.is_empty() {
        return None;
    }
    let tz = tz.to_str()?;
    let name = tz.strip_prefix(':').unwrap_or(tz);
    if name.starts_with('/') {
        Some(PathBuf::from(name))
    } else if name.contains("..") {
        None
    } else {
        Some(PathBuf::from("/usr/share/zoneinfo").join(name))
    }
}

/// What a TZif file says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Zone {
    /// When the offset changes, ascending.
    transitions: Vec<i64>,
    /// For each transition, the index in `types` of what starts then.
    idx: Vec<u8>,
    /// `(utoff, isdst)`.
    types: Vec<(i32, bool)>,
    /// The rule for instants after the last transition.
    footer: Option<Rule>,
}

/// The six counts of a TZif header.
struct Counts {
    isut: usize,
    isstd: usize,
    leap: usize,
    time: usize,
    types: usize,
    chars: usize,
}

/// The next `n` bytes of `rest`, which moves past them.
fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let head = rest.get(..n)?;
    *rest = rest.get(n..)?;
    Some(head)
}

/// A TZif header: its version byte and counts.
fn read_header(rest: &mut &[u8]) -> Option<(u8, Counts)> {
    if take(rest, 4)? != b"TZif" {
        return None;
    }
    let version = *take(rest, 1)?.first()?;
    take(rest, 15)?;
    let mut count = || usize::try_from(u32::from_be_bytes(take(rest, 4)?.try_into().ok()?)).ok();
    // Fields are read in the order written.
    let counts = Counts { isut: count()?, isstd: count()?, leap: count()?, time: count()?, types: count()?, chars: count()? };
    Some((version, counts))
}

/// A data block whose times are `width` bytes (4 or 8), without a footer.
fn read_data(rest: &mut &[u8], counts: &Counts, width: usize) -> Option<Zone> {
    let times = take(rest, counts.time.checked_mul(width)?)?;
    let idx = take(rest, counts.time)?.to_vec();
    let types = take(rest, counts.types.checked_mul(6)?)?;
    take(rest, counts.chars)?;
    take(rest, counts.leap.checked_mul(width + 4)?)?;
    take(rest, counts.isstd)?;
    take(rest, counts.isut)?;

    let transitions = times
        .chunks_exact(width)
        .map(|t| match width {
            4 => Some(i64::from(i32::from_be_bytes(t.try_into().ok()?))),
            _ => Some(i64::from_be_bytes(t.try_into().ok()?)),
        })
        .collect::<Option<Vec<i64>>>()?;
    let types =
        types.chunks_exact(6).map(|t| Some((i32::from_be_bytes(t.get(..4)?.try_into().ok()?), *t.get(4)? != 0))).collect::<Option<Vec<_>>>()?;
    let sorted = transitions.is_sorted();
    let in_range = idx.iter().all(|&i| usize::from(i) < types.len());
    (sorted && in_range && !types.is_empty()).then_some(Zone { transitions, idx, types, footer: None })
}

/// Parse a TZif file. For version 2 and up, the 64-bit data and the footer. `None` when the
/// bytes aren't a consistent one.
fn parse_tzif(bytes: &[u8]) -> Option<Zone> {
    let mut rest = bytes;
    let (version, counts) = read_header(&mut rest)?;
    let v1 = read_data(&mut rest, &counts, 4);
    if version < b'2' {
        return v1;
    }
    // The v1 data was only read to skip it: slim files leave it empty.
    let mut rest = skip_v1(bytes, &counts)?;
    let (_, counts) = read_header(&mut rest)?;
    let mut zone = read_data(&mut rest, &counts, 8)?;
    let footer = rest.strip_prefix(b"\n")?;
    let end = footer.iter().position(|&b| b == b'\n')?;
    zone.footer = std::str::from_utf8(footer.get(..end)?).ok().and_then(parse_posix);
    Some(zone)
}

/// What follows the first header and its data.
fn skip_v1<'a>(bytes: &'a [u8], counts: &Counts) -> Option<&'a [u8]> {
    let len = [counts.time.checked_mul(5)?, counts.types.checked_mul(6)?, counts.chars, counts.leap.checked_mul(8)?, counts.isstd, counts.isut]
        .into_iter()
        .try_fold(44usize, usize::checked_add)?;
    bytes.get(len..)
}

/// A day of the year as `Mm.w.d`: the `week`-th `weekday` (0 is Sunday) of `month`, where week
/// 5 is the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MRule {
    month: u32,
    week: u32,
    weekday: u32,
}

/// A POSIX TZ rule. Offsets are seconds east of UTC; a switch is a day and the local seconds
/// after its midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    Fixed(i64),
    Dst { std: i64, dst: i64, start: (MRule, i64), end: (MRule, i64) },
}

/// Parse a POSIX TZ string: `std offset [dst [offset] [,start[/time],end[/time]]]`. DST given
/// without rules, or with `Jn` or `n` ones, is read as standard time all year.
fn parse_posix(s: &str) -> Option<Rule> {
    let mut s = s;
    parse_name(&mut s)?;
    // POSIX offsets count west of Greenwich.
    let std = -parse_time(&mut s, 24)?;
    if s.is_empty() {
        return Some(Rule::Fixed(std));
    }
    parse_name(&mut s)?;
    let dst = if s.is_empty() || s.starts_with(',') { std + 3600 } else { -parse_time(&mut s, 24)? };
    if s.is_empty() {
        return Some(Rule::Fixed(std));
    }
    s = s.strip_prefix(',')?;
    if julian(s) {
        return Some(Rule::Fixed(std));
    }
    let start = parse_switch(&mut s)?;
    s = s.strip_prefix(',')?;
    if julian(s) {
        return Some(Rule::Fixed(std));
    }
    let end = parse_switch(&mut s)?;
    s.is_empty().then_some(Rule::Dst { std, dst, start, end })
}

/// Whether `s` starts with a `Jn` or `n` day.
fn julian(s: &str) -> bool {
    s.starts_with(|c: char| c == 'J' || c.is_ascii_digit())
}

/// Skip a zone name: 3 or more letters, or `<…>` of letters, digits and signs.
fn parse_name(s: &mut &str) -> Option<()> {
    if let Some(quoted) = s.strip_prefix('<') {
        let (name, rest) = quoted.split_once('>')?;
        let valid = name.len() >= 3 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-');
        *s = rest;
        return valid.then_some(());
    }
    let len = s.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len());
    *s = s.get(len..)?;
    (len >= 3).then_some(())
}

/// A number of up to 3 digits no greater than `max`.
fn parse_number(s: &mut &str, max: i64) -> Option<i64> {
    let len = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if len > 3 {
        return None;
    }
    let n = s.get(..len)?.parse().ok()?;
    *s = s.get(len..)?;
    (n <= max).then_some(n)
}

/// `[+-]hh[:mm[:ss]]` in seconds, with at most `max_hours` hours.
fn parse_time(s: &mut &str, max_hours: i64) -> Option<i64> {
    let sign = if let Some(rest) = s.strip_prefix('-') {
        *s = rest;
        -1
    } else {
        *s = s.strip_prefix('+').unwrap_or(s);
        1
    };
    let mut secs = parse_number(s, max_hours)? * 3600;
    for unit in [60, 1] {
        let Some(rest) = s.strip_prefix(':') else { break };
        *s = rest;
        secs += parse_number(s, 59)? * unit;
    }
    Some(sign * secs)
}

/// `Mm.w.d[/time]`; the time defaults to 02:00:00.
fn parse_switch(s: &mut &str) -> Option<(MRule, i64)> {
    *s = s.strip_prefix('M')?;
    let month = parse_number(s, 12)?;
    *s = s.strip_prefix('.')?;
    let week = parse_number(s, 5)?;
    *s = s.strip_prefix('.')?;
    let weekday = parse_number(s, 6)?;
    if month == 0 || week == 0 {
        return None;
    }
    let time = match s.strip_prefix('/') {
        Some(rest) => {
            *s = rest;
            parse_time(s, 167)?
        }
        None => 2 * 3600,
    };
    let rule = MRule { month: u32::try_from(month).ok()?, week: u32::try_from(week).ok()?, weekday: u32::try_from(weekday).ok()? };
    Some((rule, time))
}

/// Days from 1970-01-01 to the date `y-m-d` (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The `(year, month, day)` `days` after 1970-01-01: the inverse of [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    // Both are in range of u32: `d` is 1..=31 and `m` is 1..=12.
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// The weekday of the day `days` after 1970-01-01, a Thursday; 0 is Sunday.
fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

/// The wall-clock instant of a switch in `year`, as if local time were UTC.
fn local_wall(year: i64, (rule, secs): (MRule, i64)) -> i64 {
    let first = days_from_civil(year, rule.month, 1);
    let next = if rule.month == 12 { days_from_civil(year + 1, 1, 1) } else { days_from_civil(year, rule.month + 1, 1) };
    let mut day = first + (i64::from(rule.weekday) - weekday(first)).rem_euclid(7) + 7 * (i64::from(rule.week) - 1);
    if day >= next {
        day -= 7;
    }
    day.saturating_mul(DAY).saturating_add(secs)
}

/// The offset `rule` gives at `ts`, going by the switches in the UTC year of `ts`.
fn rule_offset(rule: &Rule, ts: i64) -> i64 {
    match *rule {
        Rule::Fixed(offset) => offset,
        Rule::Dst { std, dst, start, end } => {
            let (year, _, _) = civil_from_days(ts.div_euclid(DAY));
            let start = local_wall(year, start).saturating_sub(std);
            let end = local_wall(year, end).saturating_sub(dst);
            let summer = if start < end { start <= ts && ts < end } else { ts >= start || ts < end };
            if summer { dst } else { std }
        }
    }
}

/// The offset `zone` gives at `ts`.
fn zone_offset(zone: &Zone, ts: i64) -> i64 {
    let after = zone.transitions.partition_point(|&t| t <= ts);
    let Some(last) = after.checked_sub(1) else {
        // No transitions at all: the footer rule covers every instant (RFC 8536).
        if zone.transitions.is_empty()
            && let Some(rule) = &zone.footer
        {
            return rule_offset(rule, ts);
        }
        let first = zone.types.iter().find(|(_, isdst)| !isdst).or_else(|| zone.types.first());
        return first.map_or(0, |&(utoff, _)| i64::from(utoff));
    };
    if let Some(rule) = &zone.footer
        && zone.transitions.last().is_some_and(|&t| ts > t)
    {
        return rule_offset(rule, ts);
    }
    zone.idx.get(last).and_then(|&i| zone.types.get(usize::from(i))).map_or(0, |&(utoff, _)| i64::from(utoff))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW_YORK: &str = "EST5EDT,M3.2.0,M11.1.0";

    /// The Unix time of a UTC date and time.
    fn utc(y: i64, m: u32, d: u32, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * DAY + h * 3600 + min * 60
    }

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 1, 1), 20_454);
        assert_eq!(days_from_civil(2026, 1, 1), 1_767_225_600 / DAY);
        for days in -800_000..100_000 {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!((weekday(0), weekday(3), weekday(-1)), (4, 0, 3));
    }

    #[test]
    fn posix_strings() {
        assert_eq!(parse_posix("UTC0"), Some(Rule::Fixed(0)));
        assert_eq!(parse_posix("<+0330>-3:30"), Some(Rule::Fixed(12_600)));
        let m = |month, week, weekday| MRule { month, week, weekday };
        assert_eq!(parse_posix(NEW_YORK), Some(Rule::Dst { std: -18_000, dst: -14_400, start: (m(3, 2, 0), 7200), end: (m(11, 1, 0), 7200) }));
        assert_eq!(
            parse_posix("CET-1CEST,M3.5.0,M10.5.0/3"),
            Some(Rule::Dst { std: 3600, dst: 7200, start: (m(3, 5, 0), 7200), end: (m(10, 5, 0), 10_800) })
        );
        assert_eq!(
            parse_posix("AEST-10AEDT,M10.1.0,M4.1.0/3"),
            Some(Rule::Dst { std: 36_000, dst: 39_600, start: (m(10, 1, 0), 7200), end: (m(4, 1, 0), 10_800) })
        );
        assert_eq!(
            parse_posix("<-02>2<-01>1,M3.5.0/-1,M10.5.0/167"),
            Some(Rule::Dst { std: -7200, dst: -3600, start: (m(3, 5, 0), -3600), end: (m(10, 5, 0), 167 * 3600) })
        );
        for fixed in ["EST5EDT", "EST5EDT4", "EST5EDT,J60,J300", "EST5EDT,60/2,300", "EST5EDT,M3.2.0,J300"] {
            assert_eq!(parse_posix(fixed), Some(Rule::Fixed(-18_000)), "{fixed}");
        }
        for junk in [
            "",
            "junk",
            "America/New_York",
            "ES5",
            "EST",
            "<+03-3",
            "EST99999999999999999999",
            "EST5:99",
            "EST5EDT,",
            "EST5EDT,M3.2.0",
            "EST5EDT,M13.2.0,M11.1.0",
            "EST5EDT,M3.0.0,M11.1.0",
            "EST5EDT,M3.2.7,M11.1.0",
            "EST5EDT,M3.2.0/168,M11.1.0",
            "EST5EDT,M3.2.0,M11.1.0x",
            "é€5",
        ] {
            assert_eq!(parse_posix(junk), None, "{junk}");
        }
    }

    #[test]
    fn a_zone_without_transitions_follows_its_footer() {
        let zone = Zone { transitions: vec![], idx: vec![], types: vec![(-18_000, false)], footer: parse_posix(NEW_YORK) };
        let july = 1_783_000_000; // 2026-07-02
        assert_eq!(zone_offset(&zone, july), -14_400);
    }

    #[test]
    fn rules_switch_at_the_instant() {
        // (rule, instant, offset just before it, offset from it on)
        for (rule, at, before, after) in [
            (NEW_YORK, utc(2026, 3, 8, 7, 0), -18_000, -14_400),
            (NEW_YORK, utc(2026, 11, 1, 6, 0), -14_400, -18_000),
            ("CET-1CEST,M3.5.0,M10.5.0/3", utc(2026, 3, 29, 1, 0), 3600, 7200),
            ("CET-1CEST,M3.5.0,M10.5.0/3", utc(2026, 10, 25, 1, 0), 7200, 3600),
            ("AEST-10AEDT,M10.1.0,M4.1.0/3", utc(2026, 4, 4, 16, 0), 39_600, 36_000),
            ("AEST-10AEDT,M10.1.0,M4.1.0/3", utc(2026, 10, 3, 16, 0), 36_000, 39_600),
        ] {
            let parsed = parse_posix(rule).unwrap();
            assert_eq!(rule_offset(&parsed, at - 1), before, "{rule} before {at}");
            assert_eq!(rule_offset(&parsed, at), after, "{rule} at {at}");
        }
    }

    #[test]
    fn extreme_instants_dont_panic() {
        let zone = rule_zone(parse_posix(NEW_YORK).unwrap());
        for ts in [i64::MIN, i64::MIN + 1, 0, i64::MAX] {
            zone_offset(&zone, ts);
        }
        assert_eq!(zone_offset(&zone, utc(2026, 7, 1, 0, 0)), -14_400);
        assert_eq!(zone_offset(&zone, utc(1950, 1, 1, 0, 0)), -18_000);
    }

    /// A TZif header and data block with `width`-byte times, types of +1h standard (listed
    /// second) and +2h DST (listed first).
    fn block(version: u8, times: &[i64], idx: &[u8], width: usize) -> Vec<u8> {
        let mut out = b"TZif".to_vec();
        out.push(version);
        out.extend([0; 15]);
        for count in [0, 0, 0, times.len() as u32, 2, 4] {
            out.extend(count.to_be_bytes());
        }
        for t in times {
            out.extend(&t.to_be_bytes()[8 - width..]);
        }
        out.extend(idx);
        for (utoff, isdst) in [(7200i32, 1u8), (3600, 0)] {
            out.extend(utoff.to_be_bytes());
            out.extend([isdst, 0]);
        }
        out.extend(b"STD\0");
        out
    }

    fn v2_file() -> Vec<u8> {
        let times = [1000, 2000, 3000];
        let mut file = block(b'2', &times, &[0, 1, 0], 4);
        file.extend(block(b'2', &times, &[0, 1, 0], 8));
        file.extend(b"\nXXX-4\n");
        file
    }

    #[test]
    fn tzif_offsets() {
        let zone = parse_tzif(&v2_file()).unwrap();
        for (ts, offset) in [(0, 3600), (999, 3600), (1000, 7200), (1999, 7200), (2000, 3600), (3000, 7200), (3001, 14_400)] {
            assert_eq!(zone_offset(&zone, ts), offset, "{ts}");
        }
        let v1 = parse_tzif(&block(0, &[1000], &[0], 4)).unwrap();
        assert_eq!((zone_offset(&v1, 999), zone_offset(&v1, 5000)), (3600, 7200));
        assert_eq!(zone_offset(&parse_tzif(&block(0, &[], &[], 4)).unwrap(), 0), 3600);
    }

    #[test]
    fn bad_tzif_is_refused() {
        let file = v2_file();
        for len in 0..file.len() {
            assert_eq!(parse_tzif(&file[..len]), None, "cut at {len}");
        }
        assert_eq!(parse_tzif(b"not a zone file at all, but long enough to hold a header"), None);
        assert_eq!(parse_tzif(&block(0, &[1000], &[2], 4)), None, "type index out of range");
        assert_eq!(parse_tzif(&block(0, &[2000, 1000], &[0, 1], 4)), None, "times out of order");
        let mut huge = b"TZif2".to_vec();
        huge.extend([0; 15]);
        huge.extend([0xff; 24]);
        assert_eq!(parse_tzif(&huge), None);
    }

    #[test]
    fn the_systems_new_york() {
        let Ok(bytes) = std::fs::read("/usr/share/zoneinfo/America/New_York") else {
            return;
        };
        let zone = parse_tzif(&bytes).unwrap();
        assert_eq!(zone_offset(&zone, utc(2026, 1, 15, 12, 0)), -18_000);
        assert_eq!(zone_offset(&zone, utc(2026, 7, 1, 12, 0)), -14_400);
        assert_eq!(zone_offset(&zone, utc(2100, 7, 1, 12, 0)), -14_400);
    }
}
