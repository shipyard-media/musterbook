//! Timestamps. On disk, Musterbook writes RFC 3339 with whole seconds:
//! local time with a numeric offset (`2026-12-11T19:47:54-08:00`) for `created`/`updated`
//! it stamps itself, and `Z` for UTC when normalising imported timestamps.
//!
//! The local UTC offset comes from `localtime_r`, which is thread-safe, so this works
//! while the file watcher thread is running.

use std::time::SystemTime;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description as fd;
use time::{Date, OffsetDateTime, PrimitiveDateTime, UtcOffset};

/// The local UTC offset in effect at `unix` seconds, or UTC if it cannot be determined.
fn local_offset_at(unix: i64) -> UtcOffset {
    #[cfg(unix)]
    {
        let t = unix as libc::time_t;
        // SAFETY: `tm` is plain data, and localtime_r writes only into the struct we pass.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
        if ok {
            if let Ok(o) = UtcOffset::from_whole_seconds(tm.tm_gmtoff as i32) {
                return o;
            }
        }
    }
    #[cfg(not(unix))]
    let _ = unix;
    UtcOffset::UTC
}

fn local(t: SystemTime) -> OffsetDateTime {
    let utc = OffsetDateTime::from(t);
    utc.to_offset(local_offset_at(utc.unix_timestamp()))
}

/// `YYYY-MM-DDTHH:MM:SS±HH:MM`: the wall-clock time in `dt`'s own offset.
pub fn format_local(dt: OffsetDateTime) -> String {
    let off = dt.offset().whole_seconds();
    let sign = if off < 0 { '-' } else { '+' };
    let abs = off.unsigned_abs();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
        dt.year(),
        u8::from(dt.month()),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
        sign,
        abs / 3600,
        (abs % 3600) / 60
    )
}

/// RFC 3339 with whole seconds, keeping `dt`'s offset, written as `Z` when it is UTC.
pub fn format_rfc3339_z(dt: OffsetDateTime) -> String {
    if dt.offset() == UtcOffset::UTC {
        let u = dt.to_offset(UtcOffset::UTC);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            u.year(),
            u8::from(u.month()),
            u.day(),
            u.hour(),
            u.minute(),
            u.second()
        )
    } else {
        format_local(dt)
    }
}

/// Now, in local time: `YYYY-MM-DDTHH:MM:SS±HH:MM`.
pub fn now_local_string() -> String {
    format_local(local(SystemTime::now()))
}

/// A file modification time, in local time: `YYYY-MM-DDTHH:MM:SS±HH:MM`.
pub fn local_string(t: SystemTime) -> String {
    format_local(local(t))
}

/// A file modification time as RFC 3339 in local time, with `Z` if the local offset is UTC.
pub fn local_rfc3339_z(t: SystemTime) -> String {
    format_rfc3339_z(local(t))
}

/// Parse RFC 3339 (offset required). Fractional seconds are accepted and ignored on output.
pub fn parse_rfc3339(s: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(s, &Rfc3339).ok()
}

pub fn is_past(dt: OffsetDateTime) -> bool {
    dt < OffsetDateTime::now_utc()
}

fn naive(s: &str) -> Option<PrimitiveDateTime> {
    let fmts = [
        fd!("[year]-[month]-[day]T[hour]:[minute]:[second][optional [.[subsecond]]]"),
        fd!("[year]-[month]-[day] [hour]:[minute]:[second][optional [.[subsecond]]]"),
        fd!("[year]-[month]-[day]T[hour]:[minute]"),
        fd!("[year]-[month]-[day] [hour]:[minute]"),
    ];
    fmts.iter()
        .find_map(|f| PrimitiveDateTime::parse(s, f).ok())
}

/// Parse a timestamp in the formats real exports use and render RFC 3339 with an offset.
/// Naive times and bare dates are taken as UTC.
pub fn norm_ts(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(d) = parse_rfc3339(s) {
        return Some(format_rfc3339_z(d));
    }
    if let Some(n) = naive(s) {
        return Some(format_rfc3339_z(n.assume_utc()));
    }
    if let Ok(d) = Date::parse(s, fd!("[year]-[month]-[day]")) {
        return Some(format_rfc3339_z(d.midnight().assume_utc()));
    }
    // `2026-01-15T10:30:00+0000` style offsets
    // A space before a colon offset (2026-01-15T10:30:00 -08:00) is parsed as RFC 3339
    // after dropping the space.
    if s.contains('T') {
        if let Some(j) = s.rfind(['+', '-']) {
            if j > 10 && s.as_bytes()[j - 1] == b' ' {
                let joined = format!("{}{}", &s[..j - 1], &s[j..]);
                if let Some(d) = parse_rfc3339(&joined) {
                    return Some(format_rfc3339_z(d));
                }
            }
        }
    }
    let with_offset = [
        fd!("[year]-[month]-[day]T[hour]:[minute]:[second][optional [.[subsecond]]][offset_hour sign:mandatory][offset_minute]"),
        fd!("[year]-[month]-[day]T[hour]:[minute]:[second][optional [.[subsecond]]] [offset_hour sign:mandatory][offset_minute]"),
    ];
    // The offset must carry minutes (+0800 or +08:00). Like chrono, reject +08 and a bare
    // trailing '-'.
    if offset_has_minutes(s) {
        for f in with_offset {
            if let Ok(d) = OffsetDateTime::parse(s, f) {
                return Some(format_rfc3339_z(d));
            }
        }
    }
    if let Ok(n) = s.parse::<f64>() {
        return epoch_ts(n);
    }
    None
}

/// True when `s` ends in an offset with minutes: a sign, two hour digits, and either two
/// minute digits or ':' and two minute digits.
fn offset_has_minutes(s: &str) -> bool {
    let b = s.as_bytes();
    let Some(i) = s.rfind(['+', '-']) else {
        return false;
    };
    if i < 10 {
        return false;
    }
    let tail = &b[i + 1..];
    let digits = |x: &[u8]| x.iter().all(u8::is_ascii_digit);
    match tail.len() {
        4 => digits(tail),
        5 => tail[2] == b':' && digits(&tail[..2]) && digits(&tail[3..]),
        _ => false,
    }
}

pub fn epoch_ts(n: f64) -> Option<String> {
    let secs = if n > 1e11 { n / 1000.0 } else { n };
    if !(1e8..4e9).contains(&secs) {
        return None;
    }
    OffsetDateTime::from_unix_timestamp(secs as i64)
        .ok()
        .map(format_rfc3339_z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    /// Inputs paired with what chrono 0.4.46 produced for them before the switch to `time`,
    /// so imported timestamps keep rendering exactly as before.
    const NORM: &[(&str, Option<&str>)] = &[
        (
            "2026-12-11T10:02:00-08:00",
            Some("2026-12-11T10:02:00-08:00"),
        ),
        ("2026-08-01T14:30:00Z", Some("2026-08-01T14:30:00Z")),
        ("2026-08-01T14:30:00z", Some("2026-08-01T14:30:00Z")),
        ("2026-08-01t14:30:00Z", Some("2026-08-01T14:30:00Z")),
        ("2026-08-01T14:30:00+00:00", Some("2026-08-01T14:30:00Z")),
        ("2026-08-01T14:30:00-00:00", Some("2026-08-01T14:30:00Z")),
        ("2026-08-01T14:30:00.123Z", Some("2026-08-01T14:30:00Z")),
        (
            "2026-08-01T14:30:00.123456789-07:00",
            Some("2026-08-01T14:30:00-07:00"),
        ),
        (
            "2026-08-01T14:30:00-0800",
            Some("2026-08-01T14:30:00-08:00"),
        ),
        (
            "2026-08-01T14:30:00.5-0800",
            Some("2026-08-01T14:30:00-08:00"),
        ),
        (
            "2026-08-01T14:30:00+05:30",
            Some("2026-08-01T14:30:00+05:30"),
        ),
        (
            "2026-08-01T14:30:00+08:00",
            Some("2026-08-01T14:30:00+08:00"),
        ),
        ("2026-01-15T10:30:00+0000", Some("2026-01-15T10:30:00Z")),
        ("2026-01-15T10:30:00.123+0000", Some("2026-01-15T10:30:00Z")),
        (
            "2026-01-15T10:30:00 -08:00",
            Some("2026-01-15T10:30:00-08:00"),
        ),
        ("2026-08-01 14:30:00Z", Some("2026-08-01T14:30:00Z")),
        ("2026-01-15T10:30:00", Some("2026-01-15T10:30:00Z")),
        ("2026-01-15 10:30:00", Some("2026-01-15T10:30:00Z")),
        ("2026-01-15T10:30:00.25", Some("2026-01-15T10:30:00Z")),
        ("2026-01-15T10:30", Some("2026-01-15T10:30:00Z")),
        ("2026-01-15 10:30", Some("2026-01-15T10:30:00Z")),
        ("2026-12-01", Some("2026-12-01T00:00:00Z")),
        (" 2026-12-01", Some("2026-12-01T00:00:00Z")),
        (
            "2026-01-15T10:30:00-08:00 ",
            Some("2026-01-15T10:30:00-08:00"),
        ),
        ("0000-01-01T00:00:00Z", Some("0000-01-01T00:00:00Z")),
        ("1768478400", Some("2026-01-15T12:00:00Z")),
        ("1768478400123", Some("2026-01-15T12:00:00Z")),
        ("1768478400.7", Some("2026-01-15T12:00:00Z")),
        ("2026-02-30", None),
        ("2026-13-01", None),
        ("2026-01-15T24:00:00Z", None),
        ("99", None),
        ("5e9", None),
        ("2026-08-01T14:30:00.Z", None),
        ("2026-08-01T14:30:00PST", None),
        ("2026-08-01T14:30:00+8:00", None),
        ("2026-08-01T14:30:00+08", None),
        ("2026-08-01T14:30:00-", None),
        ("2026-08-01T14:30:00 +08", None),
        ("last tuesday", None),
        ("", None),
    ];

    #[test]
    fn norm_ts_matches_previous_output() {
        for (input, want) in NORM {
            assert_eq!(norm_ts(input).as_deref(), *want, "input {input:?}");
        }
    }

    #[test]
    fn on_disk_timestamps_round_trip_byte_for_byte() {
        // Every created/updated value in the fixtures must parse and format back unchanged.
        // A value that does not parse is a failure, not a skip.
        let mut seen = 0;
        for dir in ["fixtures/valid", "fixtures/extra-roots"] {
            for e in walk_md(std::path::Path::new(dir)) {
                let text = std::fs::read_to_string(&e).unwrap();
                for (n, line) in text.lines().enumerate() {
                    for key in ["created:", "updated:"] {
                        let Some(rest) = line.strip_prefix(key) else {
                            continue;
                        };
                        // Only "key: value" lines; the key inside prose is not a field.
                        if !rest.starts_with(' ') {
                            continue;
                        }
                        let v = rest.trim().trim_matches('"');
                        let d = parse_rfc3339(v).unwrap_or_else(|| {
                            panic!("{}:{}: {key} {v:?} is not RFC 3339", e.display(), n + 1)
                        });
                        let out = if v.ends_with('Z') {
                            format_rfc3339_z(d)
                        } else {
                            format_local(d)
                        };
                        assert_eq!(out, v, "{} in {}", v, e.display());
                        seen += 1;
                    }
                }
            }
        }
        assert!(seen > 10, "expected fixture timestamps, saw {seen}");
    }

    fn walk_md(p: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                let path = e.path();
                if path.is_dir() {
                    out.extend(walk_md(&path));
                } else if path.extension().is_some_and(|x| x == "md") {
                    out.push(path);
                }
            }
        }
        out
    }

    #[test]
    fn local_format_uses_numeric_offset_with_colon() {
        let d = datetime!(2026-12-11 19:47:54 -08:00);
        assert_eq!(format_local(d), "2026-12-11T19:47:54-08:00");
        assert_eq!(
            format_local(datetime!(2026-07-01 00:00:00 +05:30)),
            "2026-07-01T00:00:00+05:30"
        );
        // Local stamps never use Z, even at UTC, as chrono's %:z did not.
        assert_eq!(
            format_local(datetime!(2026-07-01 00:00:00 UTC)),
            "2026-07-01T00:00:00+00:00"
        );
        assert_eq!(
            format_rfc3339_z(datetime!(2026-07-01 00:00:00 UTC)),
            "2026-07-01T00:00:00Z"
        );
        // Fractional seconds are dropped, not rounded.
        assert_eq!(
            format_local(datetime!(2026-12-11 19:47:54.987 -08:00)),
            "2026-12-11T19:47:54-08:00"
        );
    }

    #[test]
    fn now_is_local_rfc3339_with_offset() {
        let s = now_local_string();
        assert_eq!(s.len(), 25, "{s}");
        let d = parse_rfc3339(&s).expect("parses as RFC 3339");
        assert_eq!(format_local(d), s);
        let utc = OffsetDateTime::now_utc();
        assert!((d - utc).whole_seconds().abs() < 5);
        // Same instant rendered by the OS local offset.
        let again = local_string(SystemTime::now());
        assert_eq!(&again[19..], &s[19..], "offset suffix");
    }
}
