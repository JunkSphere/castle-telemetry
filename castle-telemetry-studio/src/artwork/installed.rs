//! Attach art to the in-memory session without rewriting the recording.
use super::{auto, locate::Target, playback::{Inputs, Playback}};
use crate::{
    assets::{Catalog, Linked},
    container::Container,
    playback_pages::{MovieIndex, Pages},
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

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

pub(super) fn resolve(
    scenes: &BTreeMap<String, Target>,
    sources: &BTreeMap<String, Target>,
) -> Result<(Inputs<'static>, Linked, String)> {
    let expected = fingerprints(scenes, sources)?;
    let mut pages = Pages::installed();
    let (label, index) = choose(&pages.indexes(), &expected)?;
    ensure!(index.font.is_some() && index.labels.is_some(), "The playback pack lacks font or English text resources.");
    let (inputs, links) = Playback::from_index(index, &mut pages)
        .with_context(|| format!("Could not verify the installed resources for {label}"))?;
    let text = format!("{} recorded PAK hashes matched {label}. No game folder was used.", expected.len());
    Ok((inputs, links, text))
}

pub fn from_packs(c: &mut Container, progress: impl FnMut(&str)) -> Result<(Catalog, auto::Report)> {
    ensure!(c.clean && c.lengths[2] == 0, "Open a complete gameplay recording.");
    let builder = auto::prepare(c, Inputs::Installed, true, false, progress)?;
    let links = builder.installed.context("No matching playback resources")?;
    let catalog = Catalog::generated(builder.manifest, builder.blobs, links)?;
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
}
