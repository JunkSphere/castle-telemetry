//! Bounded ordered pipeline. Only independent decode / raster work runs in
//! workers. The caller owns all session state, packing and output, in order.
use anyhow::{Context, Result};
use std::{sync::mpsc, thread};
pub(super) fn workers() -> usize {
    thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(1)
        .clamp(1, 6)
}
pub(super) fn ordered<A: Send, B: Send>(
    count: usize,
    mut read: impl FnMut(usize) -> Result<A>,
    map: impl Fn(A) -> Result<B> + Sync,
    mut merge: impl FnMut(B) -> Result<()>,
) -> Result<()> {
    let n = workers().min(count);
    if n < 2 || count < 8 {
        for i in 0..count {
            merge(map(read(i)?)?)?;
        }
        return Ok(());
    }
    thread::scope(|scope| {
        let mut lanes = Vec::new();
        for _ in 0..n {
            let (tx, rx) = mpsc::channel::<A>();
            let (out, done) = mpsc::channel();
            let op = &map;
            thread::Builder::new()
                .name("artwork".into())
                .spawn_scoped(scope, move || {
                    for item in rx {
                        if out.send(op(item)).is_err() {
                            break;
                        }
                    }
                })?;
            lanes.push((tx, done));
        }
        // At most two outstanding jobs per lane. On error, dropping the
        // channels releases all workers, including a slow first lane.
        for i in 0..count + 2 * n {
            let (tx, rx) = &lanes[i % n];
            if i >= 2 * n {
                merge(rx.recv().context("Artwork worker stopped")??)?;
            }
            if i < count {
                tx.send(read(i)?)
                    .map_err(|_| anyhow::anyhow!("Artwork worker stopped"))?;
            }
        }
        Ok(())
    })
}
#[cfg(test)]
#[test]
fn ordered_error_and_completion() {
    let mut order = Vec::new();
    ordered(
        333,
        Ok,
        |x| Ok(x * 2),
        |x| {
            order.push(x);
            Ok(())
        },
    )
    .unwrap();
    assert!(order.into_iter().eq((0..333).map(|i| i * 2)));
    assert!(
        ordered(
            333,
            Ok,
            |x| {
                anyhow::ensure!(x != 4, "bad job");
                Ok(x)
            },
            |_| Ok(())
        )
        .is_err()
    );
    assert!(ordered(333, Ok, Ok, |_| anyhow::bail!("early stop")).is_err());
}
