//! Attach art to the in-memory session without rewriting the recording.
use super::{auto, locate::Target, playback::{Inputs, Playback}};
use crate::{
    assets::{Catalog, Linked},
    container::Container,
    playback_pages::{MovieIndex, Pages},
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use sha2::{Digest, Sha256};

type Fingerprints = BTreeMap<String, String>;

fn fingerprints(scenes: &BTreeMap<String, Target>, sources: &BTreeMap<String, Target>) -> Result<Fingerprints> {
    let mut recorded = Fingerprints::new();
    for (name, target) in scenes.iter().chain(sources) {
        for hash in &target.hashes {
            if let Some(old) = recorded.insert(name.clone(), hash.clone()) {
                ensure!(old == *hash, "The session used different versions of {name}.pak.");
            }
        }
    }
    ensure!(!recorded.is_empty(), "No PAK hashes were recorded. Studio cannot verify an installed pack.");
    for name in scenes.keys() {
        ensure!(recorded.contains_key(name), "The recording has no SHA-256 for {name}.pak.");
    }
    Ok(recorded)
}

// Never combine unrelated mods to make a set appear compatible. A mod inherits
// only the files its own index does not replace in the matching Vanilla base.
fn choose(indexes: &[(String, bool, MovieIndex)], expected: &Fingerprints) -> Result<(String, MovieIndex)> {
    let mut candidates = Vec::new();
    let mut closest = Vec::new();
    let mut best = 0;
    let mut consider = |label: String, index: MovieIndex| {
        let failed: Vec<_> = expected.iter().filter(|(name, digest)| {
            index.movies.get(*name) != Some(*digest)
        }).map(|(name, _)| format!("{name}.pak")).collect();
        if failed.is_empty() {
            candidates.push((label, index));
        } else if closest.is_empty() || best < expected.len() - failed.len() {
            best = expected.len() - failed.len();
            closest = failed;
        }
    };
    for (base_name, _, base) in indexes.iter().filter(|(_, vanilla, _)| *vanilla) {
        consider(base_name.clone(), base.clone());
        for (label, _, supplement) in indexes.iter().filter(|(_, vanilla, _)| !*vanilla) {
            // Sparse mods sharing all captured base files provide no evidence
            // for overriding any of the unrecorded screen or sky symbols.
            if !expected.iter().any(|(name, hash)| {
                supplement.movies.get(name) == Some(hash) && base.movies.get(name) != Some(hash)
            }) { continue; }
            let mut merged = base.clone();
            merged.movies.extend(supplement.movies.clone());
            if let Some(font) = &supplement.font { merged.font = Some(font.clone()); }
            if let Some(labels) = &supplement.labels { merged.labels = Some(labels.clone()); }
            consider(format!("{base_name} + {label}"), merged);
        }
    }
    let Some((label, chosen)) = candidates.pop() else {
        ensure!(!closest.is_empty(), "No indexed Vanilla playback pack is installed.");
        closest.truncate(8);
        bail!("Installed packs matched {best} of {} recorded PAK hashes. No full match for {}.", expected.len(), closest.join(", "));
    };
    for (_, other) in candidates {
        ensure!(chosen.movies == other.movies && chosen.font == other.font && chosen.labels == other.labels,
            "Several different installed pack versions match these hashes. Choose the data folder used for this session.");
    }
    Ok((label, chosen))
}

/// Offered only when one consistent set of installed resources matches
/// every recorded digest except MAIN. Bind consent to both the original
/// fingerprints and the entire pack index, including unrecorded movies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainPreview {
    pub label: String,
    pub matched: usize,
    pub identity: [u8; 32],
}

impl std::fmt::Display for MainPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} matches {} of {} recorded PAK hashes. Only main.pak differs.",
            self.label, self.matched, self.matched + 1)
    }
}

impl std::error::Error for MainPreview {}

impl MainPreview {
    /// The indexer already collected these fingerprints. Offer the choice
    /// without scanning every frame again. The artwork worker always checks
    /// the complete source set and the selected pack again after consent.
    pub fn for_open(info: &crate::session::Info) -> Option<Self> {
        let recorded = info.references.recorded_sources();
        if !recorded.contains_key("main") || !(2..=1024).contains(&recorded.len())
            || info.assets.is_some() || info.incomplete_container
        {
            return None;
        }
        let mut expected = Fingerprints::new();
        for (name, hashes) in recorded {
            if hashes.len() != 1 || !super::locate::key(name) {
                return None;
            }
            expected.insert(name.clone(), hashes.first()?.clone());
        }
        let indexes = Pages::installed().indexes();
        select(&indexes, &expected, None).err()?.downcast::<Self>().ok()
    }
}

fn select(
    indexes: &[(String, bool, MovieIndex)],
    expected: &Fingerprints,
    approved: Option<&MainPreview>,
) -> Result<(String, MovieIndex)> {
    let mismatch = match choose(indexes, expected) {
        Ok(exact) => {
            ensure!(approved.is_none(), "Matching packs are now available. Load the verified artwork instead.");
            return Ok(exact);
        }
        Err(error) => error,
    };
    let Some(original) = expected.get("main") else { return Err(mismatch) };
    let mut other = expected.clone();
    other.remove("main");
    if other.is_empty() {
        return Err(mismatch);
    }
    let Ok((label, index)) = choose(indexes, &other) else { return Err(mismatch) };
    if index.movies.get("main").is_none_or(|hash| hash == original)
        || index.labels.is_none() || index.font.is_none()
    {
        return Err(mismatch);
    }
    let offer = MainPreview {
        label,
        matched: other.len(),
        identity: Sha256::digest(serde_json::to_vec(&(expected, &index))?).into(),
    };
    if approved != Some(&offer) {
        return Err(offer.into());
    }
    Ok((offer.label, index))
}

pub(super) fn resolve(
    scenes: &BTreeMap<String, Target>,
    sources: &BTreeMap<String, Target>,
    approved: Option<&MainPreview>,
) -> Result<(Inputs<'static>, Linked, String)> {
    let expected = fingerprints(scenes, sources)?;
    let mut pages = Pages::installed();
    let (label, index) = select(&pages.indexes(), &expected, approved)?;
    ensure!(index.font.is_some() && index.labels.is_some(), "The playback pack lacks font or English text resources.");
    let (inputs, links) = Playback::from_index(index, &mut pages)
        .with_context(|| format!("Could not verify the installed resources for {label}"))?;
    let text = match approved {
        Some(offer) => format!("{offer} Using the pack for visuals only. The recorded gameplay is unchanged."),
        None => format!("{} recorded PAK hashes matched {label}. No game folder was used.", expected.len()),
    };
    Ok((inputs, links, text))
}

pub fn from_packs(c: &mut Container, progress: impl FnMut(&str)) -> Result<(Catalog, auto::Report)> {
    generate(c, None, progress)
}

pub(super) fn preview(
    c: &mut Container, approved: &MainPreview, progress: impl FnMut(&str),
) -> Result<(Catalog, auto::Report)> {
    generate(c, Some(approved), progress)
}

fn generate(
    c: &mut Container, approved: Option<&MainPreview>, progress: impl FnMut(&str),
) -> Result<(Catalog, auto::Report)> {
    ensure!(c.clean && c.lengths[2] == 0, "Open a complete gameplay recording.");
    let builder = auto::prepare(c, Inputs::Installed(approved), true, false, progress)?;
    let links = builder.installed.context("No matching playback resources")?;
    let mut catalog = Catalog::generated(builder.manifest, builder.blobs, links)?;
    catalog.main_preview.clone_from(&builder.report.main_preview);
    Ok((catalog, builder.report))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn index(rows: &[(&str, &str)]) -> MovieIndex {
        MovieIndex { movies: rows.iter().map(|(k,v)| (k.to_string(), v.to_string())).collect(), ..Default::default() }
    }
    #[test]
    fn only_one_consistent_mod_can_supply_unrecorded_screen_art() {
        let base = index(&[("main","a"),("map","b"),("sky1","sky")]);
        let mut indexes = vec![
            ("Base".into(), true, base.clone()),
            ("Mod".into(), false, index(&[("main","c"),("hud","d")])),
            ("Other".into(), false, index(&[("map","z")])),
        ];
        assert_eq!(choose(&indexes, &index(&[("main","a")]).movies).unwrap().0, "Base");
        let expected = index(&[("main","c"),("map","b")]).movies;
        let (name, matched) = choose(&indexes,&expected).unwrap();
        assert_eq!(name,"Base + Mod");
        assert_eq!(matched.movies["sky1"],"sky");
        assert_eq!(matched.movies["hud"],"d");
        assert!(choose(&indexes, &index(&[("main","c"),("map","z")]).movies).is_err());
        indexes.push(("Another".into(), false, index(&[("main","c"),("hud","e")])));
        assert!(choose(&indexes,&expected).is_err());
    }
    #[test]
    fn names_alone_and_conflicting_hashes_never_select_artwork() {
        let mut scenes = BTreeMap::from([("map".to_owned(),Target::default())]);
        assert!(fingerprints(&scenes,&BTreeMap::new()).is_err());
        let t = scenes.get_mut("map").unwrap();
        t.hashes.extend(["1".repeat(64),"2".repeat(64)]);
        assert!(fingerprints(&scenes,&BTreeMap::new()).is_err());
    }

    #[test]
    fn main_only_preview_requires_consent_to_the_same_recording_and_pack() {
        let mut base = index(&[("main","original"),("map","common")]);
        base.font = Some("font".into());
        base.labels = Some("english".into());
        let mut packs = vec![
            ("Base".to_owned(), true, base),
            ("Mod".to_owned(), false, index(&[("level","mod-level"),("main","mod-main")])),
        ];
        let mut expected = index(&[("map","common"),("level","mod-level"),("main","edited")]).movies;
        let err = select(&packs, &expected, None).unwrap_err();
        let offer = err.downcast_ref::<MainPreview>().unwrap();
        assert_eq!(offer.matched, 2);
        assert_eq!(offer.label, "Base + Mod");
        assert_eq!(select(&packs, &expected, Some(offer)).unwrap().1.movies["main"], "mod-main");
        assert_eq!(expected["main"], "edited");
        packs[1].2.movies.insert("sky".into(), "different".into());
        assert!(select(&packs, &expected, Some(offer)).unwrap_err().is::<MainPreview>());
        packs[1].2.movies.remove("sky");
        expected.insert("main".into(), "other-edit".into());
        assert!(select(&packs, &expected, Some(offer)).unwrap_err().is::<MainPreview>());
        expected.insert("main".into(), "mod-main".into());
        assert!(select(&packs, &expected, None).is_ok());
        assert!(select(&packs, &expected, Some(offer)).is_err());
    }

    #[test]
    fn main_preview_never_ignores_a_second_mismatch_or_an_ambiguous_pack() {
        let mut base = index(&[("main","a"),("level","b")]);
        base.font = Some("font".into());
        base.labels = Some("text".into());
        let mut packs = vec![("Base".into(), true, base)];
        let rejects = |packs: &[_], rows: &[(&str, &str)]| {
            assert!(!select(packs, &index(rows).movies, None).unwrap_err().is::<MainPreview>());
        };
        rejects(&packs, &[("main","changed")]);
        rejects(&packs, &[("level","other")]);
        rejects(&packs, &[("level","other"),("main","changed")]);
        packs.extend([
            ("A".into(), false, index(&[("level","common"),("main","c")])),
            ("B".into(), false, index(&[("level","common"),("main","d")])),
        ]);
        rejects(&packs, &[("level","common"),("main","changed")]);
        packs.truncate(1);
        packs[0].2.movies.remove("main");
        rejects(&packs, &[("level","b"),("main","changed")]);
    }
}
