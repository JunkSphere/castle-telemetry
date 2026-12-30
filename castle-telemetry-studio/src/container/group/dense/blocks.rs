//! Entropy coding is independent for each field. Store incompressible
//! fields verbatim, including the range-coded parts of clock and write data.
use super::{Layout, WINDOW, lanes as lane_order, matrices, mix, sorted, subcolumns, number, put, take, LoadControl};
use anyhow::{Result, ensure};
use liblzma::stream::{Action, Check, Filters, LzmaOptions, Status, Stream};
use std::{io::Write, thread};

fn compress(data: &[u8], index: usize, control: &LoadControl) -> Result<Vec<u8>> {
    let mut options = LzmaOptions::new_preset(6 | (1 << 31))?;
    let dict = data.len().clamp(4096, 1 << 24).next_power_of_two();
    let (lc, pb) = match index {
        4 | 8 | 9 | 12 => (4, 0),    // Drawing deltas and lane ranks
        0 | 5 | 6 | 7 | 19 | 20 | 43 => (1, 0),
        _ => (3, 0),
    };
    options.dict_size(dict as u32).literal_context_bits(lc).position_bits(pb);
    let mut filters = Filters::new();
    filters.lzma2(&options);
    let stream = Stream::new_stream_encoder(&filters, Check::Crc32)?;
    let mut writer = liblzma::write::XzEncoder::new_stream(Vec::new(), stream);
    // Keep a single XZ stream, but allow cancellation inside large columns.
    for chunk in data.chunks(crate::container::CHUNK) {
        control.check()?;
        writer.write_all(chunk)?;
    }
    Ok(writer.finish()?)
}

pub(super) fn pack(data: &[u8], index: usize) -> Result<Vec<u8>> {
    pack_for_load(data, index, &LoadControl::default())
}

pub(super) fn pack_for_load(data: &[u8], index: usize, control: &LoadControl) -> Result<Vec<u8>> {
    control.check()?;
    ensure!(data.len() <= WINDOW, "Column too large");
    let mut out = Vec::new();
    let mut packed = Vec::new();
    if data.len() > 80 && index != 16 {
        packed = compress(data, index, control)?;
    }
    let coded = !packed.is_empty() && packed.len() < data.len();
    let stored = if coded { &packed[..] } else { data };
    if index != 4 && mix::eligible(index, data.len()) {
        control.check()?;
        let alternate = mix::encode(data, index)?;
        if alternate.len() + 2 < stored.len() {
            put(&mut out, 1);
            put(&mut out, alternate.len() as u64);
            out.extend_from_slice(&alternate);
            return Ok(out);
        }
    }
    put(&mut out, stored.len() as u64 * 2 + u64::from(coded));
    out.extend_from_slice(stored);
    Ok(out)
}

pub(super) fn unpack(src: &mut &[u8], n: usize, field: Option<usize>) -> Result<Vec<u8>> {
    ensure!(n <= WINDOW, "Oversized dense column");
    let code = number(src)?;
    if code == 1 {
        let index = field.ok_or_else(|| anyhow::anyhow!("Unexpected context stream"))?;
        let len = number(src)?;
        return mix::decode(take(src, len)?, n, index);
    }
    let data = take(src, code >> 1)?;
    if code & 1 == 0 {
        ensure!(data.len() == n, "Wrong dense literal size");
        return Ok(data.to_vec());
    }
    ensure!(data.len() < n, "Invalid compressed column");
    let mut stream = Stream::new_stream_decoder(32 << 20, 0)?;
    let mut bytes = vec![0; n + 1];
    let status = stream.process(data, &mut bytes, Action::Finish)?;
    ensure!(status == Status::StreamEnd && stream.total_in() == data.len() as u64
        && stream.total_out() == n as u64, "Corrupt dense column");
    bytes.truncate(n);
    Ok(bytes)
}

// Decode expensive context streams in parallel. Parse their framing here
// so no worker can consume bytes belonging to the next field.
pub(super) fn decode(src: &mut &[u8], sizes: &[usize], layouts: &[Layout], version: u8, control: &LoadControl)
    -> Result<Vec<Vec<u8>>>
{
    let mut result = vec![Vec::new(); sizes.len()];
    let lanes = thread::available_parallelism().map_or(1, usize::from).min(4);
    thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for (i, &size) in sizes.iter().enumerate() {
            control.check()?;
            let tag = src.first().copied();
            if version >= 5 && matches!(tag, Some(7 | 9)) {
                result[i] = restore_split(src, size, i, layouts)?;
            } else if version >= 4 && tag == Some(3) {
                result[i] = restore_window(src, size, i, layouts)?;
            } else if (version >= 2 && tag == Some(1)) || (version >= 4 && tag == Some(5)) {
                take(src, 1)?;
                let n = number(src)?;
                let data = take(src, n)?;
                ensure!(n < size, "Oversized entropy stream");
                let sorted = tag == Some(5);
                ensure!(if sorted { sorted::eligible(i, size) && (version >= 5 || size <= 48 << 20) }
                    else { (version >= 4 || i != 6) && mix::eligible(i, size) },
                    "Unsupported entropy field");
                workers.push((i, thread::Builder::new().spawn_scoped(scope, move || {
                    if sorted { sorted::decode(data, size) } else { mix::decode(data, size, i) }
                })?));
                if workers.len() == lanes {
                    let (at, job) = workers.remove(0);
                    result[at] = job.join().map_err(|_| anyhow::anyhow!("Column worker stopped"))??;
                }
            } else {
                result[i] = unpack(src, size, None)?;
            }
        }
        for (at, job) in workers {
            result[at] = job.join().map_err(|_| anyhow::anyhow!("Column worker stopped"))??;
        }
        Ok(())
    })?;
    Ok(result)
}

// Only XZ or literal payloads are valid inside tag 3. The intermediate
// size is independent of the final field length and never recursive.
fn restore_window(src: &mut &[u8], size: usize, index: usize, layouts: &[Layout]) -> Result<Vec<u8>> {
    ensure!(take(src, 1)? == [3], "Invalid window transform tag");
    let len = number(src)?;
    ensure!(matches!(index, 5 | 23 | 42) && len <= WINDOW, "Invalid window transform");
    if index != 5 {
        ensure!(len <= size + subcolumns::OVERHEAD, "Oversized row transform");
    }
    let bytes = unpack(src, len, None)?;
    let data = if index == 5 {
        let lengths: Vec<_> = layouts.iter().map(|g| g.encoded[index]).collect();
        matrices::decode(index, &bytes, &lengths)?
    } else {
        subcolumns::decode(&bytes, index, size)?
    };
    ensure!(data.len() == size, "Wrong window field size");
    Ok(data)
}

fn restore_split(src: &mut &[u8], size: usize, index: usize, layouts: &[Layout]) -> Result<Vec<u8>> {
    let tag = take(src, 1)?[0];
    ensure!(matches!((index, tag), (5, 7) | (12, 9)), "Invalid split column");
    let n = number(src)?;
    ensure!(n < size, "Oversized split column");
    let mut payload = take(src, n)?;
    let lengths: Vec<_> = layouts.iter().map(|g| g.encoded[index]).collect();
    if tag == 9 { return lane_order::unpack(payload, size, &lengths); }
    let data = matrices::unpack(&mut payload, &lengths)?;
    ensure!(payload.is_empty() && data.len() == size, "Wrong matrix block size");
    Ok(data)
}

fn field(data: &[u8], i: usize, layouts: &[Layout], control: &LoadControl) -> Result<Vec<u8>> {
    control.check()?;
    let mut best = if i == 1 && layouts.iter().all(|g| g.flags & (1 << 52) != 0) {
        let mut out = Vec::new();
        put(&mut out, data.len() as u64 * 2);
        out.extend_from_slice(data);
        out
    } else { pack_for_load(data, i, control)? };
    control.check()?;
    if matches!(i, 5 | 23 | 42) && data.len() > 256 {
        let candidate = if i == 5 {
            let lengths: Vec<_> = layouts.iter().map(|g| g.encoded[i]).collect();
            if let Ok(bytes) = matrices::pack(data, &lengths) && bytes.len() + 6 < best.len() {
                best = vec![7];
                put(&mut best, bytes.len() as u64);
                best.extend_from_slice(&bytes);
            }
            matrices::encode(i, data, &lengths)
        } else { subcolumns::encode(data, i) };
        if let Ok(transformed) = candidate && transformed.len() <= WINDOW {
            let mut out = vec![3];
            put(&mut out, transformed.len() as u64);
            let packed = compress(&transformed, i, control)?;
            if packed.len() < transformed.len() {
                put(&mut out, packed.len() as u64 * 2 + 1);
                out.extend_from_slice(&packed);
                if out.len() < best.len() { best = out; }
            }
        }
    }
    if i == 12 && layouts.iter().all(|g| g.encoded[i] == 0 || g.flags & (1 << i) != 0) {
        let lengths: Vec<_> = layouts.iter().map(|g| g.encoded[i]).collect();
        if let Ok(bytes) = lane_order::pack(data, &lengths) && bytes.len() + 6 < best.len() {
            best = vec![9];
            put(&mut best, bytes.len() as u64);
            best.extend_from_slice(&bytes);
        }
    }
    control.check()?;
    if sorted::eligible(i, data.len()) && let Ok(bytes) = sorted::encode(data)
        && bytes.len() + 6 < best.len() {
        best = vec![5];
        put(&mut best, bytes.len() as u64);
        best.extend_from_slice(&bytes);
    }
    control.check()?;
    let mut src = best.as_slice();
    let decoded = match src.first() {
        Some(7 | 9) => restore_split(&mut src, data.len(), i, layouts)?,
        Some(3) => restore_window(&mut src, data.len(), i, layouts)?,
        Some(5) => {
            take(&mut src, 1)?;
            let n = number(&mut src)?;
            sorted::decode(take(&mut src, n)?, data.len())?
        }
        _ => unpack(&mut src, data.len(), Some(i))?,
    };
    ensure!(decoded == data && src.is_empty(), "Column compression did not round-trip");
    Ok(best)
}

pub(super) fn encode(columns: &[Vec<u8>], layouts: &[Layout], control: &LoadControl) -> Result<Vec<Vec<u8>>> {
    let lanes = thread::available_parallelism().map_or(1, usize::from).min(4);
    encode_with_lanes(columns, layouts, control, lanes)
}

fn encode_with_lanes(columns: &[Vec<u8>], layouts: &[Layout], control: &LoadControl, lanes: usize)
    -> Result<Vec<Vec<u8>>>
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    // A large motion suffix array can need hundreds of MiB by itself.
    // Keep that trial isolated. Small motion fields can share the queue.
    let separate = columns[9].len() > crate::container::MAX_FRAME;
    let mut stored = vec![Vec::new(); columns.len()];
    if separate { stored[9] = field(&columns[9], 9, layouts, control)?; }
    // Two equal-sized columns can have very different prediction costs.
    // Let each free worker take the largest remaining one, keeping the
    // same cap on match finders and serialising results in field order.
    let mut order: Vec<_> = (0..columns.len()).filter(|&i| !separate || i != 9).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(columns[i].len()));
    let next = AtomicUsize::new(0);
    thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for _ in 0..lanes {
            workers.push(thread::Builder::new().spawn_scoped(scope, || -> Result<Vec<_>> {
                let mut done = Vec::new();
                while let Some(&i) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                    done.push((i, field(&columns[i], i, layouts, control)?));
                }
                Ok(done)
            })?);
        }
        for worker in workers {
            for (i, bytes) in worker.join().map_err(|_| anyhow::anyhow!("Column worker stopped"))?? {
                stored[i] = bytes;
            }
        }
        Ok(())
    })?;
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_fields_match_serial_encoding() -> Result<()> {
        let mut columns = vec![Vec::new(); super::super::FIELDS];
        for i in [3, 9, 13, 14, 20, 30, 38] {
            columns[i] = (0..20000usize).map(|n| (n / (i + 1)) as u8).collect();
        }
        let control = LoadControl::default();
        let expected = encode_with_lanes(&columns, &[], &control, 1)?;
        assert_eq!(encode_with_lanes(&columns, &[], &control, 4)?, expected);
        Ok(())
    }

    #[test]
    fn rejects_wrong_output_size_truncation_and_corruption() -> Result<()> {
        for data in [vec![], vec![0; 31], vec![42; 102400]] {
            let bytes = pack(&data, 0)?;
            assert_eq!(unpack(&mut bytes.as_slice(), data.len(), None)?, data);
            assert!(unpack(&mut bytes.as_slice(), data.len()+1, None).is_err());
            for i in 0..bytes.len() {
                assert!(unpack(&mut &bytes[..i], data.len(), None).is_err());
            }
            if data.len() > 1000 {
                assert!(bytes.len() < 256);
                let mut bad = bytes;
                bad[42] ^= 1;
                assert!(unpack(&mut bad.as_slice(), data.len(), None).is_err());
            }
        }
        Ok(())
    }
}
