//! A bounded preview on the folder worker. Bad CRCs, missing parts, unfinished
//! writes and access failures must never be confused with an obsolete format.
use super::session_times::{self, Times};
use castle_telemetry_studio::container::{Container, MAX_FRAME, u32le, u64le};
use std::{
    fs::{self, File},
    io::{Cursor, Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Issue {
    Format,
    Schema,
    Parts,
    Limited,
    Json,
    Art,
}

impl Issue {
    pub(super) fn unavailable(self) -> bool {
        matches!(self, Self::Format | Self::Schema | Self::Parts)
    }

    pub(super) fn label(self) -> &'static str {
        crate::gui::i18n::tr(match self {
            Self::Format | Self::Schema | Self::Parts => "Unsupported",
            Self::Limited => "Limited",
            Self::Json | Self::Art => "Legacy",
        })
    }

    pub(super) fn note(self) -> &'static str {
        crate::gui::i18n::tr(match self {
            Self::Format => "This Studio version cannot read the recording format. Another version may support it.",
            Self::Schema => "This Studio version cannot read the gameplay data format. Keep the recording if you want to try another version.",
            Self::Parts => "This split format is unsupported. Keep the complete set together.",
            Self::Limited => "You can open this recording. The older recorder did not report all screen, hitbox or animation settings.",
            Self::Json => "Studio can convert a legacy JSONL recording to a new compressed copy. The original stays unchanged.",
            Self::Art => "A matching original is available. Studio can cache artwork for it. Keep the copy if you need its embedded artwork.",
        })
    }
}

pub(super) fn session(meta: &serde_json::Value) -> Option<Issue> {
    if meta["event"] != "session" {
        return None;
    }
    if meta["schema"].as_u64().is_some_and(|n| n != 1) {
        return Some(Issue::Schema);
    }
    // Both container editions are current. A disabled option in a current
    // recording is distinct from a setting that the recorder never exported.
    if meta["schema"] == 1
        && matches!(meta["build"].as_str(), Some("analysis-1" | "entities-input-1"))
        && ["screens", "hitboxes", "animation_frames"].iter().any(|k| meta.get(*k).is_none())
    {
        return Some(Issue::Limited);
    }
    None
}

#[derive(Default)]
struct Preview {
    demo: bool,
    issue: Option<Issue>,
    header: serde_json::Value,
}

fn preview(f: &mut File) -> Option<Preview> {
    let mut header = [0u8; 16];
    f.rewind().ok()?;
    f.read_exact(&mut header).ok()?;
    let version = u32le(&header, 8);
    if &header[..7] == b"CCTPART" && header[7].is_ascii_digit() {
        if header[7] != b'1' && version == u32::from(header[7] - b'0') {
            return Some(Preview { issue: Some(Issue::Parts), ..Preview::default() });
        }
        return None;
    }
    if &header[..6] != b"CCTLOG" || !header[6..8].iter().all(u8::is_ascii_digit)
        || version != u32::from(header[6] - b'0') * 10 + u32::from(header[7] - b'0')
        || u32le(&header, 12) != 16
    {
        return None;
    }
    if !matches!(version, 1 | 2) {
        return Some(Preview { issue: Some(Issue::Format), ..Preview::default() });
    }
    // Live captures flush the header separately. Converted Demos may put
    // several records in the first frame. Decode that frame only, with CRC.
    let mut frame = [0u8; 32];
    f.read_exact(&mut frame).ok()?;
    let stored = u32le(&frame, 12) as usize;
    if u32le(&frame, 0) != 1 || stored > MAX_FRAME + 65536 {
        return None;
    }
    let mut buf = vec![0; 48 + stored];
    buf[..16].copy_from_slice(&header);
    buf[16..48].copy_from_slice(&frame);
    f.read_exact(&mut buf[48..]).ok()?;
    let mut log = Container::from_source(Box::new(Cursor::new(buf))).ok()?;
    let bytes = log.read_stream(0, 0, log.lengths[0].min(MAX_FRAME as u64) as usize).ok()?;
    let end = memchr::memchr(b'\n', &bytes)?;
    let meta: serde_json::Value = serde_json::from_slice(&bytes[..end]).ok()?;
    Some(Preview {
        // Match Info::demo even if someone renamed the file.
        demo: meta["event"] == "session" && castle_telemetry_studio::demo::is_demo_header(&meta),
        issue: session(&meta),
        header: meta,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    size: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
}

fn plain(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 { return false; }
    }
    !m.is_symlink()
}

impl Stamp {
    pub(super) fn read(m: &fs::Metadata) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        if !m.is_file() || !plain(m) { return None; }
        Some(Self {
            size: m.len(),
            modified: m.modified().ok()?,
            created: m.created().ok(),
            #[cfg(unix)]
            identity: (m.dev(), m.ino()),
        })
    }
}

#[derive(Clone, Debug)]
pub(in crate::gui) struct Review {
    pub(super) path: PathBuf,
    pub(super) issue: Issue,
    stamp: Option<Stamp>,
}

fn allowed_path(path: &Path) -> bool {
    path.is_absolute()
        && castle_telemetry_studio::demo::is_recording(path)
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && path.ancestors().skip(1).all(|p| p.symlink_metadata().is_ok_and(|m| plain(&m) && m.is_dir()))
}

fn finished(file: &mut File) -> bool {
    let mut tail = [0u8; 32];
    file.seek(SeekFrom::End(-32)).is_ok_and(|at| at >= 48)
        && file.read_exact(&mut tail).is_ok()
        && tail[..16] == [0; 16] && u64le(&tail, 16) > 1 && tail[24..] == [0; 8]
}

fn read(path: &Path) -> Option<File> {
    let m = path.symlink_metadata().ok()?;
    if !m.is_file() || !plain(&m) { return None; }
    let mut opts = File::options();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_DELETE. A live recorder prevents review.
        opts.share_mode(5).custom_flags(0x00200000); // OPEN_REPARSE_POINT
    }
    opts.open(path).ok()
}

// Background only. Read both edges through the same handle, including
// when the user renamed or replaced the file after the listing appeared.
pub(super) fn edge_times(path: &Path) -> Option<Times> {
    let mut file = read(path)?;
    if file.metadata().ok()?.len() < 65536 { return None; }
    let header = preview(&mut file)?.header;
    if header["event"] != "session" || header["schema"] != 1 { return None; }
    let stop = super::tail::stop(&mut file)?;
    let stem = path.file_stem()?.to_str().unwrap_or_default();
    Some(session_times::times(stem, &header, Some(&stop)).unwrap_or_default())
}

impl Review {
    fn check(path: &Path) -> (Preview, Option<Self>) {
        let Some(mut file) = read(path) else { return (Preview::default(), None) };
        let info = preview(&mut file).unwrap_or_default();
        let Some(issue) = info.issue else { return (info, None) };
        let stamp = if issue.unavailable() && issue != Issue::Parts && finished(&mut file)
            && allowed_path(path)
        {
            file.metadata().ok().as_ref().and_then(Stamp::read)
        } else {
            None
        };
        (info, Some(Self { path: path.into(), issue, stamp }))
    }

    pub(super) fn inspect(path: &Path) -> (bool, Option<Self>, Times) {
        let (info, review) = Self::check(path);
        // The checked first frame already contains the session start. A
        // terminal event, including for a selection, requires a later read.
        let times = if info.header["event"] == "session" && info.header["schema"] == 1 {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            session_times::times(stem, &info.header, None).unwrap_or_default()
        } else {
            Times::default()
        };
        (info.demo, review, times)
    }

    pub(in crate::gui) fn unsupported(path: &Path) -> Option<Self> {
        Self::check(path).1.filter(|r| r.issue.unavailable())
    }

    pub(in crate::gui) fn message(&self) -> &'static str {
        self.issue.note()
    }

    pub(super) fn removable(&self) -> bool {
        self.stamp.is_some() && self.issue.unavailable() && self.issue != Issue::Parts
    }

    fn confirmed(&self, recycle: impl FnOnce(&Path, &File) -> bool) -> bool {
        if !self.removable() || !allowed_path(&self.path) { return false; }
        let Some(mut file) = read(&self.path) else { return false };
        let stamp = file.metadata().ok().as_ref().and_then(Stamp::read);
        if stamp != self.stamp || preview(&mut file).and_then(|p| p.issue) != Some(self.issue) || !finished(&mut file) {
            return false;
        }
        // Reject a malformed or unfinished container even if its first
        // gameplay record happens to declare an unknown schema.
        if self.issue == Issue::Schema
            && !Container::open(&self.path).is_ok_and(|c| c.clean)
        {
            return false;
        }
        recycle(&self.path, &file)
    }

    pub(super) fn recycle(&self) -> bool {
        self.confirmed(recycle_one)
    }
}

#[cfg(windows)]
fn recycle_one(path: &Path, file: &File) -> bool {
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    unsafe extern "C" {
        fn ct_recycle_log(path: *const u16, original: *mut std::ffi::c_void) -> i32;
    }
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // Both the reviewed handle and the path live through this synchronous operation.
    unsafe { ct_recycle_log(path.as_ptr(), file.as_raw_handle()) == 1 }
}

#[cfg(not(windows))]
fn recycle_one(_: &Path, _: &File) -> bool { false }

#[cfg(test)]
mod tests {
    use super::*;
    use castle_telemetry_studio::container::Writer;
    use serde_json::json;

    fn recording(schema: u32) -> Vec<u8> {
        let mut w = Writer::new(Vec::new()).unwrap();
        let info = json!({"event":"session", "schema":schema, "build":"analysis-1"});
        w.frame(1, format!("{info}\n").as_bytes()).unwrap();
        w.finish().unwrap()
    }

    #[test]
    fn issue_005_preview_gets_the_start_from_the_checked_first_frame_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("renamed.cctlog");
        let mut w = Writer::new(Vec::new()).unwrap();
        let header = json!({"event":"session","schema":1,"start_utc_ms":1609459199000u64,
            "start_qpc":100,"qpc_frequency":1000});
        w.frame(1, format!("{header}\n").as_bytes()).unwrap();
        let mut bytes = w.finish().unwrap();
        // An invalid trailing marker would prevent a full index scan.
        *bytes.last_mut().unwrap() = 1;
        fs::write(&path, &bytes).unwrap();
        let (_, review, times) = Review::inspect(&path);
        assert!(review.is_none() && times.end.is_empty());
        assert_eq!(times.start, "2020-12-31  23:59:59");
        bytes[40] ^= 1; // Invalid first-frame CRC
        fs::write(&path, &bytes).unwrap();
        assert!(Review::inspect(&path).2.start.is_empty());
    }

    #[test]
    fn older_or_disabled_features_do_not_authorise_removal() {
        let modern = json!({"event":"session", "schema":1, "build":"analysis-1",
            "screens":false, "hitboxes":false, "animation_frames":false});
        assert_eq!(session(&modern), None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.cctlog");
        fs::write(&path, recording(1)).unwrap();
        let old = Review::inspect(&path).1.unwrap();
        assert_eq!(old.issue, Issue::Limited);
        assert!(!old.confirmed(|_, _| panic!("must never recycle readable files")));
        assert!(Review::unsupported(&path).is_none());

        for data in [vec![], b"CCTLOG03".to_vec(), b"plain text file".to_vec(), {
            let mut data = recording(2);
            data[40] ^= 1;
            data
        }] {
            fs::write(&path, data).unwrap();
            assert!(Review::unsupported(&path).is_none());
        }
    }

    #[test]
    fn unsupported_review_checks_the_exact_file_again_and_never_unlinks_itself() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("single.cctlog");
        let mut newer = recording(1);
        newer[7] = b'3';
        newer[8] = 3;
        fs::write(&path, &newer).unwrap();
        let review = Review::unsupported(&path).unwrap();
        assert_eq!(review.issue, Issue::Format);
        assert!(review.confirmed(|p, f| {
            assert_eq!(p, path);
            assert_eq!(f.metadata().unwrap().len(), newer.len() as u64);
            true
        }));
        assert_eq!(fs::read(&path).unwrap(), newer);
        fs::write(&path, recording(1)).unwrap();
        assert!(!review.confirmed(|_, _| panic!("file was replaced")));

        let mut schema = recording(7);
        fs::write(&path, &schema).unwrap();
        let review = Review::unsupported(&path).unwrap();
        assert_eq!(review.issue, Issue::Schema);
        assert!(review.confirmed(|p, _| p == path));
        schema.pop();
        fs::write(&path, &schema).unwrap();
        assert!(!Review::unsupported(&path).unwrap().removable());
        let demo = dir.path().join("old.CcTdEmO");
        fs::write(&demo, &newer).unwrap();
        let review = Review::unsupported(&demo).unwrap();
        assert!(review.confirmed(|p, _| p == demo));
        fs::write(&demo, recording(1)).unwrap();
        assert!(!review.confirmed(|_, _| panic!("must not recycle supported demos")));
        assert!(Review::unsupported(&demo).is_none());
        let part = dir.path().join("first.cctpart");
        fs::write(&part, &newer).unwrap();
        assert!(!Review::unsupported(&part).unwrap().removable());
    }

    #[cfg(unix)]
    #[test]
    fn replacing_reviewed_log_with_a_symlink_is_blocked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("one.cctlog");
        fs::write(&path, recording(2)).unwrap();
        let review = Review::unsupported(&path).unwrap();
        let moved = dir.path().join("other.cctlog");
        fs::rename(&path, &moved).unwrap();
        std::os::unix::fs::symlink(moved, &path).unwrap();
        assert!(!review.confirmed(|_, _| panic!("must not recycle a symlink")));
        assert!(Review::unsupported(&path).is_none());
    }
}
