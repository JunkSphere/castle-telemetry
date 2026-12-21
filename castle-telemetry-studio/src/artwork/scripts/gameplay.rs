//! Identify the root gameplay script. Neither byte length nor a name in a
//! constant pool identifies a function declaration. Never execute actions.
use super::{MAX_BYTES, MAX_TAGS, Reader, Tag, visit_tags};
use anyhow::{Result, ensure};

/// Walk only the root timeline. In particular, frame numbers inside
/// DefineSprite are local to that sprite, not to MAIN or the loaded level.
pub(in crate::artwork) fn capture(swf: &[u8], main: bool) -> Result<Option<Vec<u8>>> {
    ensure!(swf.starts_with(b"FWS") && swf.len() >= 8, "Expected an uncompressed SWF");
    let mut root = Reader::new(&swf[8..]);
    root.rect()?;
    root.word()?; // frame rate
    let frames = u32::from(root.word()?);
    let exact = u32::from_le_bytes(swf[4..8].try_into()?) as usize == swf.len();
    let mut choice = Choice::default();
    let mut frame = 1u32;
    let mut ordinal = 0u32;
    let mut count = 0;
    loop {
        let (kind, bytes) = root.tag()?;
        ordinal += 1;
        match kind {
            0 => break,
            // Some editors omit End. Use the same strict bounds as Movie:
            // the final empty ShowFrame must end at the declared file size.
            1 if exact && frame == frames && bytes.is_empty() && root.remaining() == 0 => break,
            1 => frame += 1,
            12 => {
                count += 1;
                ensure!(count <= MAX_TAGS, "Too many root actions");
                choice.consider(Tag { sprite: 0, frame, ordinal, kind, offset: 0, bytes }, main);
            }
            _ => {}
        }
    }
    let Some(t) = choice.selected else { return Ok(None) };
    ensure!(t.bytes.len() + 25 <= MAX_BYTES, "Oversized script archive");
    let mut out = b"CTACT001".to_vec();
    out.push(swf[3]);
    out.extend(t.sprite.to_le_bytes());
    out.extend(t.frame.to_le_bytes());
    out.extend(t.ordinal.to_le_bytes());
    out.extend(t.kind.to_le_bytes());
    out.extend(u32::try_from(t.bytes.len())?.to_le_bytes());
    out.extend(t.bytes);
    Ok(Some(out))
}

/// Select the same payload when exporting an older multi-tag archive.
pub(super) fn select(data: &[u8], main: bool) -> Result<Option<Tag<'_>>> {
    let mut choice = Choice::default();
    visit_tags(data, |tag| {
        if tag.kind == 12 && tag.sprite == 0 {
            choice.consider(tag, main);
        }
        Ok(())
    })?;
    Ok(choice.selected)
}

// Prefer a declared entry point over an initializer or timeline position.
#[derive(Default, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    #[default]
    Missing,
    MainFrameTwo,
    Init,
    AlternateEntry,
    Entry,
}

#[derive(Default)]
struct Choice<'a> {
    best: Match,
    selected: Option<Tag<'a>>,
}

impl<'a> Choice<'a> {
    fn consider(&mut self, tag: Tag<'a>, main: bool) {
        if tag.bytes.is_empty() { return; }
        let fallback = if main && tag.frame == 2 { Match::MainFrameTwo } else { Match::Missing };
        let rank = entry_point(tag.bytes, main).max(fallback);
        if rank == Match::Missing { return; }
        if rank > self.best {
            self.best = rank;
            self.selected = Some(tag);
        } else if rank == self.best {
            // A later, stronger match can still resolve the ambiguity.
            self.selected = None;
        }
    }
}

/// A level's f_Init and f_Main can be in different blocks. In that case
/// retain f_Main. Lobby and some map scripts use another entry point.
/// Preserve the original block even if later actions are unfamiliar.
fn entry_point(bytes: &[u8], main: bool) -> Match {
    let mut rank = Match::Missing;
    let mut actions = Reader::new(bytes);
    while actions.remaining() > 0 {
        let Ok(op) = actions.byte() else { break };
        if op == 0 { break; }
        if op < 128 { continue; }
        let Ok(size) = actions.word() else { break };
        let Ok(data) = actions.take(usize::from(size)) else { break };
        let mut header = Reader::new(data);
        match op {
            0x8e | 0x9b => {
                let Ok(name) = function(&mut header, op == 0x8e, &mut actions) else { break };
                if main {
                    if name.eq_ignore_ascii_case("f_SetMainfp") { return Match::Entry; }
                    if name.eq_ignore_ascii_case("f_ChangeLevel") || name.eq_ignore_ascii_case("f_LoadNewLevel") {
                        rank = Match::AlternateEntry;
                    }
                } else {
                    if name.eq_ignore_ascii_case("f_Main") { return Match::Entry; }
                    if name.eq_ignore_ascii_case("f_LobbyMain") { rank = Match::AlternateEntry; }
                    if name.eq_ignore_ascii_case("f_Init") { rank = rank.max(Match::Init); }
                }
            }
            // Like functions, With and Try store their bodies after the
            // action header. Declarations inside are not root declarations.
            0x94 | 0x8f => {
                if op == 0x8f && header.byte().is_err() { break; }
                let bodies = if op == 0x94 { 1 } else { 3 };
                for _ in 0..bodies {
                    let Ok(len) = header.word() else { return rank };
                    if actions.take(usize::from(len)).is_err() { return rank; }
                }
            }
            _ => {}
        }
    }
    rank
}

fn function<'a>(header: &mut Reader<'a>, v2: bool, actions: &mut Reader<'_>) -> Result<&'a str> {
    let name = header.name()?;
    let count = header.word()?;
    if v2 { header.take(3)?; } // register count and flags
    for _ in 0..count {
        if v2 { header.byte()?; }
        header.name()?;
    }
    let len = header.word()?;
    ensure!(header.remaining() == 0, "Invalid function header");
    actions.take(usize::from(len))?;
    Ok(name)
}

#[cfg(test)]
pub(in crate::artwork) fn primary_entry(archive: &[u8], main: bool) -> bool {
    entry_point(&archive[25..], main) == Match::Entry
}
