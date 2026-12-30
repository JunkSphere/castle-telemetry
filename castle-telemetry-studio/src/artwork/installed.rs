//! Attach art to the in-memory session without rewriting the recording.
use super::{auto, locate::Target, playback::{Inputs, Playback}};
use crate::{
    assets::{Catalog, Linked},
    container::Container,
    playback_pages::{MovieIndex, Pages, TROLL_MAP, corrected_troll_pack},
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use sha2::{Digest, Sha256};

type Fingerprints = BTreeMap<String, String>;

fn fingerprints(scenes: &BTreeMap<String, Target>, sources: &BTreeMap<String, Target>) -> Result<Fingerprints> {
    let mut recorded = Fingerprints::new();
    // Match the same recorded evidence used by PackPreview::for_open. A
    // derived alias still has to match its pinned hash at Library::read.
    for (name, target) in scenes.iter().chain(sources) {
        if target.alias_only { continue; }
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
fn select_with_actors(
    actor_only: impl Fn(&str) -> bool,
    indexes: &[(String, bool, MovieIndex)],
    expected: &Fingerprints,
    approved: Option<&PackPreview>,
) -> Result<(String, MovieIndex)> {
    // Rank intact profiles before looking for any individual actor page.
    // An extra page cannot break a tie or change the selected dictionary.
    ensure!(!expected.is_empty(), "No PAK hashes were recorded.");
    let mut best: Option<(String, MovieIndex, Vec<String>)> = None;
    let mut ambiguous = false;
    let mut consider = |label: String, index: MovieIndex| {
        let differing: Vec<String> = expected.iter()
            .filter(|(name, digest)| index.movies.get(*name) != Some(*digest))
            .map(|(name, _)| name.clone()).collect();
        if let Some((_, prior, files)) = &best {
            if differing.len() > files.len() { return; }
            if differing.len() == files.len() {
                ambiguous |= prior.movies != index.movies || prior.font != index.font || prior.labels != index.labels;
                return;
            }
        }
        ambiguous = false;
        best = Some((label, index, differing));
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
    let (label, mut index, differing) = best.context("No indexed Vanilla playback pack is installed.")?;
    let matched = expected.len() - differing.len();
    ensure!(matched > 0, "No recorded PAK hashes match. Choose the original game data folder.");
    ensure!(!ambiguous,
        "Several different installed packs match {matched} of {} recorded PAK hashes. Choose the data folder used for this session.", expected.len());
    // The recorder probes both e_nameN and e_name. Once a unique profile
    // matches MAIN, the family and every other recorded source, a numbered
    // actor may have its own exact page in the shared store. Never use a
    // fallback digest, override an existing entry or inherit another index.
    if let [stem] = differing.as_slice()
        && !index.movies.contains_key(stem)
        && let family = stem.trim_end_matches(|c: char| c.is_ascii_digit())
        && family.starts_with('e') && family.len() > 1 && family != stem
        && expected.contains_key("main") && expected.contains_key(family)
        && actor_only(stem) && actor_only(family)
        && indexes.iter().any(|(_, _, pages)| pages.movies.get(stem) == expected.get(stem))
    {
        ensure!(approved.is_none(), "Matching packs are now available. Load the verified artwork instead.");
        // Playback::inputs verifies the bytes by digest, including this page.
        index.movies.insert(stem.clone(), expected[stem].clone());
        return Ok((format!("{label} + verified {stem}.pak"), index));
    }
    if differing.is_empty() {
        ensure!(approved.is_none(), "Matching packs are now available. Load the verified artwork instead.");
        return Ok((label, index));
    }
    // A different hash can still be previewed. A missing file cannot.
    if let Some(stem) = differing.iter().find(|stem| !index.movies.contains_key(*stem)) {
        bail!("{label} matches {matched} of {} recorded PAK hashes. The pack has no entry for {stem}.pak. Check the original game data folder for a matching file.", expected.len());
    }
    ensure!(index.labels.is_some() && index.font.is_some(), "The playback pack lacks font or English text resources.");
    let offer = PackPreview {
        label, matched, differing,
        identity: Sha256::digest(serde_json::to_vec(&(expected, &index))?).into(),
    };
    if approved != Some(&offer) {
        return Err(offer.into());
    }
    Ok((offer.label, index))
}

// Preview offers and cache invalidation use only whole profiles. An absent
// file cannot authorize a preview. Only the artwork worker has the source
// provenance and verifies any additional page before using it.
fn select(
    indexes: &[(String, bool, MovieIndex)], expected: &Fingerprints, approved: Option<&PackPreview>,
) -> Result<(String, MovieIndex)> {
    select_with_actors(|_| false, indexes, expected, approved)
}

#[cfg(test)]
fn choose(indexes: &[(String, bool, MovieIndex)], expected: &Fingerprints) -> Result<(String, MovieIndex)> {
    select(indexes, expected, None)
}

/// A preview always requires explicit consent for this recording and this
/// complete pack index, including assets absent from the fingerprints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackPreview {
    pub label: String,
    pub matched: usize,
    pub differing: Vec<String>,
    pub identity: [u8; 32],
}

impl std::fmt::Display for PackPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} matches {} of {} recorded PAK hashes. Different files include ",
            self.label, self.matched, self.matched + self.differing.len())?;
        for (i, stem) in self.differing.iter().enumerate() {
            if i != 0 { write!(f, ", ")?; }
            write!(f, "{stem}.pak")?;
        }
        write!(f, ".")
    }
}

impl std::error::Error for PackPreview {}

impl PackPreview {
    /// The indexer already collected these fingerprints. Offer the choice
    /// without scanning every frame again. The artwork worker always checks
    /// the complete source set and the selected pack again after consent.
    fn recorded_for_open(info: &crate::session::Info) -> Option<Fingerprints> {
        let recorded = info.references.recorded_sources();
        if !(2..=1024).contains(&recorded.len())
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
        Some(expected)
    }

    pub fn for_open(info: &crate::session::Info) -> Option<Self> {
        let expected = Self::recorded_for_open(info)?;
        let indexes = Pages::installed().indexes_for_map(expected.get("map").map(String::as_str));
        select(&indexes, &expected, None).err()?.downcast::<Self>().ok()
    }

    /// A previously approved preview can hide an exact match after upgrading
    /// the Troll pack. Keep the preview if any other fingerprint differs or
    /// the corrected page is missing or damaged.
    pub fn superseded_by_troll_update(info: &crate::session::Info) -> bool {
        let Some(expected) = Self::recorded_for_open(info) else { return false };
        if expected.get("map").map(String::as_str) != Some(TROLL_MAP) { return false; }
        Self::verified_troll_update(&expected, &mut Pages::installed())
    }

    fn verified_troll_update(expected: &Fingerprints, pages: &mut Pages) -> bool {
        let Ok((_, index)) = select(&pages.indexes(), expected, None) else { return false };
        index.font.is_some() && index.labels.is_some()
            && pages.lookup_in(Some(corrected_troll_pack()), TROLL_MAP, super::pak::LIMIT).is_some()
    }
}

pub(super) fn resolve(
    scenes: &BTreeMap<String, Target>,
    sources: &BTreeMap<String, Target>,
    approved: Option<&PackPreview>,
) -> Result<(Inputs<'static>, Linked, String, Playback)> {
    let expected = fingerprints(scenes, sources)?;
    let mut pages = Pages::installed();
    let indexes = pages.indexes_for_map(expected.get("map").map(String::as_str));
    let actor_only = |name: &str| {
        !scenes.contains_key(name) && sources.get(name).is_some_and(|s| {
            !s.scene_source && !s.alias_only && !s.ambiguous && !s.unavailable && s.hashes.len() == 1
        })
    };
    let (label, index) = select_with_actors(actor_only, &indexes, &expected, approved)?;
    ensure!(index.font.is_some() && index.labels.is_some(), "The playback pack lacks font or English text resources.");
    let recipe = Playback::from_index(index);
    let (inputs, links) = recipe.inputs(&mut pages)
        .with_context(|| format!("Could not verify the installed resources for {label}"))?;
    let text = match approved {
        Some(offer) => format!("{offer} Using the pack for visuals only. The recorded gameplay is unchanged."),
        None => format!("{} recorded PAK hashes matched {label}. No game folder was used.", expected.len()),
    };
    Ok((inputs, links, text, recipe))
}

pub fn from_packs(c: &mut Container, progress: impl FnMut(&str)) -> Result<(Catalog, auto::Report)> {
    generate(c, None, progress)
}

pub fn preview(
    c: &mut Container, approved: &PackPreview, progress: impl FnMut(&str),
) -> Result<(Catalog, auto::Report)> {
    generate(c, Some(approved), progress)
}

fn generate(
    c: &mut Container, approved: Option<&PackPreview>, progress: impl FnMut(&str),
) -> Result<(Catalog, auto::Report)> {
    ensure!(c.clean && c.lengths[2] == 0, "Open a complete gameplay recording.");
    let builder = auto::prepare(c, Inputs::Installed(approved), true, false, progress)?;
    let links = builder.installed.context("No matching playback resources")?;
    let mut catalog = Catalog::generated(builder.manifest, builder.blobs, links)?;
    catalog.pack_preview.clone_from(&builder.report.pack_preview);
    Ok((catalog, builder.report))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn index(rows: &[(&str, &str)]) -> MovieIndex {
        MovieIndex { movies: rows.iter().map(|(k,v)| (k.to_string(), v.to_string())).collect(), ..Default::default() }
    }
    #[test]
    #[ignore = "Set CT_PACK_DIR to the folder containing Vanilla and updated Troll playback packs"]
    fn troll_playback_pack_supersedes_only_the_resolved_map_preview() -> Result<()> {
        use crate::playback_pages::OLD_TROLL_MAP;
        let mut pages = Pages::from_folder(std::env::var_os("CT_PACK_DIR").unwrap().into());
        let main = "d9a624649cd01c9d30d1deb52e397448ab7a2de52e1e825b169047d25129a4b0";
        for map in [TROLL_MAP, OLD_TROLL_MAP] {
            let expected = index(&[("main", main), ("map", map)]).movies;
            let (_, chosen) = choose(&pages.indexes_for_map(Some(map)), &expected)?;
            assert_eq!(chosen.movies["map"], map);
            assert_eq!(PackPreview::verified_troll_update(&expected, &mut pages), map == TROLL_MAP);
        }
        for name in ["map", "main"] {
            let mut expected = index(&[("main", main), ("map", TROLL_MAP)]).movies;
            expected.insert(name.into(), "fe".repeat(32));
            let offer = choose(&pages.indexes(), &expected).unwrap_err().downcast::<PackPreview>()?;
            assert_eq!(offer.differing, [name]);
            assert!(!PackPreview::verified_troll_update(&expected, &mut pages));
        }
        Ok(())
    }

    #[test]
    fn derived_actor_hashes_do_not_change_the_approved_preview() {
        let target = |hash: &str| Target {
            hashes: [hash.to_owned()].into(), ..Default::default()
        };
        let scenes = BTreeMap::from([("soulflylevel30".into(), target("original"))]);
        let mut sources = BTreeMap::from([("main".into(), target("edited"))]);
        let before = fingerprints(&scenes, &sources).unwrap();
        let mut movie = target("actor");
        movie.alias_only = true;
        sources.insert("efrost2".into(), movie);
        assert_eq!(fingerprints(&scenes, &sources).unwrap(), before);
        sources.get_mut("efrost2").unwrap().alias_only = false;
        assert_eq!(fingerprints(&scenes, &sources).unwrap()["efrost2"], "actor");
    }

    #[test]
    fn numbered_actor_uses_only_its_verified_page_after_unique_selection() {
        let mut base = index(&[("main", "base"), ("sky", "blue"), ("efish", "base-fish")]);
        base.font = Some("font".into());
        base.labels = Some("english".into());
        let mut other = index(&[("main", "other"), ("efish2", "numbered"), ("sky", "red")]);
        other.labels = Some("other-language".into());
        let mut packs = vec![
            ("Base".into(), true, base),
            ("Troll".into(), false, index(&[("main", "troll"), ("map", "restock"), ("efish", "family")])),
            ("Other".into(), false, other),
        ];
        let expected = index(&[
            ("main", "troll"), ("map", "restock"), ("efish", "family"), ("efish2", "numbered"),
        ]).movies;
        let pick = |packs: &[_], expected: &Fingerprints| {
            select_with_actors(|s| matches!(s, "efish" | "efish2"), packs, expected, None)
        };
        let (name, chosen) = pick(&packs, &expected).unwrap();
        assert_eq!(name, "Base + Troll + verified efish2.pak");
        assert!(expected.iter().all(|(k,v)| chosen.movies.get(k) == Some(v)));
        assert_eq!(chosen.movies["sky"], "blue");
        assert_eq!(chosen.labels.as_deref(), Some("english"));
        assert!(!packs[1].2.movies.contains_key("efish2"));

        // No acquisition by stem alone, via a scene or across other differences.
        assert!(pick(&packs[..2], &expected).is_err());
        assert!(select_with_actors(|s| s == "efish", &packs, &expected, None).is_err());
        for key in ["efish", "main", "map", "efish2"] {
            let mut wrong = expected.clone();
            wrong.insert(key.into(), "unknown".into());
            assert!(pick(&packs, &wrong).is_err());
        }
        for key in ["efish", "main"] {
            let mut incomplete = expected.clone();
            incomplete.remove(key);
            assert!(pick(&packs, &incomplete).is_err());
        }
        packs[1].2.movies.insert("efish2".into(), "local".into());
        let offer = pick(&packs, &expected).unwrap_err().downcast::<PackPreview>().unwrap();
        assert_eq!(offer.differing, ["efish2"]);
        packs[1].2.movies.remove("efish2");
        assert!(select_with_actors(|_| true, &packs, &expected, Some(&offer)).is_err());
        let mut tie = packs[1].clone();
        tie.2.movies.insert("sky".into(), "another".into());
        packs.push(tie);
        assert!(pick(&packs, &expected).is_err());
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
        let offer = err.downcast_ref::<PackPreview>().unwrap();
        assert_eq!(offer.matched, 2);
        assert_eq!(offer.label, "Base + Mod");
        assert_eq!(select(&packs, &expected, Some(offer)).unwrap().1.movies["main"], "mod-main");
        assert_eq!(expected["main"], "edited");
        packs[1].2.movies.insert("sky".into(), "different".into());
        assert!(select(&packs, &expected, Some(offer)).unwrap_err().is::<PackPreview>());
        packs[1].2.movies.remove("sky");
        expected.insert("main".into(), "other-edit".into());
        assert!(select(&packs, &expected, Some(offer)).unwrap_err().is::<PackPreview>());
        expected.insert("main".into(), "mod-main".into());
        assert!(select(&packs, &expected, None).is_ok());
        assert!(select(&packs, &expected, Some(offer)).is_err());
    }

    #[test]
    fn preview_rejects_missing_ambiguous_or_entirely_unmatched_sets() {
        let mut base = index(&[("main","a"),("level","b")]);
        base.font = Some("font".into());
        base.labels = Some("text".into());
        let mut packs = vec![("Base".into(), true, base)];
        let rejects = |packs: &[_], rows: &[(&str, &str)]| {
            assert!(!select(packs, &index(rows).movies, None).unwrap_err().is::<PackPreview>());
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

    #[test]
    fn map_restocks_and_other_edits_are_listed_and_require_fresh_consent() {
        let mut base = index(&[("main","a"),("map","b"),("player","p"),("stage","s")]);
        base.font = Some("font".into());
        base.labels = Some("text".into());
        let packs = vec![("Base".into(), true, base.clone())];
        let mut expected = base.movies.clone();
        expected.insert("map".into(), "restock".into());
        let first = select(&packs, &expected, None).unwrap_err().downcast::<PackPreview>().unwrap();
        assert_eq!(first.differing, ["map"]);
        assert!(first.to_string().contains("map.pak"));
        assert!(select(&packs, &expected, Some(&first)).is_ok());
        expected.insert("main".into(), "killbind".into());
        expected.insert("player".into(), "changed".into());
        let changed = select(&packs, &expected, Some(&first)).unwrap_err().downcast::<PackPreview>().unwrap();
        assert_eq!(changed.matched, 1);
        assert_eq!(changed.differing, ["main","map","player"]);
        assert!(select(&packs, &expected, None).is_err());
        assert!(select(&packs, &expected, Some(&changed)).is_ok());
        expected.remove("main");
        assert!(select(&packs, &expected, None).unwrap_err().is::<PackPreview>());
        expected.insert("missing".into(), "no-movie".into());
        assert!(!select(&packs, &expected, None).unwrap_err().is::<PackPreview>());
    }

    #[test]
    fn an_exact_mod_takes_priority_over_an_approved_preview() {
        let mut base = index(&[("main","a"),("map","b")]);
        base.font = Some("font".into());
        base.labels = Some("text".into());
        let mut packs = vec![("Base".into(), true, base)];
        let expected = index(&[("main","a"),("map","edited")]).movies;
        let approved = select(&packs, &expected, None).unwrap_err().downcast::<PackPreview>().unwrap();
        packs.push(("Restock".into(), false, index(&[("map","edited")])));
        assert_eq!(select(&packs, &expected, None).unwrap().0, "Base + Restock");
        assert!(select(&packs, &expected, Some(&approved)).is_err());
    }
}
