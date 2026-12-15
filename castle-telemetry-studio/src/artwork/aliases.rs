//! Verified vanilla and mod aliases. These attachMovie instance names and loadMovie
//! targets are paired in frame 1 of each listed level or frame 2 of MAIN.
//! Both PAK fingerprints and the observed timeline length must agree.
use super::locate::Target;
use std::collections::BTreeMap;

pub(super) struct Alias {
    pub owner: &'static str,
    owner_hash: &'static str,
    pub pak: &'static str,
    pub pak_hash: &'static str,
}
pub(super) fn alias(scene: &str, name: &str, frames: u16) -> Option<Alias> {
    let family = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let a = match (scene, family, frames) {
        ("v_level10", "e_cornboss", 14) if name == family => Alias {
            owner: "v_level10",
            owner_hash: "bb8d6f0ba315eec06dae14a9adccdca0d9de8aa76bda04d4cf965724367b91df",
            pak: "ecorn",
            pak_hash: "a8607e93fd3230e76441bf6318cc0078f910fba3ed43f360390b04f060f47e61",
        },
        ("level10", "e_cornboss", 14) if name == family => Alias {
            owner: "level10",
            owner_hash: "5dee0a0a512b3fe914b10ba3b2b8c22bbde404a71aff1d86ced45b15ea7e8b64",
            pak: "ecorn",
            pak_hash: "81c618609615b4ad94aff06862199e11918152a6e37efbcdae97bd48fd1fa42c",
        },
        ("level21", "e_poop", 10) => Alias {
            owner: "level21",
            owner_hash: "7d48991b6bc0253d4171424a1b766ad21f7ea86647f2e4b8eaacb0a80c7d8c56",
            pak: "ebatboss",
            pak_hash: "9d586376de61e7b2996e18434a0531cd6ba3b7594c69d5ba9ce65d35c116b65b",
        },
        ("level51", "e_boss", 7) if name == family => Alias {
            owner: "level51",
            owner_hash: "5170513ed9ef5c1da45ff84ed6a30824e78e9d1453fcb2b268f49d6e77391db6",
            pak: "efrost",
            pak_hash: "733d162725a60e4b5ca6f79fa5e859d47f9c54b96def88f2e98648ffe7d1bb14",
        },
        ("level36", "e_boss", 14) if name == family => Alias {
            owner: "level36",
            owner_hash: "ef856f018f7f82669b5fe2f49d8df2cd4d32132778a6614cd0abc26244de71ed",
            pak: "ecyclops",
            pak_hash: "3c95cec57380a543276af4338242fa1af9e6bd232a1c41c10d80b10f0f970ac8",
        },
        ("level50", "e_boss", 24) if name == family => Alias {
            owner: "level50",
            owner_hash: "7c3d70f9af87649775f1edb04c54b2826256466eca2316c46f9b4c6acc318ef1",
            pak: "ewizard",
            pak_hash: "99a2d4a1292e8786678a123535f449dd727d62f07a965b86e8c73a5a03651e58",
        },
        ("level53", "e_boss", 6) if name == family => Alias {
            owner: "level53",
            owner_hash: "75eb0191bb2065079590662b6fe4d89d93f3f5e29218d14277af6033b71bf70b",
            pak: "epainter",
            pak_hash: "2e1e9b19c68ee5d3d07aa777b3a084c64233efa3baf41c67aa5247bc248e5c3c",
        },
        ("level55", "e_boss", 12) if name == family => Alias {
            owner: "level55",
            owner_hash: "27547fd04ffac1130ebef89b2111d47f6bbe825511baf32372b7a4eb3c9a927c",
            pak: "eundead",
            pak_hash: "b651c2d72f7ef7a3ac742aa09b6d641d3f973cfc9871843605f1f940686b416d",
        },
        (_, "e_scorpion", 8) => Alias {
            owner: "main",
            owner_hash: "94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96",
            pak: "escorp",
            pak_hash: "1d3bc618b183a26826e3a718eff7bb87e4726a8171d575db92d1fad8c1f3f8c3",
        },
        (_, "ufo", 7) => Alias {
            owner: "main",
            owner_hash: "94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96",
            pak: "ufo",
            pak_hash: "962bb8fa5cea77f336dc1479fe7d374b46d04808ecbe21c59ad35ba90c6b00e5",
        },
        _ => return None,
    };
    Some(a)
}
pub(super) fn troll_scorpion() -> Alias {
    Alias {
        owner: "main",
        owner_hash: "e2c802702fae514de8f9959573a6bd2776bf3184c04b794c72c787d9fc63e84b",
        pak: "escorp",
        pak_hash: "214761fd2faa87627233369b7c03a7f8708440cb24aaad6addf7518c237e79bb",
    }
}
impl Alias {
    pub fn confirmed(
        &self,
        scenes: &BTreeMap<String, Target>,
        sources: &BTreeMap<String, Target>,
    ) -> bool {
        let owner = if self.owner == "main" {
            sources
        } else {
            scenes
        };
        owner
            .get(self.owner)
            .is_some_and(|t| t.hashes.len() == 1 && t.hashes.contains(self.owner_hash))
            && sources.get(self.pak).is_none_or(|t| {
                t.hashes.is_empty() || (t.hashes.len() == 1 && t.hashes.contains(self.pak_hash))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_the_verified_scene_and_timeline_and_reject_a_conflicting_pak() {
        let boss = alias("level53", "e_boss", 6).unwrap();
        assert!(alias("level53", "e_boss", 7).is_none());
        assert!(alias("custom", "e_boss", 6).is_none());
        assert!(alias("level53", "e_boss2", 6).is_none());
        let mut scenes = BTreeMap::new();
        let mut sources = BTreeMap::new();
        assert!(!boss.confirmed(&scenes, &sources));
        let target = |s: &str| Target {
            hashes: std::collections::BTreeSet::from([s.to_owned()]),
            ..Default::default()
        };
        scenes.insert("level53".into(), target(boss.owner_hash));
        assert!(boss.confirmed(&scenes, &sources));
        sources.insert("epainter".into(), target("different"));
        assert!(!boss.confirmed(&scenes, &sources));
        assert_eq!(alias("level41", "e_scorpion3", 8).unwrap().pak, "escorp");
    }
}
