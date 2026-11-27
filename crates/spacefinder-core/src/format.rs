use std::time::{SystemTime, UNIX_EPOCH};

/// Format a byte count into a compact human-readable string (e.g., "1.42 GB").
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut unit_idx = 0;
    while val >= 1024.0 && unit_idx < UNITS.len() - 1 {
        val /= 1024.0;
        unit_idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", UNITS[unit_idx])
    } else if val >= 10.0 {
        format!("{val:.1} {}", UNITS[unit_idx])
    } else {
        format!("{val:.2} {}", UNITS[unit_idx])
    }
}

/// Format an integer count with thin-space thousands separators.
pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// Format a UNIX timestamp (seconds) as a human-readable relative age.
pub fn format_age(mtime_secs: i64) -> String {
    if mtime_secs <= 0 {
        return "Inconnu".to_string();
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let diff = (now - mtime_secs).max(0);
    if diff < 60 {
        "À l'instant".to_string()
    } else if diff < 3600 {
        format!("Il y a {} min", diff / 60)
    } else if diff < 86_400 {
        format!("Il y a {} h", diff / 3600)
    } else if diff < 86_400 * 30 {
        format!("Il y a {} j", diff / 86_400)
    } else if diff < 86_400 * 365 {
        format!("Il y a {} mois", diff / (86_400 * 30))
    } else {
        format!("Il y a {:.1} ans", diff as f64 / (86_400.0 * 365.25))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(1024 * 1024 * 12), "12.0 MB");
        assert_eq!(format_bytes(1024 * 1024 * 512), "512 MB");
    }

    #[test]
    fn test_format_count() {
        assert_eq!(format_count(42), "42");
        assert_eq!(format_count(1234567), "1 234 567");
    }
}
