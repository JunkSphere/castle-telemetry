//! Local, read-only extraction for Steam NREC level and map assets.
mod actors;
mod aliases;
mod auto;
pub(crate) mod locale;
mod playback;
mod installed;
pub mod cache;
pub use installed::{PackPreview, from_packs, preview as preview_from_packs};
mod folder_check;
pub use folder_check::{FolderCheck, check_folder, embed_checked};
pub use playback::Playback;
mod screen_font;
pub use screen_font::{ScreenFont, refresh_text};
mod locate;
mod motion;
pub mod scripts;
pub mod rules;
mod work;
pub use auto::{Report, default_data, embed, finish, on_first_open, ready_path};
mod bits;
mod movie;
pub use movie::world::{Colour, FieldLabel, Guide, GuideKind, MaskGroup, Placement, World};
mod pak;
mod render;
mod shapes;
mod text;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    #[test]
    #[ignore = "Run with CT_PAK_TEST pointing to local data containing test PAKs"]
    fn local_geometry() {
        let root = PathBuf::from(std::env::var_os("CT_PAK_TEST").expect("CT_PAK_TEST"));
        let mut count = 0;
        let mut folders = vec![root.join("levels"), root.join("game")];
        while let Some(sub) = folders.pop() {
            for f in fs::read_dir(sub).unwrap().flatten() {
                let p = f.path();
                if p.is_symlink() {
                    continue;
                }
                if p.is_dir() {
                    folders.push(p);
                    continue;
                }
                if p.extension().is_none_or(|e| e != "pak") {
                    continue;
                }
                let name = p.file_stem().unwrap().to_str().unwrap();
                let result = (|| -> anyhow::Result<()> {
                    let body = pak::decode(&fs::read(&p)?)?;
                    let m = movie::Movie::parse(&body)?;
                    let view = m.view()?;
                    let s = m.geometry(view, name)?;
                    eprintln!(
                        "{} id {} frame {} map {} lines {} points {}",
                        name,
                        view.id,
                        view.frame + 1,
                        view.map,
                        s.lines.len(),
                        s.points.len()
                    );
                    if let Some(dir) = std::env::var_os("CT_PAK_RESULTS") {
                        let dir = PathBuf::from(dir);
                        fs::write(dir.join(format!("{name}.json")), serde_json::to_vec(&s)?)?;
                        let image = render::render(&m, view, 2_100_000)?;
                        eprintln!(
                            "{name} {:?} {} bytes {:?} {:?}",
                            image.size,
                            image.png.len(),
                            image.rect,
                            image.warnings
                        );
                        fs::write(dir.join(format!("{name}.png")), image.png)?;
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    eprintln!("{name} ERROR {e:#}");
                    count += 1;
                }
            }
        }
        assert_eq!(count, 0);
    }
}

#[cfg(test)]
mod actor_tests {
    use super::*;
    use std::{fs, path::PathBuf};
    #[test]
    #[ignore = "Set CT_MAIN to a local MAIN PAK and CT_PAK_RESULTS to an output directory"]
    fn inspect_portraits() -> anyhow::Result<()> {
        let p = PathBuf::from(std::env::var_os("CT_MAIN").unwrap());
        let out = PathBuf::from(std::env::var_os("CT_PAK_RESULTS").unwrap());
        let body = pak::decode(&fs::read(p)?)?;
        let m = movie::Movie::for_actors(&body)?;
        let id = m.portraits()?;
        for frame in [2, 7, 18, 26, 102, 107, 118, 126] {
            if let Ok(png) = render::sprite(&m, id, frame - 1, 160) {
                eprintln!(
                    "Portrait {id}, frame {frame} {:?} {} bytes",
                    png.size,
                    png.png.len()
                );
                fs::write(out.join(format!("helmet-{frame}.png")), png.png)?;
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "Set CT_GAME_DATA to the mod data folder and CT_PAK_RESULTS to a scratch directory"]
    fn inspect_characters() -> anyhow::Result<()> {
        use render::Outfit;
        let game = PathBuf::from(std::env::var_os("CT_GAME_DATA").unwrap()).join("game");
        let out = PathBuf::from(std::env::var_os("CT_PAK_RESULTS").unwrap());
        let body = pak::decode(&fs::read(game.join("player.pak"))?)?;
        let m = movie::Movie::for_actors(&body)?;
        let mut hashes = Vec::new();
        for (helmet, emblem, shield, weapon, beefy) in [
            (2, 2, 2, 6, false),
            (2, 2, 2, 64, false),
            (26, 26, 26, 14, true),
            (26, 26, 26, 33, true),
            (7, 7, 5, 64, false),
            (18, 10, 10, 6, true),
        ] {
            let outfit = Outfit {
                helmet,
                emblem,
                shield,
                weapon,
                beefy,
                ..Default::default()
            };
            let png = render::dressed(&m, outfit, 176)?;
            eprintln!(
                "{outfit:?} {:?} {:?} {} bytes",
                png.size,
                png.rect,
                png.png.len()
            );
            fs::write(out.join(format!("pose-{helmet}-{weapon}.png")), &png.png)?;
            hashes.push(png.png);
        }
        assert_ne!(hashes[0], hashes[1]);
        assert_eq!(hashes[2], hashes[3]);
        for name in ["ebarboss2", "ewarmach2", "etroll", "etrollx"] {
            if let Ok(bytes) = fs::read(game.join(format!("{name}.pak"))) {
                let body = pak::decode(&bytes)?;
                let m = movie::Movie::for_actors(&body)?;
                let mut found = false;
                for label in ["stand", "idle", "walk", "normal"] {
                    if let Some(i) = m.pose(label) {
                        let png = render::sprite(&m, 0, i, 240)?;
                        eprintln!(
                            "{name} {label} {} {:?} {:?} {} bytes",
                            i + 1,
                            png.size,
                            png.rect,
                            png.png.len()
                        );
                        fs::write(out.join(format!("{name}-{label}.png")), png.png)?;
                        found = true;
                        break;
                    }
                }
                assert!(found);
            }
        }
        Ok(())
    }
}

// Same shape bodies that vanilla::copy compares after removing a symbol ID.
pub(crate) fn mod_shapes(raw:&[u8])->anyhow::Result<Vec<Vec<u8>>>{
    let data=pak::decode(raw)?;
    // Use the same colour planes as the world renderer. The actor-only
    // reader omits the full-colour backgrounds stored in tag 148.
    let movie = movie::Movie::localised(&data, &Default::default())?;
    Ok(movie.shapes.into_iter().filter_map(|(id,s)|{
        let b=s.bytes.strip_prefix(&id.to_le_bytes()).unwrap_or(&s.bytes);
        (b.len()>=96).then(||b.to_vec())
    }).collect())
}
