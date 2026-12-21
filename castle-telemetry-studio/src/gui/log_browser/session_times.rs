//! Issue 005. Read only the session header and terminal event, on the
//! recording-list worker. Do not use file timestamps as capture timestamps.
use super::{Kind, date};
use castle_telemetry_studio::container::{Container, LoadControl};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

#[derive(Clone, Default, Debug)]
pub(super) struct Times {
    pub start: String,
    pub end: String,
    pub approximate: bool,
}

#[derive(Default)]
pub(super) struct Scan {
    // Container::open validates all split payloads. Do so once per set in
    // this directory listing, not once for every part of the same recording.
    parts: HashMap<(PathBuf, [u8; 32]), Times>,
}

impl Scan {
    pub(super) fn read(&mut self, path: &Path, kind: Kind, load: &LoadControl) -> Times {
        if load.cancelled() { return Times::default(); }
        if kind == Kind::Part {
            let mut head = [0u8; 48];
            if File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_err()
                || &head[..8] != b"CCTPART1"
            {
                return Times::default();
            }
            let hash: [u8; 32] = head[16..].try_into().unwrap();
            // Copies in separate directories need their own complete set.
            let key = (path.parent().unwrap_or(Path::new("")).to_owned(), hash);
            return self.parts.entry(key).or_insert_with(|| {
                read(path, false, load).unwrap_or_default()
            }).clone();
        }
        if kind == Kind::Original && let Some(t) = super::compatibility::edge_times(path) {
            return t;
        }
        read(path, kind == Kind::Legacy, load).unwrap_or_default()
    }
}

// The recorder always terminates the session header with a newline. For
// JSONL also accept a final, complete stop object with no trailing newline.
fn read(path: &Path, json: bool, load: &LoadControl) -> Option<Times> {
    const EDGE: u64 = 65536;
    let (first, last) = if json {
        let mut file = File::open(path).ok()?;
        let size = file.metadata().ok()?.len();
        let mut first = vec![0; size.min(EDGE) as usize];
        file.read_exact(&mut first).ok()?;
        let mut last = vec![0; first.len()];
        file.seek(SeekFrom::Start(size.saturating_sub(EDGE))).ok()?;
        file.read_exact(&mut last).ok()?;
        (first, last)
    } else {
        let mut log = Container::open_with_load(path, load).ok()?;
        let size = log.lengths[0];
        let n = size.min(EDGE) as usize;
        let first = log.read_stream(0, 0, n).ok()?;
        let last = if log.clean {
            log.read_stream(0, size - n as u64, n).unwrap_or_default()
        } else {
            Vec::new()
        };
        (first, last)
    };
    let header: Value = serde_json::from_slice(first.split(|&b| b == b'\n').next()?).ok()?;
    if header["event"] != "session" || header["schema"] != 1 {
        return None;
    }
    let stop = last.rsplit(|&b| b == b'\n')
        .find(|line| !line.iter().all(u8::is_ascii_whitespace))
        .and_then(|line| serde_json::from_slice::<Value>(line).ok())
        .filter(|v| matches!(v["event"].as_str(), Some("stopped" | "stopped_callbacks_pending")));
    times(path.file_stem()?.to_str().unwrap_or_default(), &header, stop.as_ref())
}

// Before 0.9.1 the recorder paired GetSystemTime and the counter only in
// telemetry-YYYYMMDDTHHMMSS-PID-QPC. Cross-check the PID with the session.
// Validate the civil date before converting so 31 February never rolls over.
fn legacy(stem: &str, header: &Value) -> Option<(u64, u64)> {
    let mut parts = stem.strip_prefix("telemetry-")?.split('-');
    let stamp = parts.next()?;
    let pid = u64::from(parts.next()?.parse::<u32>().ok()?);
    if stamp.len() != 15 || !stamp.bytes().enumerate().all(|(i, b)| {
        if i == 8 { b == b'T' } else { b.is_ascii_digit() }
    }) || pid != header["pid"].as_u64()? {
        return None;
    }
    let counter = parts.next()?.parse::<u64>().ok()?;
    let year = stamp[..4].parse::<u64>().ok()?;
    let month = stamp[4..6].parse::<usize>().ok()?;
    let day = stamp[6..8].parse::<u64>().ok()?;
    let hour = stamp[9..11].parse::<u64>().ok()?;
    let minute = stamp[11..13].parse::<u64>().ok()?;
    let second = stamp[13..].parse::<u64>().ok()?;
    if year < 1970 || !(1..=12).contains(&month) || hour >= 24 || minute >= 60 || second >= 60 {
        return None;
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let spans = [31, 28 + u64::from(leap), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if day == 0 || day > spans[month - 1] {
        return None;
    }
    let leaps = |n: u64| n / 4 - n / 100 + n / 400;
    let days = (year - 1970) * 365 + leaps(year - 1) - leaps(1969)
        + spans[..month - 1].iter().sum::<u64>() + day - 1;
    Some(((days * 86400 + hour * 3600 + minute * 60 + second) * 1000, counter))
}

pub(super) fn times(stem: &str, header: &Value, stop: Option<&Value>) -> Option<Times> {
    let approximate = header.get("start_utc_ms").is_none();
    let (ms, origin) = if approximate {
        legacy(stem, header)?
    } else {
        (header["start_utc_ms"].as_u64()?, header["start_qpc"].as_u64()?)
    };
    let timestamp = |counter: Option<u64>| -> Option<String> {
        let delta = counter?.checked_sub(origin)?;
        let elapsed = if delta == 0 {
            0
        } else {
            let frequency = header["qpc_frequency"].as_u64()?;
            u64::try_from((u128::from(delta) * 1000).checked_div(u128::from(frequency))?).ok()?
        };
        let time = UNIX_EPOCH.checked_add(Duration::from_millis(ms.checked_add(elapsed)?))?;
        Some(date("", Some(time)))
    };
    let (start, end) = if let Some(range) = header.get("selection") {
        // Older cuts retained the parent header without an interval anchor.
        // Never label the cut with the parent recording's start or stop.
        let first = range["first_qpc"].as_u64()?;
        let last = range["last_qpc"].as_u64().filter(|q| *q >= first && stop.is_some());
        (first, last)
    } else {
        (origin, stop.and_then(|s| s["qpc"].as_u64()))
    };
    Some(Times {
        start: timestamp(Some(start))?,
        end: timestamp(end).unwrap_or_default(),
        approximate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::{container::Writer, parts};
    use serde_json::json;

    #[test]
    fn issue_005_clock_anchor_and_unanchored_legacy_recordings() {
        let stem = "telemetry-20240309T100705-6088-100000000000";
        let h = json!({"pid":6088, "qpc_frequency":10000000});
        let stop = json!({"qpc":106220000000u64});
        let t = times(stem, &h, Some(&stop)).unwrap();
        assert!(t.approximate);
        assert_eq!(t.start, "2024-03-09  10:07:05");
        assert_eq!(t.end, "2024-03-09  10:17:27");
        assert!(times("renamed", &h, Some(&stop)).is_none());
        assert!(times("telemetry-20260229T140000-6088-1", &h, None).is_none());
        assert!(times("telemetry-20240309T100705-6089-1", &h, None).is_none());
        assert!(times(stem, &h, None).unwrap().end.is_empty());
    }

    #[test]
    fn issue_005_renamed_demo_leap_midnight_split_and_incomplete_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = json!({"event":"session", "schema":1, "demo":true,
            "start_utc_ms":951782399850u64,"start_qpc":100,"qpc_frequency":1000});
        let stop = json!({"event":"stopped","qpc":350});
        let demo = dir.path().join("renamed.cctdemo");
        let mut writer = Writer::new(Vec::new()).unwrap();
        writer.demo_frame(format!("{h}\n").as_bytes()).unwrap();
        writer.demo_frame(format!("{stop}\n").as_bytes()).unwrap();
        std::fs::write(&demo, writer.finish().unwrap()).unwrap();
        let parts = parts::split(&demo, &dir.path().join("parts"), 196).unwrap();
        let copy = parts[0].with_file_name("first (1).cctpart");
        std::fs::copy(&parts[0], &copy).unwrap();
        let mut scan = Scan::default();
        let load = LoadControl::default();
        let check = |t: Times| {
            assert!(!t.approximate);
            assert_eq!(t.start, "2000-02-28  23:59:59");
            assert_eq!(t.end, "2000-02-29  00:00:00");
        };
        check(scan.read(&demo, Kind::Original, &load));
        check(scan.read(&copy, Kind::Part, &load));
        for p in parts {
            check(scan.read(&p, Kind::Part, &load));
        }
        let legacy = dir.path().join("renamed.jsonl");
        std::fs::write(&legacy, format!("{h}\n{stop}")).unwrap();
        check(scan.read(&legacy, Kind::Legacy, &load));
        std::fs::write(&legacy, format!("{h}\n{{\"event\":\"stats\",\"qpc\":350}}\n")).unwrap();
        assert!(scan.read(&legacy, Kind::Legacy, &load).end.is_empty());
        assert!(times("", &h, Some(&json!({"qpc":99}))).unwrap().end.is_empty());
        h["qpc_frequency"] = 0.into();
        assert!(times("", &h, Some(&stop)).unwrap().end.is_empty());
    }

    #[test]
    fn issue_005_cut_uses_its_own_interval_and_handles_year_change() {
        let h = json!({"start_utc_ms":1609459197000u64, "start_qpc":10, "qpc_frequency":10,
            "selection":{"first_qpc":30, "last_qpc":50}});
        let t = times("cut", &h, Some(&json!({"event":"stopped"}))).unwrap();
        assert_eq!(t.start, "2020-12-31  23:59:59");
        assert_eq!(t.end, "2021-01-01  00:00:01");
    }
}
