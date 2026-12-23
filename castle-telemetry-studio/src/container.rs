//! CCTLOG01 is a lossless, interleaved pair of independently compressed streams.
pub mod compression;
mod delta;
mod fields;
mod timing;
mod range;
mod qpc;
mod entity;
mod writes;
mod rng_columns;
mod motion;
mod ancestry;
pub(crate) mod group;
mod predict;
mod scene;
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::VecDeque,
    fs::{File, OpenOptions},
    io::{self, BufWriter},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{Arc, atomic::{AtomicU8, Ordering}},
};
pub const CHUNK: usize = 256 * 1024;
pub const MAX_FRAME: usize = 1024 * 1024;
// Codecs 3 through 6 can group several pages. Never raise the limits for a single record,
// an ordinary frame, an on-disk payload or a caller's logical range read.
pub(crate) const COMPRESSED_BLOCK: usize = 8 * MAX_FRAME;
// The byte budget alone permits millions of tiny entries and long LRU scans.
const MAX_CACHED_FRAMES: usize = 256;
pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}
pub fn u32le(b: &[u8], n: usize) -> u32 {
    u32::from_le_bytes(b[n..n + 4].try_into().unwrap())
}
pub fn u64le(b: &[u8], n: usize) -> u64 {
    u64::from_le_bytes(b[n..n + 8].try_into().unwrap())
}
#[derive(Clone, Debug)]
pub struct Frame {
    pub offset: u64,
    pub logical: u64,
    pub raw: usize,
    stored: usize,
    codec: u32,
    crc: u32,
}
/// Each tab has a single reader. Open, playback extraction and cache operations are
/// cancellable. Ending a job and accepting Cancel are mutually exclusive.
#[derive(Clone, Default)]
pub struct LoadControl {
    state: Arc<AtomicU8>,
    #[cfg(windows)]
    stop: Option<Arc<std::os::windows::io::OwnedHandle>>,
}
impl LoadControl {
    const IDLE: u8 = 0;
    const RUNNING: u8 = 1;
    const CANCELLED: u8 = 2;

    /// Only the optional cache-on-exit job listens for an updater request.
    #[cfg(windows)]
    pub fn with_stop_event(stop: std::os::windows::io::OwnedHandle) -> Self {
        Self { stop: Some(Arc::new(stop)), ..Self::default() }
    }
    pub fn begin(&self) -> bool {
        self.state.compare_exchange(Self::IDLE, Self::RUNNING, Ordering::AcqRel, Ordering::Acquire).is_ok()
    }
    pub fn cancel(&self) -> bool {
        self.state.compare_exchange(Self::RUNNING, Self::CANCELLED, Ordering::AcqRel, Ordering::Acquire).is_ok()
    }
    pub fn active(&self) -> bool {
        self.state.load(Ordering::Acquire) != Self::IDLE
    }
    pub fn cancelled(&self) -> bool {
        #[cfg(windows)]
        if let Some(stop) = &self.stop {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject};
            // The shared handle stays open for the lifetime of every reader.
            if unsafe { WaitForSingleObject(stop.as_raw_handle(), 0) } != WAIT_TIMEOUT {
                return true;
            }
        }
        self.state.load(Ordering::Acquire) == Self::CANCELLED
    }
    /// Called on the reader before committing any session or artwork changes.
    pub fn finish(&self) -> bool {
        self.state.swap(Self::IDLE, Ordering::AcqRel) != Self::CANCELLED
    }
    pub fn check(&self) -> Result<()> {
        ensure!(!self.cancelled(), "Loading cancelled");
        Ok(())
    }
}

pub(crate) fn copy_for_load(
    input: &mut impl Read, output: &mut impl Write, bytes: u64, load: &LoadControl,
) -> Result<()> {
    let mut remaining = bytes;
    let mut buffer = vec![0; 64 * 1024];
    while remaining > 0 {
        load.check()?;
        let size = remaining.min(buffer.len() as u64) as usize;
        input.read_exact(&mut buffer[..size])?;
        output.write_all(&buffer[..size])?;
        remaining -= size as u64;
    }
    Ok(())
}

pub struct Container {
    pub load: LoadControl,
    source: Box<dyn ReadSeek>,
    pub frames: Vec<Frame>,
    streams: [Vec<usize>; 3],
    pub lengths: [u64; 3],
    // Positions in each stream's frame list, independent of LRU eviction.
    last_positions: [usize; 3],
    cache: VecDeque<(usize, Vec<u8>)>,
    group: Option<group::Cache>,
    dense: Option<group::dense::Window>,
    rng_group: Option<group::dense::RngCache>,
    metadata: VecDeque<(u64, Vec<u8>)>,
    metadata_bytes: usize,
    cache_bytes: usize,
    cache_limit: usize,
    pub warnings: Vec<String>,
    pub clean: bool,
}
// Split gameplay records identically when indexing a Log and when checking
// a newly written stream. Record boundaries are independent of frame edges.
#[derive(Default)]
struct GameplayLines {
    pending: Vec<u8>,
    logical: u64,
}

impl GameplayLines {
    fn push(&mut self, data: &[u8], mut visit: impl FnMut(u64, &[u8]) -> Result<()>) -> Result<()> {
        let mut start = 0;
        for end in memchr::memchr_iter(b'\n', data) {
            let segment = &data[start..=end];
            let size = self.pending.len() + segment.len();
            ensure!(size <= MAX_FRAME, "JSON record exceeds 1 MiB limit");
            if self.pending.is_empty() {
                if size > 1 {
                    visit(self.logical, segment)?;
                }
            } else {
                self.pending.extend_from_slice(segment);
                visit(self.logical, &self.pending)?;
                self.pending.clear();
            }
            self.logical += size as u64;
            start = end + 1;
        }
        ensure!(
            self.pending.len() + data.len() - start <= MAX_FRAME,
            "JSON record exceeds 1 MiB limit"
        );
        self.pending.extend_from_slice(&data[start..]);
        Ok(())
    }
}

impl Container {
    /// Hash the joined, compressed bytes through the open handle. This also
    /// covers split recordings and avoids reopening a potentially renamed log.
    pub(crate) fn recording_sha256(&mut self) -> Result<[u8; 32]> {
        use sha2::{Digest, Sha256};
        ensure!(self.clean && self.lengths[2] == 0, "Expected a complete raw recording");
        let mut left = self.recording_size().context("Invalid recording length")?;
        let mut hash = Sha256::new();
        let mut block = vec![0; CHUNK];
        self.source.rewind()?;
        while left > 0 {
            self.load.check()?;
            let n = left.min(CHUNK as u64) as usize;
            self.source.read_exact(&mut block[..n])?;
            hash.update(&block[..n]);
            left -= n as u64;
        }
        Ok(hash.finalize().into())
    }
    /// Both the recorder and Studio put artwork after gameplay and RNG.
    /// Never truncate an unusual file with art interleaved between records.
    pub(crate) fn recording_size(&self) -> Option<u64> {
        let count = self.streams[0].len() + self.streams[1].len();
        if self.streams[2].first().is_some_and(|&at| at != count) {
            return None;
        }
        Some(
            48 + self.frames[..count]
                .iter()
                .map(|f| 32 + f.stored as u64)
                .sum::<u64>(),
        )
    }
    pub(crate) fn source_len(&mut self) -> Result<u64> {
        let pos = self.source.stream_position()?;
        let length = self.source.seek(SeekFrom::End(0))?;
        self.source.seek(SeekFrom::Start(pos))?;
        Ok(length)
    }
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_load(path, &LoadControl::default())
    }
    pub fn open_with_load(path: &Path, load: &LoadControl) -> Result<Self> {
        load.check()?;
        Self::scan(crate::parts::open_for_load(path, load)?, false, load.clone())
    }
    pub fn from_source(source: Box<dyn ReadSeek>) -> Result<Self> {
        Self::from_source_with_load(source, LoadControl::default())
    }
    pub(crate) fn from_source_with_load(source: Box<dyn ReadSeek>, load: LoadControl) -> Result<Self> {
        load.check()?;
        Self::scan(source, false, load)
    }
    /// Recovery alone is allowed to use the verified prefix after damage.
    pub(crate) fn verified_prefix(path: &Path) -> Result<Self> {
        Self::scan(crate::parts::open_source(path)?, true, LoadControl::default())
    }
    fn scan(mut source: Box<dyn ReadSeek>, salvage: bool, load: LoadControl) -> Result<Self> {
        let size = source.seek(SeekFrom::End(0))?;
        source.seek(SeekFrom::Start(0))?;
        let mut h = [0u8; 16];
        source
            .read_exact(&mut h)
            .context("Missing CCTLOG01 header")?;
        let version = u32le(&h, 8);
        ensure!(
            ((&h[..8] == b"CCTLOG01" && version == 1) || (&h[..8] == b"CCTLOG02" && version == 2))
                && u32le(&h, 12) == 16,
            "Unsupported telemetry container"
        );
        let mut this = Self {
            load,
            source,
            frames: vec![],
            streams: [vec![], vec![], vec![]],
            lengths: [0; 3],
            last_positions: [0; 3],
            cache: VecDeque::new(),
            group: None,
            dense: None,
            rng_group: None,
            metadata: VecDeque::new(),
            metadata_bytes: 0,
            cache_bytes: 0,
            cache_limit: 8 * MAX_FRAME,
            warnings: vec![],
            clean: false,
        };
        let mut offset = 16;
        let mut seq = 1;
        let headers: Result<()> = (|| {
            while offset < size {
                this.load.check()?;
                if size - offset < 32 {
                    this.warnings
                        .push("Partial final frame header discarded".into());
                    break;
                }
                this.source.seek(SeekFrom::Start(offset))?;
                let mut b = [0u8; 32];
                this.source.read_exact(&mut b)?;
                let stream = u32le(&b, 0);
                let codec = u32le(&b, 4);
                let raw = u32le(&b, 8) as usize;
                let stored = u32le(&b, 12) as usize;
                ensure!(
                    u64le(&b, 16) == seq && u32le(&b, 28) == 0,
                    "Invalid frame sequence/reserved field at byte {offset}"
                );
                seq += 1;
                if stream == 0 {
                    ensure!(
                        codec == 0
                            && raw == 0
                            && stored == 0
                            && u32le(&b, 24) == 0
                            && offset + 32 == size,
                        "Invalid end frame or trailing bytes"
                    );
                    this.clean = true;
                    break;
                }
                ensure!(
                    (1..=if version == 2 { 3 } else { 2 }).contains(&stream)
                        && (codec <= 1 || (matches!(codec, 2..=6 | 8) && stream == 1)
                            || (matches!(codec, 7 | 9) && stream == 2))
                        && raw > 0
                        && raw <= (if matches!(codec, 3..=6 | 8) { COMPRESSED_BLOCK } else { MAX_FRAME })
                        && stored >= (match codec { 5 | 6 => 3, 8 | 9 => 5, _ => 1 })
                        && stored <= MAX_FRAME + 65536,
                    "Invalid or oversized frame at byte {offset}"
                );
                ensure!(codec != 0 || raw == stored, "Raw frame length mismatch");
                if offset + 32 + stored as u64 > size {
                    this.warnings
                        .push("Partial final frame payload discarded".into());
                    break;
                }
                if raw > MAX_FRAME {
                    // Keep adjacent blocks and RNG hot when a tick crosses a boundary.
                    this.cache_limit = 3 * COMPRESSED_BLOCK;
                }
                let s = (stream - 1) as usize;
                this.frames
                    .try_reserve(1)
                    .context("Insufficient memory for frame index")?;
                this.streams[s]
                    .try_reserve(1)
                    .context("Insufficient memory for stream index")?;
                this.streams[s].push(this.frames.len());
                this.frames.push(Frame {
                    offset: offset + 32,
                    logical: this.lengths[s],
                    raw,
                    stored,
                    codec,
                    crc: u32le(&b, 24),
                });
                this.lengths[s] += raw as u64;
                offset += 32 + stored as u64;
            }
            Ok(())
        })();
        if salvage {
            if let Err(e) = headers {
                this.warnings
                    .push(format!("Invalid header at byte {offset} • {e}"))
            }
            for id in 0..this.frames.len() {
                if let Err(e) = this.frame(id) {
                    this.warnings.push(format!(
                        "Invalid block at byte {} • {e}",
                        this.frames[id].offset - 32
                    ));
                    this.clean = false;
                    this.frames.truncate(id);
                    for (i, seq) in this.streams.iter_mut().enumerate() {
                        seq.truncate(seq.partition_point(|&x| x < id));
                        this.lengths[i] = seq
                            .last()
                            .map_or(0, |&j| this.frames[j].logical + this.frames[j].raw as u64);
                    }
                    break;
                }
            }
        } else {
            headers?
        }
        if !this.clean {
            this.warnings
                .push("Container has no clean end marker; buffered tail may be missing".into());
        }
        Ok(this)
    }
    pub(crate) fn packet(&mut self, id: usize) -> Result<Packet> {
        self.load.check()?;
        if matches!(self.frames[id].codec, 5 | 6 | 8) {
            return group::packet(self, id);
        }
        if self.frames[id].codec == 9 { return group::dense::rng_packet(self, id); }
        let f = &self.frames[id];
        self.source.seek(SeekFrom::Start(f.offset))?;
        let mut packed = vec![0; f.stored];
        self.source.read_exact(&mut packed)?;
        Ok(Packet {
            frame: f.clone(),
            packed,
        })
    }
    pub(crate) fn stream_frames(&self, index: usize) -> &[usize] {
        &self.streams[index]
    }
    fn frame(&mut self, id: usize) -> Result<&[u8]> {
        // Adjacent ticks generally share the most recent gameplay and RNG frames.
        if let Some(i) = self.cache.iter().rposition(|(k, _)| *k == id) {
            if i + 1 != self.cache.len() {
                let entry = self.cache.remove(i).unwrap();
                self.cache.push_back(entry);
            }
        } else {
            let data = self.packet(id)?.decode()?;
            while self.cache.len() >= MAX_CACHED_FRAMES || self.cache_bytes + data.len() > self.cache_limit {
                let Some((_, old)) = self.cache.pop_front() else { break };
                self.cache_bytes -= old.len();
            }
            self.cache_bytes += data.len();
            self.cache.push_back((id, data));
        }
        Ok(&self.cache.back().unwrap().1)
    }
    // Actor appearance, equipment and player names can be many minutes
    // older than the tick on screen. Keep just the requested rows so that
    // following a character does not repeatedly unpack a distant group.
    pub(crate) fn metadata(&mut self, offset: u64, len: usize) -> Result<&[u8]> {
        self.load.check()?;
        if let Some(i) = self.metadata.iter().position(|(pos, row)| *pos == offset && row.len() == len) {
            let entry = self.metadata.remove(i).context("Missing cached metadata")?;
            self.metadata.push_front(entry);
        } else {
            let bytes = self.read_stream(0, offset, len)?;
            while self.metadata.len() >= 256 || self.metadata_bytes + bytes.len() > 4 * MAX_FRAME {
                let Some((_, old)) = self.metadata.pop_back() else { break };
                self.metadata_bytes -= old.len();
            }
            self.metadata_bytes += bytes.len();
            self.metadata.push_front((offset, bytes));
        }
        Ok(&self.metadata[0].1)
    }

    pub fn read_stream(&mut self, stream: usize, offset: u64, len: usize) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.append_stream(stream, offset, len, &mut out)?;
        Ok(out)
    }
    fn stream_position(&self, stream: usize, offset: u64) -> Result<usize> {
        let ids = &self.streams[stream];
        let last = self.last_positions[stream];
        for pos in [last, last + 1] {
            if let Some(&id) = ids.get(pos) {
                let frame = &self.frames[id];
                if offset >= frame.logical && offset - frame.logical < frame.raw as u64 {
                    return Ok(pos);
                }
            }
        }
        ids.partition_point(|&id| self.frames[id].logical <= offset)
            .checked_sub(1)
            .context("Missing stream frame")
    }
    pub(crate) fn append_stream(
        &mut self,
        stream: usize,
        offset: u64,
        len: usize,
        out: &mut Vec<u8>,
    ) -> Result<()> {
        ensure!(
            stream < 3
                && len <= MAX_FRAME
                && offset
                    .checked_add(len as u64)
                    .is_some_and(|end| end <= self.lengths[stream]),
            "Logical stream read out of range"
        );
        if len == 0 { return Ok(()); }
        out.try_reserve(len)
            .context("Unable to allocate stream range")?;
        let end = out.len() + len;
        let mut pos = self.stream_position(stream, offset)?;
        let mut start = (offset - self.frames[self.streams[stream][pos]].logical) as usize;
        while out.len() < end {
            let id = self.streams[stream][pos];
            self.last_positions[stream] = pos;
            let data = self.frame(id)?;
            let n = (end - out.len()).min(data.len() - start);
            ensure!(n > 0, "Empty stream segment");
            out.extend_from_slice(&data[start..start + n]);
            pos += 1;
            start = 0;
        }
        Ok(())
    }
    pub fn visit_json(
        &mut self,
        mut visit: impl FnMut(u64, u32, serde_json::Value) -> Result<()>,
    ) -> Result<()> {
        self.visit_lines(|logical, bytes| {
            let value = serde_json::from_slice(bytes)
                .with_context(|| format!("Invalid JSON at logical byte {logical}"))?;
            visit(logical, bytes.len() as u32, value)
        })
    }
    pub(crate) fn visit_lines(
        &mut self,
        mut visit: impl FnMut(u64, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let mut lines = GameplayLines::default();
        for pos in 0..self.streams[0].len() {
            let id = self.streams[0][pos];
            let data = self.frame(id)?;
            lines.push(data, &mut visit)?;
        }
        if !lines.pending.is_empty() {
            self.warnings
                .push("Incomplete final JSON record discarded".into());
        }
        Ok(())
    }
    pub fn extract(&mut self, stream: usize, output: &Path) -> Result<()> {
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output)?;
        for pos in 0..self.streams[stream].len() {
            let id = self.streams[stream][pos];
            out.write_all(self.frame(id)?)?;
        }
        out.flush()?;
        Ok(())
    }
}
pub struct Writer<W: Write> {
    output: W,
    seq: u64,
    max_stream: u32,
}
impl<W: Write> Writer<W> {
    pub fn new(mut output: W) -> Result<Self> {
        output.write_all(b"CCTLOG01\x01\0\0\0\x10\0\0\0")?;
        Ok(Self {
            output,
            seq: 0,
            max_stream: 2,
        })
    }
    pub fn with_assets(mut output: W) -> Result<Self> {
        output.write_all(b"CCTLOG02\x02\0\0\0\x10\0\0\0")?;
        Ok(Self {
            output,
            seq: 0,
            max_stream: 3,
        })
    }
    /// Preserve already-compressed gameplay and RNG frames byte-for-byte.
    /// Only the outer header, asset stream and final end frame are new.
    pub(crate) fn copy_recording(&mut self, input: &mut Container) -> Result<()> {
        ensure!(self.seq == 0 && input.clean, "Expected a closed recording");
        let len = input.recording_size().context("Artwork is interleaved")? - 48;
        input.source.seek(SeekFrom::Start(16))?;
        copy_for_load(&mut input.source, &mut self.output, len, &input.load)?;
        self.seq = (input.streams[0].len() + input.streams[1].len()) as u64;
        Ok(())
    }
    pub fn frame(&mut self, stream: u32, raw: &[u8]) -> Result<()> {
        self.frame_at_level(stream, raw, 1)
    }
    /// Export one gameplay frame in Demo mode. Prefer the normal encoding
    /// on ties and keep the original bytes for both length and checksum.
    pub fn demo_frame(&mut self, raw: &[u8]) -> Result<()> {
        ensure!(!raw.is_empty() && raw.len() <= MAX_FRAME, "Invalid Demo frame");
        let packed = zstd::bulk::compress(raw, 2)?;
        let (codec, best) = if packed.len() < raw.len() {
            (1, packed.as_slice())
        } else {
            (0, raw)
        };
        if let Some(spans) = predict::encode(raw)
            && let Ok(smaller) = zstd::bulk::compress(&spans, 2)
            && smaller.len() < best.len()
        {
            return self.emit(1, 2, raw, &smaller);
        }
        self.emit(1, codec, raw, best)
    }

    fn check_frame(&self, stream: u32, raw: &[u8]) -> Result<()> {
        ensure!(
            (1..=self.max_stream).contains(&stream) && !raw.is_empty() && raw.len() <= MAX_FRAME,
            "Invalid writer frame"
        );
        Ok(())
    }
    pub(crate) fn frame_at_level(&mut self, stream: u32, raw: &[u8], level: i32) -> Result<()> {
        self.check_frame(stream, raw)?;
        let packed = zstd::bulk::compress(raw, level)?;
        self.write_compressed(stream, raw, &packed)
    }
    /// Accept the Zstandard output for this exact frame from a compression worker.
    pub(crate) fn write_compressed(&mut self, stream: u32, raw: &[u8], packed: &[u8]) -> Result<()> {
        self.check_frame(stream, raw)?;
        ensure!(!packed.is_empty(), "Empty compressed frame");
        let codec = u32::from(packed.len() < raw.len());
        let data = if codec == 1 { packed } else { raw };
        self.emit(stream, codec, raw, data)
    }
    fn emit(&mut self, stream: u32, codec: u32, raw: &[u8], data: &[u8]) -> Result<()> {
        self.seq += 1;
        let mut h = Vec::with_capacity(32);
        for n in [stream, codec, raw.len() as u32, data.len() as u32] {
            h.extend(n.to_le_bytes());
        }
        h.extend(self.seq.to_le_bytes());
        h.extend(crc32fast::hash(raw).to_le_bytes());
        h.extend(0u32.to_le_bytes());
        self.output.write_all(&h)?;
        self.output.write_all(data)?;
        Ok(())
    }
    pub fn stream(&mut self, stream: u32, input: impl Read) -> Result<()> {
        self.stream_for_load(stream, input, &LoadControl::default())
    }
    fn stream_for_load(&mut self, stream: u32, mut input: impl Read, load: &LoadControl) -> Result<()> {
        let mut b = vec![0; CHUNK];
        loop {
            load.check()?;
            let mut n = 0;
            while n < b.len() {
                let x = input.read(&mut b[n..])?;
                if x == 0 {
                    break;
                }
                n += x;
            }
            if n == 0 {
                break;
            }
            self.frame(stream, &b[..n])?;
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<W> {
        let mut h = [0; 32];
        h[16..24].copy_from_slice(&(self.seq + 1).to_le_bytes());
        self.output.write_all(&h)?;
        self.output.flush()?;
        Ok(self.output)
    }
}
pub fn convert(json: &Path, rng: Option<&Path>, output: &Path) -> Result<()> {
    convert_for_load(json, rng, output, &LoadControl::default())
}
pub fn convert_for_load(json: &Path, rng: Option<&Path>, output: &Path, load: &LoadControl) -> Result<()> {
    // Check pairing before creating any output. We never silently combine unrelated sessions.
    let mut line = String::new();
    {
        use std::io::BufRead;
        std::io::BufReader::new(File::open(json)?)
            .take(MAX_FRAME as u64 + 1)
            .read_line(&mut line)?;
        ensure!(
            line.len() <= MAX_FRAME,
            "Legacy session header exceeds 1 MiB"
        );
    }
    let session: serde_json::Value = serde_json::from_str(&line)?;
    ensure!(
        session["event"] == "session",
        "Expected a session JSONL file"
    );
    if let Some(path) = rng {
        let mut h = [0; 64];
        File::open(path)?.read_exact(&mut h)?;
        ensure!(
            &h[..8] == b"CCTRNG01" && u32le(&h, 8) == 1 && u32le(&h, 12) == 128,
            "Unsupported RNG sidecar"
        );
        ensure!(
            session["pid"].as_u64() == Some(u32le(&h, 24) as u64)
                && session["qpc_frequency"].as_u64() == Some(u64le(&h, 16)),
            "JSON/RNG session identity mismatch"
        );
        if let Some(expected) = session["expected_exe_sha256"].as_str() {
            ensure!(
                expected == hex(&h[32..64]),
                "JSON/RNG executable identity mismatch"
            );
        }
    }
    let output_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .context("Output already exists or cannot be created")?;
    let result = (|| {
        let mut w = Writer::new(std::io::BufWriter::new(output_file))?;
        w.stream_for_load(1, File::open(json)?, load)?;
        if let Some(p) = rng {
            w.stream_for_load(2, File::open(p)?, load)?;
        }
        w.finish()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
}
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|v| format!("{v:02x}")).collect()
}
pub fn sniff(path: &Path) -> Result<[u8; 8]> {
    let mut b = [0; 8];
    File::open(path)?.read_exact(&mut b)?;
    Ok(b)
}
pub fn require_cct(path: &Path) -> Result<()> {
    if !matches!(&sniff(path)?, b"CCTLOG01" | b"CCTLOG02") {
        bail!("Splitting supports .cctlog and .cctdemo. Convert legacy JSONL and RNG first.");
    }
    Ok(())
}

#[test]
fn replacing_art_preserves_packed_records_and_sequences() {
    use std::io::Cursor;
    let mut input = Writer::with_assets(Vec::new()).unwrap();
    input.frame_at_level(1, &vec![b'a'; 8192], 9).unwrap();
    input.frame(2, b"rng").unwrap();
    input.frame(1, b"tail").unwrap();
    input.frame(3, b"old").unwrap();
    input.frame(3, b"art").unwrap();
    let src = input.finish().unwrap();
    let mut c = Container::from_source(Box::new(Cursor::new(src.clone()))).unwrap();
    let end = c.recording_size().unwrap() as usize - 32;
    let mut output = Writer::with_assets(Vec::new()).unwrap();
    output.copy_recording(&mut c).unwrap();
    output.frame(3, b"new").unwrap();
    let dst = output.finish().unwrap();
    assert_eq!(src[..end], dst[..end]);
    let mut test = Container::from_source(Box::new(Cursor::new(dst))).unwrap();
    assert!(test.clean);
    assert_eq!(test.read_stream(2, 0, 3).unwrap(), b"new");
    let mut input = Writer::with_assets(Vec::new()).unwrap();
    input.frame(1, b"head").unwrap();
    input.frame(3, b"art").unwrap();
    input.frame(2, b"tail").unwrap();
    let unusual = Container::from_source(Box::new(Cursor::new(input.finish().unwrap()))).unwrap();
    assert!(unusual.recording_size().is_none());
}

// Keep the original u32 length for ordinary bundles. JSON permits leading
// whitespace, so both encodings occupy a fixed 12-byte, raw frame which can
// be patched in place after a single streaming serialization. Zero is not
// a valid JSON document length. It introduces an extended u64 byte count.
fn manifest_prefix(len: u64) -> [u8; 12] {
    let mut bytes = [b' '; 12];
    if let Some(small) = len.checked_add(8).and_then(|n| u32::try_from(n).ok()) {
        bytes[..4].copy_from_slice(&small.to_le_bytes());
    } else {
        bytes[..4].fill(0);
        bytes[4..].copy_from_slice(&len.to_le_bytes());
    }
    bytes
}
struct ManifestOutput<'a, W: Write> {
    dest: &'a mut Writer<W>,
    n: u64,
}
impl<W: Write> Write for ManifestOutput<'_, W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let n = data.len().min(MAX_FRAME);
        if n > 0 {
            self.dest.frame(3, &data[..n]).map_err(io::Error::other)?;
            self.n = self
                .n
                .checked_add(n as u64)
                .ok_or_else(|| io::Error::other("Manifest length overflow"))?;
        }
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl<W: Write + Seek> Writer<W> {
    pub(crate) fn manifest(&mut self, m: &crate::assets::Manifest) -> Result<u64> {
        ensure!(self.max_stream == 3, "Expected an artwork stream");
        let pos = self.output.stream_position()?;
        let old_seq = self.seq;
        self.emit(3, 0, &[0; 12], &[0; 12])?;
        let mut sink = ManifestOutput { dest: self, n: 0 };
        {
            let mut buf = BufWriter::with_capacity(MAX_FRAME, &mut sink);
            serde_json::to_writer(&mut buf, m)?;
            buf.flush()?;
        }
        let n = sink.n;
        let end = self.output.stream_position()?;
        let seq = self.seq;
        self.output.seek(SeekFrom::Start(pos))?;
        self.seq = old_seq;
        let bytes = manifest_prefix(n);
        self.emit(3, 0, &bytes, &bytes)?;
        self.seq = seq;
        self.output.seek(SeekFrom::Start(end))?;
        Ok(n)
    }
}
#[cfg(test)]
#[test]
fn manifest_width_is_lossless() {
    for n in [
        20,
        134217729,
        u32::MAX as u64 - 8,
        u32::MAX as u64 - 7,
        1 << 34,
        u64::MAX,
    ] {
        let bytes = manifest_prefix(n);
        let short = u32le(&bytes, 0);
        if short == 0 {
            assert_eq!(u64le(&bytes, 4), n)
        } else {
            assert_eq!(u64::from(short) - 8, n);
            assert_eq!(&bytes[4..], b"        ");
        }
    }
}

/// Stored data and its bounds-checked header. For grouped codecs, group::packet
/// has already unpacked the shared sections into a private scene block.
#[derive(Clone)]
pub(crate) struct Packet {
    frame: Frame,
    packed: Vec<u8>,
}
impl Packet {
    pub(crate) fn decode(self) -> Result<Vec<u8>> {
        let Self { frame: f, packed } = self;
        let data = if matches!(f.codec, 5 | 6 | 8) {
            scene::decode(&packed, f.raw)
                .with_context(|| format!("Invalid grouped drawings at byte {}", f.offset))?
        } else if f.codec == 0 {
            packed
        } else {
            let bytes = zstd::bulk::decompress(&packed, f.raw).context("Invalid Zstandard frame")?;
            if f.codec == 7 {
                rng_columns::decode(&bytes, f.raw)
                    .with_context(|| format!("Invalid compressed RNG at byte {}", f.offset))?
            } else if f.codec == 4 {
                scene::decode(&bytes, f.raw)
                    .with_context(|| format!("Invalid Demo drawings at byte {}", f.offset))?
            } else if f.codec == 3 {
                delta::decode(&bytes, f.raw)
                    .with_context(|| format!("Invalid compressed recording at byte {}", f.offset))?
            } else if f.codec == 2 {
                decode_prediction(&bytes, f.raw)
                    .with_context(|| format!("Invalid Demo frame at byte {}", f.offset))?
            } else {
                bytes
            }
        };
        ensure!(
            data.len() == f.raw && crc32fast::hash(&data) == f.crc,
            "Frame checksum or decoded length mismatch at byte {}",
            f.offset
        );

        Ok(data)
    }
}

// Codec 2. See the recorder's demo_codec.hpp. Zstandard yields at most raw
// bytes. Commands consume the front and literal runs consume the back. Every
// reference is to complete, previously decoded bytes of this same frame.
fn decode_prediction(mut input: &[u8], raw: usize) -> Result<Vec<u8>> {
    fn varint(input: &mut &[u8]) -> Result<usize> {
        let mut n = 0;
        for shift in [0, 7, 14, 21] {
            let (&byte, rest) = input.split_first().context("Missing Demo command")?;
            *input = rest;
            n |= usize::from(byte & 127) << shift;
            if byte < 128 {
                return Ok(n);
            }
        }
        bail!("Oversized Demo command")
    }

    ensure!(input.len() <= raw && raw <= MAX_FRAME, "Invalid Demo size");
    let mut data = Vec::with_capacity(raw);
    let mut distance = 0usize;
    while !input.is_empty() {
        let command = varint(&mut input)?;
        let count = command >> 2;
        ensure!(count > 0 && count <= raw - data.len(), "Invalid Demo span");
        match command & 3 {
            0 => {
                ensure!(count <= input.len(), "Short Demo literal");
                let (rest, literal) = input.split_at(input.len() - count);
                data.extend_from_slice(literal);
                input = rest;
            }
            kind @ (1 | 2) => {
                if kind == 2 {
                    let delta = varint(&mut input)?;
                    ensure!(delta != 0, "Invalid Demo distance delta");
                    // Odd deltas increase the distance, even ones decrease it.
                    distance = if delta & 1 == 1 {
                        distance + delta.div_ceil(2)
                    } else {
                        distance.checked_sub(delta / 2).context("Invalid Demo distance")?
                    };
                }
                ensure!(count <= distance && distance <= data.len(), "Invalid Demo reference");
                let at = data.len() - distance;
                data.extend_from_within(at..at + count);
            }
            _ => bail!("Unknown Demo command"),
        }
    }
    ensure!(data.len() == raw, "Wrong Demo length");
    Ok(data)
}

#[cfg(test)]
mod demo_tests {
    use super::*;
    use std::io::Cursor;

    const RAW: &[u8] = b"abcdefghijklmnopqrstabcdefghij!!mnopqrstmnopqrstmnopqrst";
    const PREDICTED: &[u8] = b"\x50\x2a\x27\x08\x21\x22\x18\x21!!abcdefghijklmnopqrst";

    #[test]
    fn demo_prediction_matches_recorder() {
        // Captured from demo_codec.hpp. The last record ends mid-line, the
        // tick grows from one digit to two, and the x value shrinks and grows.
        let first = b"{\"event\":\"entity\",\"tick\":9,\"uid\":10,\"x\":-123.5,\"health\":400}\n";
        let raw = [
            first.as_slice(),
            b"{\"event\":\"entity\",\"tick\":10,\"uid\":10,\"x\":8,\"health\":400}\n",
            b"{\"event\":\"entity\",\"tick\":11,\"uid\":10,\"x\":-0.0001,\"health\":400}",
        ].concat();
        let mut expected = b"\xf4\x01\x66\x79\x08\x3a\x01\x04\x3e\x0a\x69\x04\x39\x1c\x3a\x0b-0.00011810".to_vec();
        expected.extend_from_slice(first);
        let spans = predict::encode(&raw).unwrap();
        assert_eq!(spans, expected);
        assert_eq!(decode_prediction(&spans, raw.len()).unwrap(), raw);
    }

    #[test]
    fn demo_export_selects_smallest_and_preserves_binary_data() -> Result<()> {
        let mut gameplay = Vec::new();
        for i in 0..2048u64 {
            writeln!(
                gameplay,
                "{{\"event\":\"entity\",\"seq\":{i},\"qpc\":{},\"tick\":{},\"uid\":{},\"x\":{},\"health\":{}}}",
                987000000001 + i * 1234, i / 10, i % 10, i % 31, i % 10,
            )?;
        }
        let mut writer = Writer::with_assets(Vec::new())?;
        assert!(writer.demo_frame(&[]).is_err());
        assert!(writer.demo_frame(&vec![0; MAX_FRAME + 1]).is_err());
        writer.demo_frame(&gameplay)?;
        writer.frame(2, b"\0\xff")?;
        writer.demo_frame(&[0xff])?;
        writer.demo_frame(&vec![b'x'; MAX_FRAME])?;
        writer.frame(3, b"art")?;
        let mut file = Container::from_source(Box::new(Cursor::new(writer.finish()?)))?;
        assert!(file.clean);
        assert_eq!(file.frames[0].codec, 2);
        assert!(file.frames[0].stored < zstd::bulk::compress(&gameplay, 2)?.len());
        assert_eq!(file.frames[2].codec, 0);
        assert_eq!(file.frames[3].codec, 1);
        assert_eq!(file.frame(0)?, gameplay.as_slice());
        assert_eq!(file.frame(1)?, b"\0\xff");
        assert_eq!(file.frame(2)?, &[0xff]);
        assert_eq!(file.frame(3)?, vec![b'x'; MAX_FRAME]);
        assert_eq!(file.frame(4)?, b"art");
        Ok(())
    }

    #[test]
    fn prediction_bounds_and_distances() {
        assert_eq!(decode_prediction(PREDICTED, RAW.len()).unwrap(), RAW);
        for malformed in [
            &[0][..],                // zero-length span
            &[7],                   // reserved command
            &[5],                   // missing previous distance
            &[6, 1],                // reference before start
            &[6, 2],                // negative distance
            &[6, 0],                // empty delta
            &[8, 0],                // truncated literal
            &[4, 10, 1, b'a'],      // overlapping copy
            &[128],                 // missing varint continuation
            &[128, 128, 128, 128],  // oversized varint
        ] {
            assert!(decode_prediction(malformed, 256).is_err());
        }
        assert!(decode_prediction(PREDICTED, RAW.len() - 1).is_err());
        assert!(decode_prediction(PREDICTED, RAW.len() + 1).is_err());
        assert!(decode_prediction(PREDICTED, MAX_FRAME + 1).is_err());
    }

    #[test]
    fn prediction_recovery_and_stream_restriction() {
        let packed = zstd::bulk::compress(PREDICTED, 2).unwrap();
        let mut writer = Writer::new(Vec::new()).unwrap();
        writer.emit(1, 2, RAW, &packed).unwrap();
        writer.emit(1, 2, RAW, &packed).unwrap();
        let mut bytes = writer.finish().unwrap();
        // Reject prediction for the binary RNG stream, even if the CRC is valid.
        bytes[16] = 2;
        assert!(Container::from_source(Box::new(Cursor::new(bytes.clone()))).is_err());
        bytes[16] = 1;
        bytes[16 + 32 + packed.len() + 24] ^= 1; // corrupt second frame's raw CRC
        let mut reader = Container::from_source(Box::new(Cursor::new(bytes.clone()))).unwrap();
        assert!(reader.frame(1).is_err());
        let mut recovered = Container::scan(
            Box::new(Cursor::new(bytes)),
            true,
            LoadControl::default(),
        ).unwrap();
        assert!(!recovered.clean);
        assert_eq!(recovered.lengths, [RAW.len() as u64, 0, 0]);
        assert_eq!(recovered.frame(0).unwrap(), RAW);
    }

    #[test]
    #[ignore = "Requires CT_DEMO_FIXTURE from castle-telemetry/tests/demo_codec.cpp"]
    fn demo_writer_round_trip() -> Result<()> {
        let path = std::env::var("CT_DEMO_FIXTURE")?;
        let gameplay = std::fs::read(format!("{path}.raw"))?;
        let rng = std::fs::read(format!("{path}.rng"))?;
        let mut clocks = Container::open(Path::new(&format!("{path}.counters")))?;
        assert!(clocks.clean && clocks.frames.len() == 1);
        assert_eq!(clocks.frames[0].codec, 3);
        assert_eq!(clocks.cache_limit, 8 * MAX_FRAME);
        let mut rows = Vec::new();
        for i in 0..6000u64 {
            writeln!(rows, "{{\"event\":\"clock\",\"seq\":{i},\"qpc\":{},\"tick\":{}}}",
                9_870_000_000_000 + 53 * i, i / 5)?;
        }
        let columns = zstd::bulk::decompress(&clocks.packet(0)?.packed, rows.len())?;
        assert_eq!(columns, delta::encode(&rows).unwrap());
        assert_eq!(clocks.frame(0)?, rows.as_slice());
        let mut classic = Container::open(Path::new(&format!("{path}.classic")))?;
        let mut demo = Container::open(Path::new(&format!("{path}.cctlog")))?;
        assert!(classic.clean && demo.clean);
        assert!(classic.frames.iter().all(|f| f.codec <= 1));
        assert!(demo.frames.iter().any(|f| f.codec == 2));
        assert!(demo.frames.iter().any(|f| f.codec == 4));
        assert_eq!(classic.frames.len(), demo.frames.len());
        for (a, b) in classic.frames.iter().zip(&demo.frames) {
            assert_eq!((a.raw, a.crc), (b.raw, b.crc));
            assert!(b.stored <= a.stored);
        }
        // Compare the two encoders before Zstandard: different library
        // versions may encode the same payload differently.
        for id in demo.stream_frames(0).to_vec() {
            let packet = demo.packet(id)?;
            let f = &packet.frame;
            let start = f.logical as usize;
            let raw = &gameplay[start..start + f.raw];
            let expected = match f.codec {
                2 => predict::encode(raw).unwrap(),
                3 | 4 => delta::encode(raw).unwrap(),
                _ => continue,
            };
            let recorder = zstd::bulk::decompress(&packet.packed, f.raw)?;
            let recorder = if f.codec == 4 { scene::expand(&recorder, f.raw)? } else { recorder };
            assert!(expected == recorder, "Demo encoding mismatch in frame {id}");
        }
        let mut art = Writer::with_assets(Vec::new())?;
        art.copy_recording(&mut demo)?;
        art.frame(3, b"art")?;
        let mut bundled = Container::from_source(Box::new(Cursor::new(art.finish()?)))?;
        for file in [&mut classic, &mut demo, &mut bundled] {
            for (stream, raw) in [gameplay.as_slice(), rng.as_slice()].into_iter().enumerate() {
                assert_eq!(file.lengths[stream], raw.len() as u64);
                // Reverse order also checks that no frame relies on its predecessor.
                for id in file.stream_frames(stream).to_vec().into_iter().rev() {
                    let f = &file.frames[id];
                    let at = f.logical as usize;
                    let expected = &raw[at..at + f.raw];
                    assert_eq!(file.frame(id)?, expected);
                }
            }
        }
        assert_eq!(bundled.read_stream(2, 0, 3)?, b"art");
        Ok(())
    }
}


#[cfg(test)]
#[test]
fn range_reads_follow_interleaved_streams_across_seeks_and_eviction() -> Result<()> {
    let streams: [&[u8]; 3] = [b"abcdefghijklmnop", b"0123456789", b"ABCDEF"];
    let mut writer = Writer::with_assets(Vec::new())?;
    for pos in 0..6 {
        for (stream, bytes) in streams.iter().enumerate() {
            if let Some(part) = bytes.chunks(3 - stream).nth(pos) {
                writer.frame(1 + stream as u32, part)?;
            }
        }
    }
    let mut c = Container::from_source(Box::new(std::io::Cursor::new(writer.finish()?)))?;
    c.cache_limit = 5;
    let mut out = Vec::new();
    for start in [0usize, 1, 2, 4, 0, 3, 1, 5] {
        for (stream, bytes) in streams.iter().enumerate() {
            let end = (start + 7).min(bytes.len());
            out.clear();
            out.push(b'!');
            c.append_stream(stream, start as u64, end - start, &mut out)?;
            assert_eq!(&out[1..], &bytes[start..end]);
            assert_eq!(out[0], b'!');
            assert!(c.cache_bytes <= c.cache_limit);
        }
    }
    assert!(c.read_stream(0, 16, 0)?.is_empty());
    assert!(c.read_stream(0, 16, 1).is_err());
    assert!(c.read_stream(1, u64::MAX, 1).is_err());
    assert!(c.read_stream(3, 0, 0).is_err());
    Ok(())
}

#[cfg(test)]
#[test]
fn tiny_frames_bound_the_lru_and_check_new_segments_before_caching() -> Result<()> {
    let mut writer = Writer::new(Vec::new())?;
    for _ in 0..MAX_CACHED_FRAMES + 2 {
        writer.emit(1, 0, b"x", b"x")?;
    }
    let mut c = Container::from_source(Box::new(std::io::Cursor::new(writer.finish()?)))?;
    let count = MAX_CACHED_FRAMES;
    assert_eq!(c.read_stream(0, 0, count)?, vec![b'x'; count]);
    assert_eq!(c.read_stream(0, 0, 1)?, b"x");
    c.frames[count + 1].crc ^= 1;
    assert!(c.read_stream(0, count as u64, 2).is_err());
    assert_eq!(c.cache.len(), count);
    assert_eq!(c.cache_bytes, count);
    assert_eq!(c.cache.front().unwrap().0, 2);
    assert_eq!(c.cache.back().unwrap().0, count);
    assert!(c.read_stream(0, (count + 1) as u64, 1).is_err());
    assert_eq!(c.read_stream(0, 0, 1)?, b"x");
    Ok(())
}

#[cfg(test)]
#[test]
fn precompressed_frames_preserve_bounds_order_and_raw_fallback() -> Result<()> {
    let mut writer = Writer::new(Vec::new())?;
    let raw = vec![b'x'; MAX_FRAME];
    let packed = zstd::bulk::compress(&raw, 1)?;
    assert!(writer.write_compressed(3, &raw, &packed).is_err());
    assert!(writer.write_compressed(1, &[], &packed).is_err());
    assert!(writer.write_compressed(1, &vec![0; MAX_FRAME + 1], &packed).is_err());
    assert!(writer.write_compressed(1, &raw, &[]).is_err());
    writer.write_compressed(1, &raw, &packed)?;
    writer.write_compressed(2, b"rng", b"tie")?;
    let mut c = Container::from_source(Box::new(std::io::Cursor::new(writer.finish()?)))?;
    assert_eq!(c.frames[0].codec, 1);
    assert_eq!(c.frames[1].codec, 0);
    assert_eq!(c.read_stream(0, 0, raw.len())?, raw);
    assert_eq!(c.read_stream(1, 0, 3)?, b"rng");
    Ok(())
}

#[cfg(test)]
#[test]
fn historical_metadata_does_not_evict_the_current_frame_on_reuse() -> Result<()> {
    let mut writer = Writer::new(Vec::new())?;
    writer.frame(1, &vec![b'a'; 512])?;
    writer.frame(1, b"now")?;
    let mut c = Container::from_source(Box::new(std::io::Cursor::new(writer.finish()?)))?;
    c.cache_limit = 512;
    assert_eq!(c.metadata(5, 3)?, b"aaa");
    assert_eq!(c.read_stream(0, 512, 3)?, b"now");
    assert_eq!(c.metadata(5, 3)?, b"aaa");
    assert_eq!(c.cache.front().unwrap().0, 1);
    assert_eq!(c.metadata(5, 2)?, b"aa");
    assert!(c.metadata(515, 1).is_err());
    for i in 0..400 { assert_eq!(c.metadata(i, 1)?, b"a"); }
    assert_eq!(c.metadata.len(), 256);
    assert_eq!(c.metadata_bytes, 256);
    Ok(())
}
