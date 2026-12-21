//! Offline trial. This module is a child of container::entity.
//! Its input and output are plain transposed codec-6 text, before Zstd.
//! No change to any physical codec, directory bit, or logical member.
use super::{COMPRESSED_BLOCK, KEYS, LIMIT, MAX_LANES, Values, append, column, decode,
    digits, get, lane_key, line_size, logged_properties, put, take};
use crate::container::group::density;
use anyhow::{Context, Result, ensure};
use std::{cmp::Reverse, collections::HashMap, fs, io::Write};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode { Sorted, First, Split, Slot, Native }

fn choose_lane(row: &[u8], mode: Mode) -> Option<(u8, u32)> {
    if mode == Mode::Native { return lane_key(row); }
    let sorted = row.starts_with(br#"{"allocation_cookie":"#)
        && memchr::memmem::find(row, br#","event":"entity""#).is_some();
    if !sorted && !row.starts_with(br#"{"event":"entity""#) {
        return lane_key(row);
    }
    let numeric = |key: &[u8], first: bool| -> Option<u32> {
        let at = if first { memchr::memmem::find(row, key) }
            else { memchr::memmem::rfind(row, key) }?;
        Some(digits(&row[at + key.len()..])?.0)
    };
    if mode == Mode::Slot && let Some(slot) = numeric(KEYS[5], true) {
        return Some((0, slot));
    }
    let kind = if mode == Mode::Split && sorted { 15 } else { 0 };
    Some((kind, numeric(KEYS[6], mode == Mode::First)?))
}

// Same encoder as entity::encode, with only the lane selector changed.
// All decoding uses the existing Studio implementation.
fn encode_by_lane(text: &[u8], mode: Mode) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() > LIMIT { return None; }
    let mut ids = HashMap::new();
    let mut lanes: Vec<(usize, u8, Vec<&[u8]>)> = Vec::new();
    let (mut gaps, mut order, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    let mut input = text;
    let mut last = 0;
    let mut count = 0;
    while !input.is_empty() {
        count += 1;
        let mut body = column(&mut input).ok()?;
        if count > 8 || body.len() > COMPRESSED_BLOCK { return None; }
        get(&mut body).ok()?;
        for _ in 0..7 { column(&mut body).ok()?; }
        while let Some(n) = line_size(body).ok()? {
            let at = text.len() - input.len() - body.len();
            let row = take(&mut body, n).ok()?;
            let Some(key) = choose_lane(row, mode) else { continue };
            let id = *ids.entry(key).or_insert(lanes.len());
            if id == lanes.len() {
                if lanes.len() == MAX_LANES { return None; }
                lanes.push((id, key.0, Vec::new()));
            }
            let lane = &mut lanes[id].2;
            let same = lane.last().copied() == Some(row);
            if !same { lane.push(row); }
            put(&mut gaps, (at - last) as u64);
            put(&mut order, 2 * id as u64 + u64::from(same));
            rest.extend_from_slice(&text[last..at]);
            last = at + n;
        }
    }
    if lanes.is_empty() { return None; }
    rest.extend_from_slice(&text[last..]);
    let mut values = Values::default();
    let mut lengths = Vec::new();
    // Place similar lines together. Only the encoder needs to sort them.
    lanes.sort_unstable_by_key(|(id, kind, rows)| (*kind, Reverse(rows.len()), *id));
    let mut ranks = vec![0; lanes.len()];
    for (rank, (id, _, lane)) in lanes.into_iter().enumerate() {
        ranks[id] = rank;
        let mut size = 0;
        for row in lane {
            values.add(row)?;
            size += row.len();
        }
        put(&mut lengths, size as u64);
    }
    let mut commands = order.as_slice();
    let mut ranked = Vec::with_capacity(order.len());
    while !commands.is_empty() {
        let c = get(&mut commands).ok()?;
        put(&mut ranked, 2 * ranks[(c >> 1) as usize] as u64 + (c & 1));
    }
    let mut out = Vec::new();
    // A zero decoded length is impossible in the original entity format.
    put(&mut out, 0);
    let mut extra = None;
    if let Some(packed) = crate::container::writes::encode(&rest)
        && let Some([flags, magnitudes, codes]) = logged_properties(&values.codes)
    {
        put(&mut out, 0);
        rest = packed;
        extra = Some([flags, magnitudes]);
        values.codes = codes;
    }
    put(&mut out, text.len() as u64);
    for col in [gaps, ranked, lengths, rest].into_iter().chain(values.columns) {
        append(&mut out, &col);
    }
    if let Some(columns) = extra {
        for col in columns { append(&mut out, &col); }
    }
    out.extend_from_slice(&values.codes);
    (out.len() < text.len()).then_some(out)
}

fn chunk<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let tag = usize::try_from(get(src)?)?;
    ensure!(tag & 1 == 1, "Expected an encoded entity chunk");
    take(src, tag >> 1)
}

fn transform_mode(input: &[u8], count: usize, limit: usize, mode: Mode) -> Result<Option<Vec<u8>>> {
    ensure!((2..=64).contains(&count) && input.len() <= limit && limit <= 192 * 1024 * 1024,
        "Invalid count or text bound");
    let original = density::unrotate(input, count, limit)?;
    let mut source = original.as_slice();
    let mut packed = Vec::new();
    for _ in 0..count.div_ceil(8) {
        let old = chunk(&mut source)?;
        let decoded = decode(old, LIMIT)?;
        let candidate = encode_by_lane(&decoded, mode);
        // Keep the original chunk if the writer cannot use the same layout.
        let chosen = candidate.as_deref().filter(|bytes|
            bytes.starts_with(&[0, 0]) == old.starts_with(&[0, 0])).unwrap_or(old);
        put(&mut packed, 2 * chosen.len() as u64 + 1);
        packed.extend_from_slice(chosen);
    }
    ensure!(source.is_empty(), "Extra original entity chunks");
    // Reuse the original range coder for writes and the existing transpose.
    let Some((result, 4)) = density::text(&packed, count, limit)? else { return Ok(None) };
    drop(packed);
    if result == input { return Ok(None); }
    // Compare after all transforms, including range coding and rotation.
    // Every chunk includes all length prefixes and the original member data.
    let check = density::unrotate(&result, count, limit)?;
    let mut before = original.as_slice();
    let mut after = check.as_slice();
    for i in 0..count.div_ceil(8) {
        let a = decode(chunk(&mut before)?, LIMIT)?;
        let b = decode(chunk(&mut after)?, LIMIT)?;
        ensure!(a == b, "Changed entity data in chunk {i}");
    }
    ensure!(before.is_empty() && after.is_empty(), "Extra verified entity chunks");
    Ok(Some(result))
}

pub fn transform(input: &[u8], count: usize, limit: usize) -> Result<Option<Vec<u8>>> {
    transform_mode(input, count, limit, Mode::Sorted)
}

// Usage: lane INPUT OUTPUT MEMBER_COUNT TEXT_LIMIT [sorted|first|split|slot|native]
// Keep this payload only if its actual Zstd size beats the original.
pub fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    ensure!((5..=6).contains(&args.len()), "Expected INPUT OUTPUT MEMBER_COUNT TEXT_LIMIT [MODE]");
    let count = args[3].to_str().context("Expected member count")?.parse::<usize>()?;
    let limit = args[4].to_str().context("Expected text bound")?.parse::<usize>()?;
    let mode = match args.get(5).map(|s| s.to_str().context("Invalid mode")).transpose()?.unwrap_or("sorted") {
        "sorted" => Mode::Sorted,
        "first" => Mode::First,
        "split" => Mode::Split,
        "slot" => Mode::Slot,
        "native" => Mode::Native,
        _ => anyhow::bail!("Unknown lane mode"),
    };
    ensure!(limit <= 192 * 1024 * 1024 && fs::metadata(&args[1])?.len() <= limit as u64,
        "Invalid input size");
    let input = fs::read(&args[1])?;
    let candidate = if mode == Mode::Sorted { transform(&input, count, limit)? }
        else { transform_mode(&input, count, limit, mode)? };
    let out = candidate.as_deref().unwrap_or(&input);
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&args[2])?;
    file.write_all(out)?;
    file.flush()?;
    println!("verified={} input={} output={}", candidate.is_some(), input.len(), out.len());
    Ok(())
}
