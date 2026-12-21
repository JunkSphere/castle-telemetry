//! Combine the uncompressed codec 7 columns of up to 128 packets. Keep
//! prefixes and kind order, then store a nonzero bitmap and the residuals
//! for each (kind, field) pair. Clock residuals use ZigZag byte planes.
use super::super::take;
use crate::container::MAX_FRAME;
use anyhow::{Context, Result, ensure};
use std::ops::Range;

const PACKETS: usize = 128;
const RECORD: usize = 128;
const KINDS: usize = 10;
const FIELDS: usize = RECORD / 4 - 1;
const CLOCK: usize = 2;

fn dimensions(sizes: &[usize]) -> Result<(usize, usize)> {
    ensure!((1..=PACKETS).contains(&sizes.len())
        && sizes.iter().all(|n| (RECORD..=MAX_FRAME).contains(n)), "Invalid RNG packet sizes");
    Ok((sizes.iter().map(|n| n % RECORD).sum(), sizes.iter().map(|n| n / RECORD).sum()))
}

struct Span {
    packet: usize,
    start: usize,
    stride: usize,
}

impl Span {
    fn range(&self, field: usize) -> Range<usize> {
        let at = self.start + field * self.stride;
        at..at + self.stride
    }
}

#[derive(Default)]
struct Kind {
    count: usize,
    spans: Vec<Span>,
}

// Compute offsets solely from validated packet sizes and one tag per
// record. Each packet begins with a possible fragment and u32 kind words.
fn layout(sizes: &[usize], mut tags: &[u8]) -> Result<[Kind; KINDS]> {
    let mut kinds: [Kind; KINDS] = Default::default();
    for (packet, &size) in sizes.iter().enumerate() {
        let rows = size / RECORD;
        let mut counts = [0usize; KINDS];
        for &tag in take(&mut tags, rows)? {
            ensure!((1..KINDS).contains(&usize::from(tag)), "Unknown RNG kind");
            counts[usize::from(tag)] += 1;
        }
        let mut start = size % RECORD + 4 * rows;
        for (kind, count) in kinds.iter_mut().zip(counts) {
            if count == 0 { continue; }
            let stride = 4 * count;
            kind.spans.push(Span { packet, start, stride });
            kind.count += count;
            start += FIELDS * stride;
        }
        ensure!(start == size, "Invalid RNG packet layout");
    }
    ensure!(tags.is_empty(), "Extra RNG kinds");
    Ok(kinds)
}

fn write_clock(out: &mut Vec<u8>, words: &mut Vec<u32>) {
    while !words.is_empty() {
        words.retain_mut(|word| {
            let byte = (*word & 127) as u8;
            *word >>= 7;
            out.push(if *word == 0 { byte } else { byte | 128 });
            *word != 0
        });
    }
}

fn read_clock(src: &mut &[u8], count: usize) -> Result<Vec<u32>> {
    let mut words = vec![0u32; count];
    for shift in [0, 7, 14, 21, 28] {
        let mut more = false;
        for word in &mut words {
            // The high bit of the preceding byte marks words that need
            // another plane. Replace that bit with the next seven bits.
            if shift != 0 && *word < (1 << shift) { continue; }
            let (&byte, tail) = src.split_first().context("Short RNG clock plane")?;
            *src = tail;
            ensure!(byte != 0 && (shift != 28 || byte < 16), "Invalid RNG clock residual");
            *word = (*word & ((1 << shift) - 1)) | (u32::from(byte) << shift);
            more |= byte >= 128;
        }
        if !more { break; }
    }
    for word in &mut words {
        *word = (*word >> 1) ^ 0u32.wrapping_sub(*word & 1);
    }
    Ok(words)
}

pub(super) fn encode(packets: &[Vec<u8>]) -> Result<Vec<u8>> {
    ensure!(packets.len() <= PACKETS, "Too many RNG packets");
    let sizes: Vec<_> = packets.iter().map(Vec::len).collect();
    let (prefix, rows) = dimensions(&sizes)?;
    let mut out = Vec::with_capacity(prefix + rows);
    for packet in packets { out.extend_from_slice(&packet[..packet.len() % RECORD]); }
    let mut nonzero = 0;
    for packet in packets {
        let body = &packet[packet.len() % RECORD..];
        let (tags, fields) = body.split_at(4 * (packet.len() / RECORD));
        for &[kind, a, b, c] in tags.as_chunks::<4>().0 {
            ensure!(a | b | c == 0, "Invalid RNG kind word");
            out.push(kind);
        }
        nonzero += fields.as_chunks::<4>().0.iter().filter(|&&w| w != [0; 4]).count();
    }
    let kinds = layout(&sizes, &out[prefix..])?;
    let masks: usize = kinds.iter().map(|kind| kind.count.div_ceil(8) * FIELDS).sum();
    // Only the clock column can use a fifth byte. Reserve for the actual
    // nonzero count to avoid retaining a second frame set for sparse Logs.
    out.reserve_exact(masks + 4 * nonzero + rows);
    let mut clock = Vec::new();
    for kind in kinds {
        if kind.count == 0 { continue; }
        for field in 0..FIELDS {
            let mask = out.len();
            out.resize(mask + kind.count.div_ceil(8), 0);
            let mut index = 0;
            for span in &kind.spans {
                for &word in packets[span.packet][span.range(field)].as_chunks::<4>().0 {
                    if word != [0; 4] {
                        out[mask + index / 8] |= 128 >> (index % 8);
                        if field == CLOCK {
                            let n = u32::from_le_bytes(word);
                            clock.push((n << 1) ^ 0u32.wrapping_sub(n >> 31));
                        } else {
                            out.extend_from_slice(&word);
                        }
                    }
                    index += 1;
                }
            }
            if field == CLOCK { write_clock(&mut out, &mut clock); }
        }
    }
    Ok(out)
}

pub(super) fn decode(mut src: &[u8], sizes: &[usize]) -> Result<Vec<Vec<u8>>> {
    let (prefix, rows) = dimensions(sizes)?;
    let mut prefixes = take(&mut src, prefix)?;
    let mut tags = take(&mut src, rows)?;
    let kinds = layout(sizes, tags)?;
    let masks: usize = kinds.iter().map(|kind| kind.count.div_ceil(8) * FIELDS).sum();
    ensure!((masks..=masks + rows * (4 * FIELDS + 1)).contains(&src.len()), "Invalid RNG payload size");
    let mut packets = Vec::with_capacity(sizes.len());
    for &size in sizes {
        let mut packet = Vec::with_capacity(size);
        packet.extend_from_slice(take(&mut prefixes, size % RECORD)?);
        for &tag in take(&mut tags, size / RECORD)? {
            packet.extend_from_slice(&[tag, 0, 0, 0]);
        }
        packet.resize(size, 0);
        packets.push(packet);
    }
    for kind in kinds {
        if kind.count == 0 { continue; }
        for field in 0..FIELDS {
            let mask = take(&mut src, kind.count.div_ceil(8))?;
            let padding = mask.len() * 8 - kind.count;
            ensure!(mask[mask.len() - 1] & ((1 << padding) - 1) == 0, "Invalid RNG mask padding");
            let count = mask.iter().map(|b| b.count_ones() as usize).sum();
            let values = if field == CLOCK {
                read_clock(&mut src, count)?
            } else {
                take(&mut src, 4 * count)?.as_chunks::<4>().0.iter()
                    .map(|&w| u32::from_le_bytes(w)).collect()
            };
            let mut values = values.into_iter();
            let mut index = 0;
            for span in &kind.spans {
                for word in packets[span.packet][span.range(field)].as_chunks_mut::<4>().0 {
                    if mask[index / 8] & (128 >> (index % 8)) != 0 {
                        let n = values.next().context("Missing RNG residual")?;
                        ensure!(n != 0, "Unexpected zero RNG residual");
                        *word = n.to_le_bytes();
                    }
                    index += 1;
                }
            }
        }
    }
    ensure!(src.is_empty(), "Extra RNG residuals");
    Ok(packets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::rng_columns;

    #[test]
    fn exact_bitmaps_and_clock_planes_across_packets() -> Result<()> {
        let mut a = vec![77, 88];
        a.extend([3u32, 3, 0x11002233, 0, 0, 0, 64, u32::MAX].into_iter().flat_map(u32::to_le_bytes));
        a.resize(2 + RECORD * 2, 0);
        let mut b: Vec<u8> = [3u32, 0x23234322, 0, 1 << 31].into_iter().flat_map(u32::to_le_bytes).collect();
        b.resize(RECORD, 0);
        let mut expected = vec![77, 88, 3, 3, 3, 0xa0];
        expected.extend([0x11002233u32, 0x23234322].into_iter().flat_map(u32::to_le_bytes));
        expected.extend([0, 0xe0, 0x80, 1, 255, 1, 255, 255, 255, 15]);
        expected.extend([0; 28]);
        let packets = vec![a, b];
        assert_eq!(encode(&packets)?, expected);
        assert_eq!(decode(&expected, &[258, 128])?, packets);
        Ok(())
    }

    #[test]
    fn mixed_codec_seven_packets_and_full_frame() -> Result<()> {
        let mut packets = Vec::new();
        let sizes = [64 + 17 * RECORD, MAX_FRAME, 9 * RECORD];
        for size in sizes {
            let mut raw = vec![42; size % RECORD];
            for i in 0..size / RECORD {
                let mut row = [0u32; 32];
                row[8] = (i % 9 + 1) as u32;
                row[2] = (i as u32).wrapping_mul(0x98765431);
                row[31] = i as u32;
                raw.extend(row.into_iter().flat_map(u32::to_le_bytes));
            }
            packets.push(rng_columns::encode(&raw).unwrap());
        }
        let packed = encode(&packets)?;
        assert!(packed.len() < MAX_FRAME);
        assert_eq!(decode(&packed, &sizes)?, packets);
        Ok(())
    }

    #[test]
    fn invalid_sizes_kinds_and_sparse_columns_are_rejected() -> Result<()> {
        for sizes in [&[][..], &[127], &[MAX_FRAME + 1], &[usize::MAX], &[128; PACKETS + 1]] {
            assert!(decode(&[], sizes).is_err());
        }
        assert!(encode(&[]).is_err());
        for tag in [0u32, 10, 257] {
            let mut packet = vec![0; RECORD];
            packet[..4].copy_from_slice(&tag.to_le_bytes());
            assert!(encode(&[packet]).is_err());
        }
        let mut packet = vec![0; RECORD];
        packet[0] = 1;
        packet[4] = 77;
        packet[12] = 64;
        let bytes = encode(&[packet])?;
        for end in 0..bytes.len() { assert!(decode(&bytes[..end], &[RECORD]).is_err()); }
        for (at, value) in [(0, 10), (1, 129), (2, 0), (9, 0)] {
            let mut bad = bytes.clone();
            bad[at] = value;
            assert!(decode(&bad, &[RECORD]).is_err());
        }
        let mut extra = bytes;
        extra.push(0);
        assert!(decode(&extra, &[RECORD]).is_err());
        assert!(read_clock(&mut &[128, 128, 128, 128, 16][..], 1).is_err());
        Ok(())
    }
}
