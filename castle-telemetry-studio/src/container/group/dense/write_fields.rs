//! Sparse corrections for the write columns, applied after the attribute
//! filter. All histories are local to one entity chunk. The rows themselves
//! stay in execution order, even when several actors share a history slot.
use super::{FIELDS, LIMIT, MEMBERS, get, number, put, take};
use crate::container::writes;
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;

const MAX_ROWS: usize = 65_536;
const RECENT: usize = 16;
const INPUT: [usize; 8] = [14, 15, 17, 18, 19, 20, 21, 22];
const OUTPUT: [usize; 5] = [14, 15, 17, 20, 21];

fn part<'a>(src: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(src)?;
    take(src, n)
}

fn zig(x: u64) -> u64 {
    (x << 1) ^ 0u64.wrapping_sub(x >> 63)
}

fn unzig(x: u64) -> u64 {
    (x >> 1) ^ 0u64.wrapping_sub(x & 1)
}

// Each exception list ends at its column boundary, with no sentinel.
// On encode the cursor points just past the previous exception. On decode
// it points to the next exception, or the end of the rows.
struct Exceptions(usize);

impl Exceptions {
    fn new(inverse: bool, src: &mut &[u8], rows: usize) -> Result<Self> {
        let mut cursor = Self(0);
        if inverse { cursor.read(src, 0, rows)?; }
        Ok(cursor)
    }

    fn read(&mut self, src: &mut &[u8], start: usize, rows: usize) -> Result<()> {
        self.0 = if src.is_empty() {
            rows
        } else {
            let skip = number(src)?;
            ensure!(skip < rows - start, "Invalid sparse write position");
            start + skip
        };
        Ok(())
    }

    fn write(&mut self, out: &mut Vec<u8>, i: usize) {
        put(out, (i - self.0) as u64);
        self.0 = i + 1;
    }
}

#[derive(Default)]
struct Row {
    name: usize,
    actor: u64,
    change: u32,
    classes: [usize; 2],
}

// Most consecutive tuples share a comma and advance by one. The recorder
// flushes 22 tuples per page. 83 is a common distance across page headers.
// Unexpected page sizes, missing tuples and order resets stay explicit.
fn positions(rows: &mut [Row], [mut gaps, mut orders, mut actors]: [&[u8]; 3],
             [g, switches, ids]: [&mut Vec<u8>; 3], inverse: bool) -> Result<()> {
    let n = rows.len();
    let mut pages = Exceptions::new(inverse, &mut gaps, n)?;
    let mut flips = Exceptions::new(inverse, &mut orders, n)?;
    let mut recent = Vec::with_capacity(RECENT);
    let mut transitions = HashMap::new();
    let (mut order, mut actor, mut name) = (0u64, 0u64, 0usize);
    for (i, row) in rows.iter_mut().enumerate() {
        let expected = if order % 22 == 0 { 83 } else { 1 };
        let next = order.wrapping_add(1);
        if inverse {
            let (gap, position) = if pages.0 == i {
                let code = get(&mut gaps)?;
                let pair = if code == 0 {
                    (83, 1)
                } else {
                    let delta = get(&mut gaps)?;
                    (code - 1, if delta == 0 { 1 } else { next.wrapping_add(unzig(delta - 1)) })
                };
                pages.read(&mut gaps, i + 1, n)?;
                pair
            } else { (expected, next) };
            put(g, gap);
            put(switches, zig(position.wrapping_sub(order)));
            order = position;
        } else {
            let gap = get(&mut gaps)?;
            order = order.wrapping_add(writes::step(&mut orders)?);
            if gap != expected || order != next {
                pages.write(g, i);
                if order == 1 && gap == 83 {
                    put(g, 0);
                } else {
                    put(g, gap.checked_add(1).context("Oversized write gap")?);
                    let delta = zig(order.wrapping_sub(next));
                    put(g, if order == 1 { 0 } else { delta.checked_add(1).context("Write order overflow")? });
                }
            }
        }

        // Learn whether this pair of neighbouring attributes usually marks
        // an actor change. Only exceptions and actual changes need a code.
        let score = transitions.entry((name, row.name, order == 1)).or_insert(0i32);
        let prediction = *score > 0;
        let mut target = actor;
        if inverse {
            let flip = flips.0 == i;
            if flip { flips.read(&mut orders, i + 1, n)?; }
            if prediction != flip {
                let code = get(&mut actors)?;
                target = if code < RECENT as u64 {
                    *recent.get(code as usize).context("Missing recent write actor")?
                } else {
                    actor.wrapping_add(unzig(code - RECENT as u64))
                };
                ensure!(target != actor, "Unchanged write actor");
            }
            put(ids, zig(target.wrapping_sub(actor)));
        } else {
            target = actor.wrapping_add(writes::step(&mut actors)?);
            if prediction != (target != actor) { flips.write(switches, i); }
        }
        if target != actor {
            *score += 1;
            let rank = recent.iter().position(|&x| x == target);
            if !inverse {
                let code = match rank {
                    Some(rank) => rank as u64,
                    None => zig(target.wrapping_sub(actor)).checked_add(RECENT as u64)
                        .context("Write actor overflow")?,
                };
                put(ids, code);
            }
            if let Some(rank) = rank { recent.remove(rank); }
            if recent.len() == RECENT { recent.pop(); }
            recent.insert(0, target);
        } else {
            *score -= 1;
        }
        name = row.name;
        actor = target;
        row.actor = actor;
    }
    ensure!(gaps.is_empty() && orders.is_empty() && actors.is_empty(), "Unused write positions");
    Ok(())
}

fn class(value: u32) -> usize {
    if value == 0 { 0 } else if (65536..=0xffff0000).contains(&value) { 2 } else { 1 }
}

fn values(rows: &mut [Row], mut before: &[u8], mut changes: &[u8], out: &mut Vec<u8>,
          inverse: bool) -> Result<()> {
    // The attribute filter stores changes in name/actor order after its
    // 16-byte speed table. For speed codes the low word is just a proxy.
    // Both directions use the same proxy, and every correction is retained.
    take(&mut changes, 16)?;
    let mut order: Vec<_> = (0..rows.len()).collect();
    order.sort_unstable_by_key(|&i| (rows[i].name, rows[i].actor, i));
    for i in order { rows[i].change = unzig(get(&mut changes)?) as u32; }
    ensure!(changes.is_empty(), "Extra write changes");
    let mut slots = [0u32; 4096];
    let mut history = HashMap::new();
    let n = rows.len();
    let mut corrections = Exceptions::new(inverse, &mut before, n)?;
    for (i, row) in rows.iter_mut().enumerate() {
        let slot = ((row.actor as usize).wrapping_mul(0x9e37_79b1).wrapping_add(row.name)) & 4095;
        let prior = history.entry((row.actor, row.name)).or_insert(0u32);
        let (prediction, base) = if inverse { (*prior, slots[slot]) } else { (slots[slot], *prior) };
        let mut old = prediction;
        if !inverse || corrections.0 == i {
            let code = u32::try_from(get(&mut before)?)?;
            old = old.wrapping_add(unzig(u64::from(code)) as u32);
            if inverse { corrections.read(&mut before, i + 1, n)?; }
        }
        if inverse || old != base {
            if !inverse { corrections.write(out, i); }
            let d = old.wrapping_sub(base);
            put(out, u64::from((d << 1) ^ 0u32.wrapping_sub(d >> 31)));
        }
        let new = old.wrapping_add(row.change);
        row.classes = [class(old), class(new)];
        slots[slot] = new;
        *prior = new;
    }
    ensure!(before.is_empty(), "Extra prior write values");
    Ok(())
}

// Attribute types are usually stable within a name and value class.
// Learn three defaults per name and retain both exact tags on every miss.
fn types(rows: &[Row], names: usize, mut src: &[u8], out: &mut Vec<u8>, inverse: bool) -> Result<()> {
    let mut defaults = vec![[0u32; 3]; names];
    if inverse {
        for table in &mut defaults {
            for tag in table { *tag = u32::from(take(&mut src, 1)?[0]); }
        }
    } else {
        let mut sample = src;
        let mut counts = vec![[[0u32; 3]; 3]; names];
        for row in rows {
            for c in row.classes {
                let i = match get(&mut sample)? { 2 => 0, 4 => 1, 16 => 2, _ => continue };
                counts[row.name][c][i] += 1;
            }
        }
        for (table, histogram) in defaults.iter_mut().zip(counts) {
            for (tag, counts) in table.iter_mut().zip(histogram) {
                let mut best = 0;
                for (t, n) in [2, 4, 16].into_iter().zip(counts) {
                    if n > best { *tag = t; best = n; }
                }
                out.push(*tag as u8);
            }
        }
    }
    let mut misses = Exceptions::new(inverse, &mut src, rows.len())?;
    for (i, row) in rows.iter().enumerate() {
        let predicted = row.classes.map(|c| defaults[row.name][c]);
        let mut tags = predicted;
        if !inverse || misses.0 == i {
            for tag in &mut tags { *tag = u32::try_from(get(&mut src)?)?; }
            if inverse { misses.read(&mut src, i + 1, rows.len())?; }
        }
        if inverse || tags != predicted {
            if !inverse { misses.write(out, i); }
            for tag in tags { put(out, u64::from(tag)); }
        }
    }
    ensure!(src.is_empty(), "Extra write types");
    Ok(())
}

pub(super) fn transform(columns: &mut [Vec<u8>], inverse: bool) -> Result<()> {
    ensure!(columns.len() == FIELDS, "Invalid write columns");
    let mut budget = LIMIT;
    for col in columns.iter() {
        budget = budget.checked_sub(col.len()).context("Oversized write group")?;
    }
    budget += OUTPUT.iter().map(|&i| columns[i].len()).sum::<usize>();
    let mut input = INPUT.map(|i| columns[i].as_slice());
    let mut result: [Vec<u8>; 5] = Default::default();
    let mut chunks = 0;
    while !input[4].is_empty() {
        chunks += 1;
        ensure!(chunks <= MEMBERS.div_ceil(8), "Too many write chunks");
        let mut parts = [&[] as &[u8]; 8];
        for (p, col) in parts.iter_mut().zip(&mut input) { *p = part(col)?; }
        let [gaps, orders, actors, mut dictionary, mut ids, tags, before, changes] = parts;
        let names = writes::dictionary(&mut dictionary)?.len();
        let mut rows = Vec::new();
        while !ids.is_empty() {
            let name = number(&mut ids)?;
            ensure!(name < names && rows.len() < MAX_ROWS, "Invalid write name");
            rows.push(Row { name, ..Default::default() });
        }
        ensure!(!rows.is_empty(), "Empty write chunk");
        let mut fields: [Vec<u8>; 5] = Default::default();
        let [a, b, c, d, e] = &mut fields;
        positions(&mut rows, [gaps, orders, actors], [a, b, c], inverse)?;
        values(&mut rows, before, changes, e, inverse)?;
        types(&rows, names, tags, d, inverse)?;
        for (dest, bytes) in result.iter_mut().zip(fields) {
            put(dest, bytes.len() as u64);
            dest.extend_from_slice(&bytes);
        }
        ensure!(result.iter().map(Vec::len).sum::<usize>() <= budget, "Oversized write columns");
    }
    ensure!(chunks != 0 && input.iter().all(|s| s.is_empty()), "Incomplete write chunks");
    for (i, col) in OUTPUT.into_iter().zip(result) { columns[i] = col; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::group::dense::attributes;
    use std::io::Write;

    fn append(dest: &mut Vec<u8>, data: &[u8]) {
        put(dest, data.len() as u64);
        dest.extend_from_slice(data);
    }

    fn example() -> Result<Vec<Vec<u8>>> {
        let mut columns = vec![Vec::new(); FIELDS];
        for chunk in 0..2 {
            let mut text = Vec::new();
            for i in 0..960 {
                let name = ["temp_speed_x", "x", "y", "flags"][(i + chunk) % 4];
                let actor = [1, 4097, 1, 3, 12][(i / 4) % 5];
                let order = i % 53 + if i % 61 == 0 { 3 } else { 1 };
                let bits = (i as u32).wrapping_mul(0x7fff0001);
                let tag = [16, 2, 4, 16, u32::MAX][i % 5];
                if i % 22 == 0 { text.extend([b' '; 82]); }
                write!(text, "[{order},{},{actor},\"{name}\",[{tag},{bits}],[16,{}]],",
                    7 * i, bits.wrapping_add(0x80000000))?;
            }
            let ordinary = writes::encode(&text).context("Missing test writes")?;
            let packed = writes::repack(&ordinary)?.context("Missing packed test writes")?;
            let mut src = packed.as_slice();
            assert_eq!(number(&mut src)?, 0);
            assert_eq!(number(&mut src)?, text.len());
            for col in &mut columns[14..=22] { append(col, part(&mut src)?); }
            append(&mut columns[38], &[1, 1]);
            append(&mut columns[39], &[2, 4]);
        }
        Ok(columns)
    }

    #[test]
    fn interleaved_actors_collisions_and_unusual_values_round_trip() -> Result<()> {
        let original = example()?;
        let mut columns = original.clone();
        attributes::transform(&mut columns, false)?;
        let prior = columns.clone();
        transform(&mut columns, false)?;
        assert!(columns[14].len() < prior[14].len());
        assert_eq!(columns[22], prior[22]);
        assert_eq!(columns[39], prior[39]);
        transform(&mut columns, true)?;
        assert_eq!(columns, prior);
        attributes::transform(&mut columns, true)?;
        assert_eq!(columns, original);
        Ok(())
    }

    #[test]
    fn truncated_columns_leave_all_inputs_unchanged() -> Result<()> {
        let mut columns = example()?;
        attributes::transform(&mut columns, false)?;
        for inverse in [false, true] {
            if inverse { transform(&mut columns, false)?; }
            for index in INPUT {
                let mut broken = columns.clone();
                broken[index].pop();
                let copy = broken.clone();
                assert!(transform(&mut broken, inverse).is_err());
                assert_eq!(broken, copy);
            }
        }
        columns[14] = vec![1, 127];
        assert!(transform(&mut columns, true).is_err());
        assert!(transform(&mut [], true).is_err());
        Ok(())
    }
}
