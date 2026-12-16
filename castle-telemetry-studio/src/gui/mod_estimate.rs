//! Fast, provisional mod labels. Never use these to choose artwork or rules.
use castle_telemetry_studio::{
    container::{Container, MAX_FRAME, u32le, u64le},
    reference::SourceIndex,
};
use serde_json::Value;
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
};

thread_local! {
    // A folder scan runs on a dedicated worker. Share only pack profiles,
    // never evidence or a previous guess, between recordings on the worker.
    static INDEX: SourceIndex = SourceIndex::installed();
}

pub(super) fn estimate(path: &Path) -> Option<String> {
    let rows = sample(File::open(path).ok()?)?;
    INDEX.with(|idx| idx.estimate(&rows))
}

// The sampling budget is independent of recording length. Normal playback
// always checks the entire recording, including any later contradictory hashes.
fn sample(mut input: impl Read) -> Option<Vec<Value>> {
    let mut head = [0; 16];
    input.read_exact(&mut head).ok()?;
    let mut bytes = Vec::new();
    if &head[..8] == b"CCTPART1" {
        let mut rest = [0; 112];
        input.read_exact(&mut rest).ok()?;
        if u32le(&head, 8) != 1
            || u32le(&head, 12) != 128
            || u32le(&rest, 40) != 0
            || u64le(&rest, 48) != 0
        {
            return None;
        }
    } else {
        bytes.extend(head);
    }
    input.take(1536 * 1024).read_to_end(&mut bytes).ok()?;
    let mut log = Container::from_source(Box::new(Cursor::new(bytes))).ok()?;
    let mut left = log.lengths[0].min(48 * 1024 * 1024);
    let mut offset = 0;
    let mut pending = vec![];
    let mut rows = vec![];
    while left > 0 {
        let n = left.min(MAX_FRAME as u64);
        let chunk = log.read_stream(0, offset, n as usize).ok()?;
        pending.extend_from_slice(&chunk);
        let Some(end) = memchr::memrchr(b'\n', &pending) else {
            if pending.len() > MAX_FRAME {
                return None;
            }
            offset += n;
            left -= n;
            continue;
        };
        let mut lines = &pending[..=end];
        while let Some(hit) = memchr::memmem::find(lines, b"\"sha256\"") {
            let from = memchr::memrchr(b'\n', &lines[..hit]).map_or(0, |i| i + 1);
            let to = hit + memchr::memchr(b'\n', &lines[hit..])?;
            let line = &lines[from..to];
            if line.len() <= 4096
                && let Ok(row) = serde_json::from_slice::<Value>(line)
                && (row["event"] == "actor_source" || row["event"] == "art_source")
            {
                rows.push(row);
                if rows.len() >= 128 {
                    return None;
                }
            }
            lines = &lines[to + 1..];
        }
        pending.drain(..=end);
        offset += n;
        left -= n;
    }
    (!rows.is_empty()).then_some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::container::Writer;
    use serde_json::json;

    #[test]
    fn sample_uses_verified_source_rows_across_chunk_boundaries() {
        let value = json!({"event":"art_source","scene":"level14","sha256":"b".repeat(64)});
        let mut w = Writer::with_assets(Vec::new()).unwrap();
        let mut buf = vec![b' '; MAX_FRAME - 9];
        buf.push(b'\n');
        buf.extend(format!("{value}\n").bytes());
        w.frame(1, &buf[..MAX_FRAME]).unwrap();
        w.frame(1, &buf[MAX_FRAME..]).unwrap();
        w.frame(3, format!("{value}\n").as_bytes()).unwrap();
        let mut data = w.finish().unwrap();
        assert_eq!(sample(data.as_slice()), Some(vec![value]));
        data[40] ^= 1;
        assert!(sample(data.as_slice()).is_none());
    }

    #[test]
    fn no_guess_from_a_level_name_or_an_unrelated_digest() {
        let mut w = Writer::new(Vec::new()).unwrap();
        w.frame(
            1,
            b"{\"event\":\"session\",\"scene\":\"Refracted\",\"sha256\":\"abc\"}\n",
        )
        .unwrap();
        assert!(sample(w.finish().unwrap().as_slice()).is_none());
        assert!(sample(&b"CCTLOG01"[..]).is_none());
    }

    #[test]
    #[ignore = "Requires a local recording with source hashes in the opening ticks"]
    fn sample_real_recording() {
        let file = std::env::var_os("CT_REFRACTED_SESSION").unwrap();
        let rows = sample(File::open(&file).unwrap()).unwrap();
        assert!(rows.iter().any(|v| v["scene"] == "level14"));
        assert!(rows.iter().any(|v| v["pak"] == "player"));
    }
}
