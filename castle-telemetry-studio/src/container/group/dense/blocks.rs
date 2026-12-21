//! Entropy coding is independent for each field. Store incompressible
//! fields verbatim, including the range-coded parts of clock and write data.
use super::{WINDOW, mix, number, put, take, LoadControl};
use anyhow::{Result, ensure};
use liblzma::stream::{Action, Check, Filters, LzmaOptions, Status, Stream};
use std::{io::Write, thread};

fn compress(data: &[u8], index: usize) -> Result<Vec<u8>> {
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
    writer.write_all(data)?;
    Ok(writer.finish()?)
}

pub(super) fn pack(data: &[u8], index: usize) -> Result<Vec<u8>> {
    ensure!(data.len() <= WINDOW, "Column too large");
    let mut out = Vec::new();
    let mut packed = Vec::new();
    if data.len() > 80 && index != 16 {
        packed = compress(data, index)?;
    }
    let coded = !packed.is_empty() && packed.len() < data.len();
    let stored = if coded { &packed[..] } else { data };
    if mix::eligible(index, data.len()) {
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
pub(super) fn decode(src: &mut &[u8], sizes: &[usize], version: u8, control: &LoadControl)
    -> Result<Vec<Vec<u8>>>
{
    let mut result = vec![Vec::new(); sizes.len()];
    let lanes = thread::available_parallelism().map_or(1, usize::from).min(4);
    thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for (i, &size) in sizes.iter().enumerate() {
            control.check()?;
            if version == 2 && src.first() == Some(&1) {
                take(src, 1)?;
                let n = number(src)?;
                let data = take(src, n)?;
                workers.push((i, thread::Builder::new().spawn_scoped(scope, move || {
                    mix::decode(data, size, i)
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

pub(super) fn encode(columns: &[Vec<u8>]) -> Result<Vec<Vec<u8>>> {
    // Limit independent match finders to four. Schedule larger columns
    // first and write in field order regardless of completion order.
    let lanes = thread::available_parallelism().map_or(1, usize::from).min(4);
    let mut order: Vec<_> = (0..columns.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(columns[i].len()));
    let mut stored = vec![Vec::new(); columns.len()];
    thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for lane in 0..lanes {
            let jobs = order.iter().skip(lane).step_by(lanes);
            workers.push(thread::Builder::new().spawn_scoped(scope, move || -> Result<Vec<_>> {
                jobs.map(|&i| {
                    let compressed = pack(&columns[i], i)?;
                    let mut input = compressed.as_slice();
                    ensure!(unpack(&mut input, columns[i].len(), Some(i))? == columns[i] && input.is_empty(),
                        "Column compression did not round-trip");
                    Ok((i, compressed))
                }).collect()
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
