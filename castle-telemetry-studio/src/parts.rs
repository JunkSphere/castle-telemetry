use crate::container::{ReadSeek, u32le, u64le};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
pub const DEFAULT_LIMIT: u64 = 20 * 1024 * 1024;
const HEADER: u64 = 128;
pub const MIN_LIMIT: u64 = HEADER + 1;
#[derive(Clone, Debug)]
struct Part {
    path: PathBuf,
    hash: [u8; 32],
    size: u64,
    index: u32,
    total: u32,
    offset: u64,
    length: u64,
    payload: [u8; 32],
}
fn header(part: &Part) -> [u8; 128] {
    let mut b = [0; 128];
    b[..8].copy_from_slice(b"CCTPART1");
    b[8..12].copy_from_slice(&1u32.to_le_bytes());
    b[12..16].copy_from_slice(&128u32.to_le_bytes());
    b[16..48].copy_from_slice(&part.hash);
    b[48..56].copy_from_slice(&part.size.to_le_bytes());
    b[56..60].copy_from_slice(&part.index.to_le_bytes());
    b[60..64].copy_from_slice(&part.total.to_le_bytes());
    b[64..72].copy_from_slice(&part.offset.to_le_bytes());
    b[72..80].copy_from_slice(&part.length.to_le_bytes());
    b[80..112].copy_from_slice(&part.payload);
    b
}
fn read_header(path: &Path) -> Result<[u8; 128]> {
    let mut b = [0; 128];
    File::open(path)?.read_exact(&mut b)?;
    Ok(b)
}
fn parse_header(path: &Path, b: [u8; 128]) -> Result<Part> {
    ensure!(
        &b[..8] == b"CCTPART1"
            && u32le(&b, 8) == 1
            && u32le(&b, 12) == 128
            && b[112..].iter().all(|x| *x == 0),
        "Invalid split-file header: {}",
        path.display()
    );
    let p = Part {
        path: path.into(),
        hash: b[16..48].try_into().unwrap(),
        size: u64le(&b, 48),
        index: u32le(&b, 56),
        total: u32le(&b, 60),
        offset: u64le(&b, 64),
        length: u64le(&b, 72),
        payload: b[80..112].try_into().unwrap(),
    };
    ensure!(
        p.total > 0
            && p.index < p.total
            && p.length > 0
            && p.offset.checked_add(p.length).is_some_and(|n| n <= p.size),
        "Invalid split-file size/count: {}",
        path.display()
    );
    Ok(p)
}
/// The original file digest recorded in every part header. For grouping
/// only. Reading a header does not verify the payload or the rest of the set.
pub fn recording_hash(path: &Path) -> Result<String> {
    let hash = parse_header(path, read_header(path)?)?.hash;
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Preview the same part boundaries the writer uses, including the header on every part.
pub fn part_count(size: u64, limit: u64) -> Result<u64> {
    ensure!(
        limit >= MIN_LIMIT,
        "Part limit must be larger than 128 bytes (headers count toward the limit)"
    );
    let total = size.div_ceil(limit - HEADER);
    ensure!(
        total > 0 && total <= u64::from(u32::MAX),
        "Part count does not fit the 32-bit CCTPART1 header. Increase the part size."
    );
    Ok(total)
}
pub fn split(input: &Path, directory: &Path, limit: u64) -> Result<Vec<PathBuf>> {
    split_for_load(input, directory, limit, &crate::container::LoadControl::default(), |_| {})
}

/// An accepted cancellation returns an empty list. A complete set has at least one part.
pub fn split_for_load(
    input: &Path,
    directory: &Path,
    limit: u64,
    load: &crate::container::LoadControl,
    mut progress: impl FnMut(&str),
) -> Result<Vec<PathBuf>> {
    let mut created = false;
    let mut outputs = Vec::new();
    let result: Result<()> = (|| {
        load.check()?;
        crate::container::require_cct(input)?;
        let mut source = File::open(input)?;
        let size = source.metadata()?.len();
        let total = part_count(size, limit)?;
        let capacity = limit - HEADER;
        fs::create_dir(directory)
            .context("Choose a new, non-existing output folder for split files")?;
        created = true;

        // One pass for the recording digest and one to write the parts.
        progress("Splitting recording · 0%");
        let mut done = 0u128;
        let mut last = 0;
        let mut advance = |bytes: usize| {
            done += bytes as u128;
            let percent = done * 50 / u128::from(size);
            if percent != last && percent < 100 {
                progress(&format!("Splitting recording · {percent}%"));
                last = percent;
            }
        };
        let mut b = [0; 65536];
        let mut digest = Sha256::new();
        let mut remaining = size;
        while remaining > 0 {
            load.check()?;
            let n = remaining.min(b.len() as u64) as usize;
            source.read_exact(&mut b[..n])?;
            digest.update(&b[..n]);
            remaining -= n as u64;
            advance(n);
        }
        let hash: [u8; 32] = digest.finalize().into();
        source.rewind()?;
        for index in 0..total {
            load.check()?;
            let offset = index * capacity;
            let length = capacity.min(size - offset);
            let path = directory.join(format!("session-{:05}-of-{:05}.cctpart", index + 1, total));
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            outputs.push(path.clone());
            out.write_all(&[0; 128])?;
            let mut hasher = Sha256::new();
            let mut left = length;
            while left > 0 {
                load.check()?;
                let n = left.min(b.len() as u64) as usize;
                source.read_exact(&mut b[..n])?;
                out.write_all(&b[..n])?;
                hasher.update(&b[..n]);
                left -= n as u64;
                advance(n);
            }
            let part = Part {
                path,
                hash,
                size,
                index: index as u32,
                total: total as u32,
                offset,
                length,
                payload: hasher.finalize().into(),
            };
            out.seek(SeekFrom::Start(0))?;
            out.write_all(&header(&part))?;
            out.flush()?;
        }
        progress("Splitting recording · 100%");
        Ok(())
    })();
    let cancelled = !load.finish();
    if created && (cancelled || result.is_err()) {
        // Another program may have put files in the new folder while we were writing.
        for path in outputs.drain(..) {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(directory);
    }
    if !cancelled {
        result?;
    }
    Ok(outputs)
}
struct PartsSource {
    parts: Vec<Part>,
    position: u64,
    size: u64,
    current: Option<(usize, File)>,
}
impl Read for PartsSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.position >= self.size {
            return Ok(0);
        }
        let i = self.parts.partition_point(|p| p.offset <= self.position) - 1;
        let p = &self.parts[i];
        if self.current.as_ref().map(|x| x.0) != Some(i) {
            self.current = Some((i, File::open(&p.path)?));
        }
        let f = &mut self.current.as_mut().unwrap().1;
        let at = self.position - p.offset;
        f.seek(SeekFrom::Start(HEADER + at))?;
        let len = out.len().min((p.length - at) as usize);
        let n = f.read(&mut out[..len])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Split payload changed after verification",
            ));
        }
        self.position += n as u64;
        Ok(n)
    }
}
impl Seek for PartsSource {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(n) => self.position as i128 + n as i128,
            SeekFrom::End(n) => self.size as i128 + n as i128,
        };
        if p < 0 || p > u64::MAX as i128 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid seek"));
        }
        self.position = p as u64;
        Ok(self.position)
    }
}
pub fn open_source(path: &Path) -> Result<Box<dyn ReadSeek>> {
    open_for_load(path, &crate::container::LoadControl::default())
}
// A matching header alone cannot establish that a second download is intact.
// Verify every copy, but feed only one copy per index to the recording hash.
fn verify_payload(
    p: &Part,
    load: &crate::container::LoadControl,
    mut recording: Option<&mut Sha256>,
) -> Result<()> {
    let mut f = File::open(&p.path)?;
    ensure!(
        HEADER.checked_add(p.length) == Some(f.metadata()?.len()),
        "Invalid split-file size: {}",
        p.path.display()
    );
    f.seek(SeekFrom::Start(HEADER))?;
    let mut hash = Sha256::new();
    let mut b = [0; 65536];
    let mut remaining = p.length;
    while remaining > 0 {
        load.check()?;
        let n = remaining.min(b.len() as u64) as usize;
        f.read_exact(&mut b[..n])?;
        hash.update(&b[..n]);
        if let Some(all) = &mut recording {
            all.update(&b[..n]);
        }
        remaining -= n as u64;
    }
    ensure!(
        <[u8; 32]>::from(hash.finalize()) == p.payload,
        "Corrupt split payload: {}",
        p.path.display()
    );
    Ok(())
}
pub(crate) fn open_for_load(path: &Path, load: &crate::container::LoadControl) -> Result<Box<dyn ReadSeek>> {
    if crate::container::sniff(path)? != *b"CCTPART1" {
        return Ok(Box::new(File::open(path)?));
    }
    let first = parse_header(path, read_header(path)?)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // Keep the selected path for its index, regardless of directory order.
    // Allocate only for actual files, never for the count claimed by a header.
    let mut by_index = BTreeMap::from([(first.index, first.clone())]);
    for entry in fs::read_dir(parent)? {
        load.check()?;
        let p = entry?.path();
        if p.file_name() == path.file_name()
            || !p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cctpart"))
            || !p.is_file()
        {
            continue;
        }
        if let Ok(bytes) = read_header(&p)
            && &bytes[..8] == b"CCTPART1" && bytes[16..48] == first.hash
        {
            let part = parse_header(&p, bytes)?;
            ensure!(
                part.total == first.total && part.size == first.size,
                "Conflicting split session headers"
            );
            if let Some(previous) = by_index.get(&part.index) {
                ensure!(
                    header(previous) == bytes,
                    "Conflicting copies of part {} in {} and {}",
                    part.index + 1, previous.path.display(), part.path.display()
                );
                verify_payload(&part, load, None)?;
            } else {
                by_index.insert(part.index, part);
            }
        }
    }
    ensure!(
        by_index.len() == first.total as usize,
        "This session needs all {} parts. Found {} distinct parts in {}",
        first.total,
        by_index.len(),
        parent.display()
    );
    let parts: Vec<_> = by_index.into_values().collect();
    let mut offset = 0;
    let mut hasher = Sha256::new();
    for (i, p) in parts.iter().enumerate() {
        ensure!(
            p.index as usize == i && p.offset == offset,
            "Missing or overlapping split part"
        );
        verify_payload(p, load, Some(&mut hasher))?;
        offset += p.length;
    }
    ensure!(
        offset == first.size && <[u8; 32]>::from(hasher.finalize()) == first.hash,
        "Reconstructed session checksum mismatch"
    );
    Ok(Box::new(PartsSource {
        parts,
        position: 0,
        size: first.size,
        current: None,
    }))
}
pub fn join(part: &Path, output: &Path) -> Result<()> {
    if crate::container::sniff(part)? != *b"CCTPART1" {
        bail!("Select a .cctpart file");
    }
    let mut input = open_source(part)?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    let result = io::copy(&mut input, &mut out).and_then(|_| out.flush());
    drop(out);
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result?;
    Ok(())
}

#[test]
fn split_cancellation_cleans_up_through_the_final_progress_update() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let log = tmp.path().join("sample.cctlog");
    let folder = tmp.path().join("parts");
    let mut writer = crate::container::Writer::new(Vec::new())?;
    writer.frame(1, b"{\"event\":\"session\"}\n")?;
    let bytes = writer.finish()?;
    fs::write(&log, &bytes)?;
    let limit = HEADER + (bytes.len() as u64).div_ceil(2);
    let load = crate::container::LoadControl::default();
    for stop in [" 0%", " 50%", " 75%", " 100%"] {
        assert!(load.begin());
        let files = split_for_load(&log, &folder, limit, &load, |message| {
            if message.ends_with(stop) {
                assert!(load.cancel());
            }
        })?;
        assert!(files.is_empty() && !load.active() && !folder.exists());
    }
    assert!(load.begin());
    let files = split_for_load(&log, &folder, limit, &load, |_| {})?;
    assert_eq!(files.len(), 2);
    assert!(!load.active() && !load.cancel());
    let mut restored = Vec::new();
    open_source(&files[1])?.read_to_end(&mut restored)?;
    assert_eq!(restored, bytes);
    Ok(())
}

#[test]
fn failed_split_leaves_unrelated_files_in_the_new_directory() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let log = tmp.path().join("sample.cctlog");
    let folder = tmp.path().join("parts");
    fs::write(&log, b"CCTLOG01")?;
    let existing = folder.join("session-00002-of-00002.cctpart");
    let load = crate::container::LoadControl::default();
    assert!(load.begin());
    let result = split_for_load(&log, &folder, HEADER + 4, &load, |message| {
        if message.ends_with("50%") {
            fs::write(&existing, b"keep").unwrap();
        }
    });
    assert!(result.is_err() && !load.active());
    assert_eq!(fs::read(&existing)?, b"keep");
    assert_eq!(fs::read_dir(&folder)?.count(), 1);
    Ok(())
}

#[test]
fn opening_any_mixed_case_part_finds_the_whole_recording() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let log = tmp.path().join("sample.cctlog");
    let folder = tmp.path().join("Parties enregistrées");
    let mut writer = crate::container::Writer::new(Vec::new())?;
    writer.frame(1, b"{\"event\":\"session\"}\n")?;
    let bytes = writer.finish()?;
    fs::write(&log, &bytes)?;
    let files = split(&log, &folder, HEADER + (bytes.len() as u64).div_ceil(2))?;
    let first = folder.join("録画 1 (1).CCTPART");
    let second = folder.join("録画 2 (1).cCtPaRt");
    fs::rename(&files[0], &first)?;
    fs::rename(&files[1], &second)?;
    fs::copy(&first, folder.join("ignored.cctpart.bak"))?;
    for path in [first, second] {
        let mut restored = Vec::new();
        open_source(&path)?.read_to_end(&mut restored)?;
        assert_eq!(restored, bytes);
    }
    Ok(())
}
