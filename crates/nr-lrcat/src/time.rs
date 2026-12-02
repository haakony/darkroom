//! Lightroom's capture times (`2019-08-13T19:47:33.022+02:00`) as our camera-local
//! seconds, which keep the wall-clock time and drop the offset.

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn num(s: &str, from: usize, len: usize) -> Option<i64> {
    let part = s.get(from..from + len)?;
    part.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| part.parse().ok())?
}

/// Start of the day named by a `YYYY-MM-DD` prefix.
pub fn day(s: &str) -> Option<i64> {
    let s = s.trim();
    let (y, m, d) = (num(s, 0, 4)?, num(s, 5, 2)?, num(s, 8, 2)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m as u32, d as u32) * 86_400)
}

/// A capture time to the second; the time of day is optional.
pub fn capture(s: &str) -> Option<i64> {
    let s = s.trim();
    let base = day(s)?;
    let h = num(s, 11, 2).unwrap_or(0);
    let min = num(s, 14, 2).unwrap_or(0);
    let sec = num(s, 17, 2).unwrap_or(0);
    Some(base + h * 3600 + min * 60 + sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_times() {
        assert_eq!(day("1970-01-02"), Some(86_400));
        assert_eq!(capture("2001-01-01T00:00:00"), Some(978_307_200));
        assert_eq!(
            capture("2019-08-13T19:47:33.022+02:00"),
            Some(1_565_725_653)
        );
        assert_eq!(capture("2019-08-13"), day("2019-08-13"));
        assert_eq!(capture("13/08/2019"), None);
    }
}
