//! Independent 1 MiB frames for Compact copy, selections and playback copies.
//! Only the producer writes the container, always in submission order.
use crate::container::{MAX_FRAME, Writer};
use anyhow::{Context, Result};
use std::{
    collections::VecDeque,
    io::{self, Write},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread::{self, JoinHandle},
};

const LEVEL: i32 = 6;
const MAX_WORKERS: usize = 3;

struct Buffers {
    raw: Vec<u8>,
    packed: Vec<u8>,
}

// A worker has exactly one outstanding frame. Its reply always fits, even
// when a read or write failed and the caller is dropping the entire queue.
struct Worker {
    send: Option<SyncSender<Buffers>>,
    ready: Receiver<io::Result<Buffers>>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn start(level: i32) -> Result<Self> {
        let (send, requests) = sync_channel::<Buffers>(1);
        let (replies, ready) = sync_channel(1);
        let mut encoder = zstd::bulk::Compressor::new(level)?;
        let thread = thread::Builder::new()
            .name("frame-compressor".into())
            .spawn(move || {
                for mut buffers in requests {
                    buffers.packed.clear();
                    let result = encoder
                        .compress_to_buffer(&buffers.raw, &mut buffers.packed)
                        .map(|_| buffers);
                    if replies.send(result).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self { send: Some(send), ready, thread: Some(thread) })
    }

    fn write(&self, out: &mut Writer<impl Write>, stream: u32) -> Result<Buffers> {
        let buffers = self.ready.recv().context("Frame compressor stopped")??;
        out.write_compressed(stream, &buffers.raw, &buffers.packed)?;
        Ok(buffers)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Closing the request channel lets an idle worker exit. A worker
        // still encoding can return its one reply and then exit as well.
        drop(self.send.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(crate) struct Blocks<'a, W: Write> {
    out: &'a mut Writer<W>,
    stream: u32,
    level: i32,
    buf: Vec<u8>,
    limit: Option<usize>,
    pending: VecDeque<Worker>,
}

impl<'a, W: Write> Blocks<'a, W> {
    pub(crate) fn new(out: &'a mut Writer<W>, stream: u32) -> Self {
        Self::with_level(out, stream, LEVEL)
    }

    pub(crate) fn with_level(out: &'a mut Writer<W>, stream: u32, level: i32) -> Self {
        Self {
            out,
            stream,
            level,
            buf: Vec::with_capacity(MAX_FRAME),
            limit: None,
            pending: VecDeque::new(),
        }
    }

    pub(crate) fn append(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let n = data.len().min(MAX_FRAME - self.buf.len());
            self.buf.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.buf.len() == MAX_FRAME {
                self.full()?;
            }
        }
        Ok(())
    }

    fn full(&mut self) -> Result<()> {
        // Reserve a core for the reader. Small selections never start a
        // worker, and a short stream never starts more workers than frames.
        let limit = *self.limit.get_or_insert_with(|| {
            thread::available_parallelism().map_or(1, usize::from)
                .saturating_sub(1).min(MAX_WORKERS)
        });
        if limit == 0 {
            return self.flush();
        }
        let (worker, mut buffers) = if self.pending.len() == limit {
            let worker = self.pending.pop_front().unwrap();
            let buffers = worker.write(self.out, self.stream)?;
            (worker, buffers)
        } else {
            (Worker::start(self.level)?, Buffers {
                raw: Vec::with_capacity(MAX_FRAME),
                packed: Vec::with_capacity(zstd::zstd_safe::compress_bound(MAX_FRAME)),
            })
        };
        buffers.raw.clear();
        std::mem::swap(&mut self.buf, &mut buffers.raw);
        worker.send.as_ref().unwrap().send(buffers)
            .map_err(|_| anyhow::anyhow!("Frame compressor stopped"))?;
        self.pending.push_back(worker);
        Ok(())
    }

    pub(crate) fn flush(&mut self) -> Result<()> {
        while let Some(worker) = self.pending.pop_front() {
            worker.write(self.out, self.stream)?;
        }
        if !self.buf.is_empty() {
            self.out.frame_at_level(self.stream, &self.buf, self.level)?;
            self.buf.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_output_matches_sequential_frames_including_the_tail() -> Result<()> {
        // Different speeds per frame exercise both ordering and raw fallback.
        let mut bytes = vec![0u8; 7 * MAX_FRAME + 113];
        let mut state = 0x1234_5678u32;
        for (i, frame) in bytes.chunks_mut(MAX_FRAME).enumerate() {
            frame.fill(i as u8);
            if i == 2 || i == 5 {
                for byte in frame {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    *byte = state as u8;
                }
            }
        }
        let mut original = Writer::with_assets(Vec::new())?;
        for frame in bytes.chunks(MAX_FRAME) {
            original.frame_at_level(3, frame, 6)?;
        }
        let expected = original.finish()?;
        for limit in [0, 1, MAX_WORKERS] {
            let mut writer = Writer::with_assets(Vec::new())?;
            {
                let mut dest = Blocks::new(&mut writer, 3);
                dest.limit = Some(limit);
                for chunk in bytes.chunks(131_071) {
                    dest.append(chunk)?;
                    assert!(dest.pending.len() <= limit);
                }
                assert_eq!(dest.pending.len(), limit);
                dest.flush()?;
                assert!(dest.pending.is_empty());
                dest.flush()?;
            }
            assert!(writer.finish()? == expected, "Mismatch with {limit} workers");
        }
        Ok(())
    }

    #[test]
    fn partial_frames_do_not_start_workers_or_cross_explicit_flushes() -> Result<()> {
        let mut writer = Writer::new(Vec::new())?;
        let mut original = Writer::new(Vec::new())?;
        {
            let mut dest = Blocks::new(&mut writer, 1);
            for bytes in [b"one", b"two"] {
                dest.append(bytes)?;
                dest.flush()?;
                assert!(dest.limit.is_none());
                original.frame_at_level(1, bytes, 6)?;
            }
        }
        assert_eq!(writer.finish()?, original.finish()?);
        Ok(())
    }

    #[test]
    fn write_failures_reach_the_caller_during_dispatch_and_flush() -> Result<()> {
        // Leave exactly enough room for the container header, then fail
        // with a real I/O error while a second worker still has work.
        let frame = vec![7; MAX_FRAME];
        for on_flush in [false, true] {
            let mut header = [0u8; 16];
            let mut writer = Writer::new(&mut header[..])?;
            let mut dest = Blocks::new(&mut writer, 2);
            dest.limit = Some(2);
            dest.append(&frame)?;
            dest.append(&frame)?;
            let err = if on_flush { dest.flush() } else { dest.append(&frame) }.unwrap_err();
            assert_eq!(err.downcast_ref::<io::Error>().unwrap().kind(), io::ErrorKind::WriteZero);
        }
        Ok(())
    }
}
