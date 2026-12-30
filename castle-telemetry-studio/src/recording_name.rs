//! UTC names written by the recorder. Session metadata remains authoritative.

/// Split HH-MM-SS_DD-MM-YYYY from an optional collision or export suffix.
pub fn split_timestamp(name: &str) -> Option<(&str, &str)> {
    let (stamp, rest) = name.split_at_checked(19)?;
    if !rest.is_empty() && !rest.starts_with(['-', '.']) { return None; }
    if !stamp.bytes().enumerate().all(|(i, b)| match i {
        2 | 5 | 11 | 14 => b == b'-',
        8 => b == b'_',
        _ => b.is_ascii_digit(),
    }) { return None; }
    let year = stamp[15..].parse::<u16>().ok()?;
    let month = stamp[12..14].parse::<u8>().ok()?;
    let day = stamp[9..11].parse::<u8>().ok()?;
    let days = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (year >= 1601 && (1..=days).contains(&day)
        && &stamp[..2] < "24" && &stamp[3..5] < "60" && &stamp[6..8] < "60")
        .then_some((stamp, rest))
}

/// Automatic artwork processing accepts only the recorder's own collision suffixes.
pub fn is_capture_stem(stem: &str) -> bool {
    let Some((_, suffix)) = split_timestamp(stem) else { return false };
    suffix.is_empty() || suffix.strip_prefix('-').is_some_and(|s| {
        !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
            && s.parse::<u16>().is_ok_and(|n| (2..=999).contains(&n))
    })
}
