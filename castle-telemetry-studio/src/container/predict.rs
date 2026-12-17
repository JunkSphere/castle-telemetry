//! Lossless stream 1 prediction for Studio's Demo exports. Keep in sync with
//! castle-telemetry/src/demo_codec.hpp. The decoder only depends on the span
//! commands, never on the predictor or any JSON interpretation.
use super::MAX_FRAME;

// Index the most recent matching event, actor and tree page within this frame.
// Hash collisions can only reduce compression, as matches must be byte-exact.
fn key(line: &[u8]) -> usize {
    let line = &line[..line.len().min(256)];
    let mut hash = 0u32;
    let mut i = 0;
    while i < line.len().min(40) && line[i] != b',' {
        hash = hash.wrapping_mul(31).wrapping_add(line[i] as u32);
        i += 1;
    }
    let tree = line[..i].ends_with(b"_tree\"");
    while i + 7 < line.len() {
        if line[i..].starts_with(b",\"uid\":") {
            i += 7;
            while i < line.len() && line[i].is_ascii_digit() {
                hash = hash.wrapping_mul(31).wrapping_add(line[i] as u32);
                i += 1;
            }
            if !tree {
                break;
            }
        }
        if tree && i + 9 < line.len() && line[i..].starts_with(b",\"first\":") {
            let mut first = 0u32;
            i += 9;
            while i < line.len() && line[i].is_ascii_digit() {
                first = first.wrapping_mul(10).wrapping_add((line[i] - b'0') as u32);
                i += 1;
            }
            hash ^= first.wrapping_mul(2654435761) >> 22;
            break;
        }
        i += 1;
    }
    hash as usize % 1024
}

// Commands grow from the front. Literal spans are stacked at the back of
// the same bounded buffer. None of these allocations depends on field values.
struct Spans {
    data: Vec<u8>,
    cursor: usize,
    tail: usize,
    distance: usize,
}

impl Spans {
    fn varint(&mut self, mut value: usize) {
        while value >= 128 {
            self.data[self.cursor] = value as u8 | 128;
            self.cursor += 1;
            value >>= 7;
        }
        self.data[self.cursor] = value as u8;
        self.cursor += 1;
    }

    fn literal(&mut self, bytes: &[u8]) -> Option<()> {
        if !bytes.is_empty() {
            // At most four bytes per varint at the 1 MiB frame limit.
            if self.cursor + 4 + bytes.len() > self.tail {
                return None;
            }
            self.varint(bytes.len() << 2);
            self.tail -= bytes.len();
            self.data[self.tail..self.tail + bytes.len()].copy_from_slice(bytes);
        }
        Some(())
    }

    fn reference(&mut self, distance: usize, length: usize) -> Option<()> {
        if self.cursor + 8 > self.tail {
            return None;
        }
        if distance == self.distance {
            self.varint((length << 2) | 1);
        } else {
            self.varint((length << 2) | 2);
            let change = 2 * distance.abs_diff(self.distance);
            self.varint(if distance > self.distance { change - 1 } else { change });
            self.distance = distance;
        }
        Some(())
    }
}

fn numeric(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
}

fn skip_number(bytes: &[u8], at: usize, end: usize) -> usize {
    let mut next = at;
    while next < end.min(at + 24) && numeric(bytes[next]) {
        next += 1;
    }
    next
}

/// Return None when ordinary compression is preferable or the transform
/// would exceed the original frame length. No state crosses a frame boundary.
pub(super) fn encode(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.is_empty() || raw.len() > MAX_FRAME {
        return None;
    }
    let mut data = Vec::new();
    data.try_reserve_exact(raw.len()).ok()?;
    data.resize(raw.len(), 0);
    let mut spans = Spans { data, cursor: 0, tail: raw.len(), distance: 0 };
    let mut history = [(0usize, 0usize); 1024];
    let mut literal = 0;
    let mut start = 0;
    for line in raw.split_inclusive(|&b| b == b'\n') {
        let end = start + line.len();
        let (mut j, prev_end) = std::mem::replace(&mut history[key(line)], (start, end));
        let mut i = start;
        start = end;
        while i < end && j < prev_end {
            let from = i;
            while i < end && j < prev_end && raw[i] == raw[j] {
                i += 1;
                j += 1;
            }
            if i - from >= 6 {
                spans.literal(&raw[literal..from])?;
                spans.reference(i - j, i - from)?;
                literal = i;
            }
            if i == end || j == prev_end {
                break;
            }
            // Try to realign after a change in the width of a number. Do
            // not parse, round or rewrite the number, even in the prediction.
            if numeric(raw[i]) || numeric(raw[j]) {
                let a = skip_number(raw, i, end);
                let b = skip_number(raw, j, prev_end);
                if a < end && b < prev_end && raw[a] == raw[b] && matches!(raw[a], b',' | b']' | b'}') {
                    i = a;
                    j = b;
                    continue;
                }
            }
            i += 1;
            j += 1;
        }
    }
    if spans.distance == 0 {
        return None;
    }
    spans.literal(&raw[literal..])?;
    spans.data.copy_within(spans.tail.., spans.cursor);
    spans.data.truncate(spans.cursor + raw.len() - spans.tail);
    Some(spans.data)
}
