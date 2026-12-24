//! Human-readable numbers. Sizes use 1024-based units, like Explorer.

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1023.5 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if v < 9.995 {
        format!("{v:.2} {}", UNITS[u])
    } else if v < 99.95 {
        format!("{v:.1} {}", UNITS[u])
    } else {
        format!("{v:.0} {}", UNITS[u])
    }
}

pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", count(n), if n == 1 { one } else { many })
}

pub fn percent(part: u64, whole: u64) -> String {
    if whole == 0 || part == 0 {
        return "0%".into();
    }
    let p = part as f64 / whole as f64 * 100.0;
    if p < 0.1 {
        "<0.1%".into()
    } else if p < 9.95 {
        format!("{p:.1}%")
    } else {
        format!("{p:.0}%")
    }
}

pub fn age(mtime: u32, now: u32) -> String {
    if mtime == 0 {
        return "unknown".into();
    }
    let d = now.saturating_sub(mtime) as u64;
    match d {
        0..=59 => "just now".into(),
        60..=3599 => plural(d / 60, "minute ago", "minutes ago"),
        3600..=86_399 => plural(d / 3600, "hour ago", "hours ago"),
        86_400..=2_591_999 => plural(d / 86_400, "day ago", "days ago"),
        2_592_000..=31_535_999 => plural(d / 2_592_000, "month ago", "months ago"),
        _ => plural(d / 31_536_000, "year ago", "years ago"),
    }
}

pub fn duration(d: std::time::Duration) -> String {
    let s = d.as_secs_f32();
    if s < 10.0 {
        format!("{s:.1} s")
    } else if s < 60.0 {
        format!("{s:.0} s")
    } else {
        format!("{} min {} s", s as u32 / 60, s as u32 % 60)
    }
}

pub fn now() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1024), "1.00 KB");
        assert_eq!(bytes(1024 * 1024 - 1), "1.00 MB");
        assert_eq!(bytes(1536 * 1024 * 1024), "1.50 GB");
        assert_eq!(bytes(300 << 30), "300 GB");
    }

    #[test]
    fn counts_and_percent() {
        assert_eq!(count(999), "999");
        assert_eq!(count(1_234_567), "1,234,567");
        assert_eq!(percent(1, 100_000), "<0.1%");
        assert_eq!(percent(1, 2), "50%");
    }
}
