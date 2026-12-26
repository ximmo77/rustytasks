//! Figures as Windows' Task Manager writes them.

use crate::prefs::german;

/// One digit after the point, with the marks of the language: 1,234.5 or 1.234,5.
pub fn number(v: f64, digits: usize) -> String {
    mark(&format!("{v:.digits$}"), german())
}

fn mark(s: &str, german: bool) -> String {
    let (whole, rest) = s.split_once('.').unwrap_or((s, ""));
    let (sign, whole) = whole.strip_prefix('-').map_or(("", whole), |w| ("-", w));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(if german { '.' } else { ',' });
        }
        out.push(c);
    }
    if rest.is_empty() { format!("{sign}{out}") } else { format!("{sign}{out}{}{rest}", if german { ',' } else { '.' }) }
}

/// 0% for nothing, else one digit after the point.
pub fn percent(v: f32) -> String {
    if v < 0.05 { "0%".into() } else { format!("{}%", number(v as f64, 1)) }
}

pub fn megabytes(b: u64) -> String {
    format!("{} MB", number(b as f64 / 1_048_576., 1))
}

pub fn kilobytes(b: u64) -> String {
    format!("{} K", number(b as f64 / 1024., 0))
}

/// The largest unit that fits.
pub fn size(b: u64) -> String {
    let b = b as f64;
    match b {
        _ if b >= 1e3 * 1_073_741_824. => format!("{} TB", number(b / 1_099_511_627_776., 1)),
        _ if b >= 1_073_741_824. => format!("{} GB", number(b / 1_073_741_824., 1)),
        _ if b >= 1_048_576. => format!("{} MB", number(b / 1_048_576., 1)),
        _ => format!("{} KB", number(b / 1024., 1)),
    }
}

pub fn disk_rate(b: f64) -> String {
    let mb = b / 1_048_576.;
    if mb < 0.05 { "0 MB/s".into() } else { format!("{} MB/s", number(mb, 1)) }
}

pub fn rate(b: f64) -> String {
    format!("{}/s", size(b as u64))
}

/// Bytes a second as bits a second.
pub fn bits(b: f64) -> String {
    let b = b * 8.;
    match b {
        _ if b >= 1e9 => format!("{} Gbps", number(b / 1e9, 1)),
        _ if b >= 1e6 => format!("{} Mbps", number(b / 1e6, 1)),
        _ => format!("{} Kbps", number(b / 1e3, if b >= 1e5 { 0 } else { 1 })),
    }
}

pub fn net_rate(b: f64) -> String {
    let mb = b * 8. / 1e6;
    if mb < 0.05 { "0 Mbps".into() } else { format!("{} Mbps", number(mb, 1)) }
}

/// Days:hours:minutes:seconds.
pub fn uptime(s: u64) -> String {
    format!("{}:{:02}:{:02}:{:02}", s / 86_400, s / 3600 % 24, s / 60 % 60, s % 60)
}

pub fn cpu_time(hundred_ns: u64) -> String {
    let s = hundred_ns / 10_000_000;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_of_the_language() {
        assert_eq!(mark("1234567.8", false), "1,234,567.8");
        assert_eq!(mark("-1234.5", true), "-1.234,5");
        assert_eq!(mark("999", true), "999");
    }

    #[test]
    fn times() {
        assert_eq!(uptime(90_061), "1:01:01:01");
        assert_eq!(cpu_time(36_610_000_000), "1:01:01");
    }

    #[test]
    fn nothing_is_plain() {
        assert_eq!((percent(0.01), disk_rate(10.), net_rate(10.)), ("0%".into(), "0 MB/s".into(), "0 Mbps".into()));
    }
}
