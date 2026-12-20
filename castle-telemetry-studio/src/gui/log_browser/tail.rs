//! Issue 005. Fast preview of ordinary recording end times only. There are no
//! back pointers, so require a unique predecessor at every step and decline
//! uncertain cases. Opening a recording always runs the normal forward scan.
use castle_telemetry_studio::container::{Container, MAX_FRAME, u32le, u64le};
use serde_json::Value;
use std::io::{Cursor, Read, Seek, SeekFrom};

// Call only on the handle whose file and session header were just checked.
// A miss (including artwork, larger tails or interrupted files) falls back to
// the ordinary, cancellable scan. Never attach this result to a split file.
pub(super) fn stop(f: &mut (impl Read + Seek)) -> Option<Value> {
    const WINDOW: usize = 65536;
    let start = f.seek(SeekFrom::End(-(WINDOW as i64))).ok()?;
    let mut tail = vec![0; WINDOW];
    f.read_exact(&mut tail).ok()?;
    let mut end = WINDOW - 32;
    let marker = &tail[end..];
    if marker[..16] != [0; 16] || marker[24..] != [0; 8] {
        return None;
    }
    let mut seq = u64le(marker, 16);
    let mut last = Vec::new();
    // Two gameplay packets may each be followed by an RNG flush.
    for _ in 0..4 {
        seq = seq.checked_sub(1).filter(|&n| n > 0)?;
        let want = seq.to_le_bytes();
        let mut hits = memchr::memmem::find_iter(&tail[..end], &want)
            .filter_map(|i| i.checked_sub(16))
            .filter(|&p| p + 32 < end && u32le(&tail, p + 12) as usize == end - p - 32);
        let p = hits.next()?;
        let prior = (start + p as u64).checked_sub(16)?;
        let largest = (MAX_FRAME + 65536 + 32) as u64;
        if hits.next().is_some() || !(prior.div_ceil(largest)..=prior / 33).contains(&(seq - 1)) {
            return None;
        }
        let stream = u32le(&tail, p);
        if !matches!(stream, 1 | 2) { return None; }
        // The wire sequence was checked above. Rebase only this in-memory
        // packet so the regular decoder checks all sizes, codecs and CRCs.
        let mut data = b"CCTLOG01\x01\0\0\0\x10\0\0\0".to_vec();
        data.extend_from_slice(&tail[p..end]);
        data[32..40].copy_from_slice(&1u64.to_le_bytes());
        let mut log = Container::from_source(Box::new(Cursor::new(data))).ok()?;
        let id = (stream - 1) as usize;
        let len = log.lengths[id];
        let n = len.min(WINDOW as u64) as usize;
        let mut bytes = log.read_stream(id, len - n as u64, n).ok()?;
        end = p;
        if stream == 2 { continue; }
        bytes.append(&mut last);
        last = bytes;
        let trimmed = last.trim_ascii_end();
        if let Some(pos) = memchr::memrchr(b'\n', trimmed) {
            if last.len() - pos > WINDOW { return None; }
            let row: Value = serde_json::from_slice(&trimmed[pos + 1..]).ok()?;
            return matches!(row["event"].as_str(), Some("stopped" | "stopped_callbacks_pending"))
                .then_some(row);
        }
        if last.len() >= WINDOW { return None; }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::container::Writer;

    fn recording(before: &[u8], after: &[u8]) -> Vec<u8> {
        let mut w = Writer::new(Vec::new()).unwrap();
        w.frame(1, b"{\"event\":\"session\",\"schema\":1}\n").unwrap();
        // A deterministic, poorly compressible packet outside the preview.
        let mut x = 42u32;
        let noise: Vec<u8> = (0..20_000).flat_map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x.to_le_bytes()
        }).collect();
        w.frame(2, &noise).unwrap();
        w.frame(1, before).unwrap();
        w.frame(2, b"flush").unwrap();
        w.demo_frame(after).unwrap();
        w.frame(2, b"tail").unwrap();
        w.finish().unwrap()
    }

    #[test]
    fn issue_005_bounded_stop_requires_a_complete_final_record_and_checked_packets() {
        let valid = recording(b"{}\n", b"{\"event\":\"stopped\",\"qpc\":42}\n");
        let check = |bytes: &[u8]| stop(&mut Cursor::new(bytes));
        assert_eq!(check(&valid).unwrap()["qpc"], 42);
        let split = recording(b"{}\n{\"event\":\"stopped_callbacks_", b"pending\",\"qpc\":21}\n");
        assert_eq!(check(&split).unwrap()["qpc"], 21);
        assert!(check(&recording(b"{}\n", b"{\"event\":\"stopped\"}\n{}\n")).is_none());
        assert!(check(&recording(b"partial", b"{\"event\":\"stopped\"}\n")).is_none());
        let n = valid.len();
        let full = Container::from_source(Box::new(Cursor::new(valid.clone()))).unwrap();
        let last = full.frames[4].offset as usize - 32;
        for position in [last + 12, last + 16, last + 24, last + 28, n - 33, n - 32, n - 16, n - 1] {
            let mut broken = valid.clone();
            broken[position] ^= 1;
            assert!(check(&broken).is_none(), "changed byte {position}");
        }
        assert!(check(&valid[..n - 32]).is_none());
        assert!(check(&valid[..42]).is_none());
    }
}
