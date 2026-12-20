//! Verified vanilla and mod aliases. These attachMovie instance names and loadMovie
//! targets are paired in frame 1 of each listed level or frame 2 of MAIN.
//! Both PAK fingerprints and the observed timeline length must agree.
use super::locate::Target;
use std::collections::BTreeMap;

pub(super) struct Alias {
    pub owner: &'static str,
    owner_hashes: &'static [&'static str],
    pub pak: &'static str,
    pub pak_hash: &'static str,
}
pub(super) fn alias(scene: &str, name: &str, frames: u16) -> Option<Alias> {
    let family = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let a = match (scene, family, frames) {
        ("v_level10", "e_cornboss", 14) if name == family => Alias {
            owner: "v_level10",
            owner_hashes: &["bb8d6f0ba315eec06dae14a9adccdca0d9de8aa76bda04d4cf965724367b91df"],
            pak: "ecorn",
            pak_hash: "a8607e93fd3230e76441bf6318cc0078f910fba3ed43f360390b04f060f47e61",
        },
        ("level10", "e_cornboss", 14) if name == family => Alias {
            owner: "level10",
            owner_hashes: &["5dee0a0a512b3fe914b10ba3b2b8c22bbde404a71aff1d86ced45b15ea7e8b64"],
            pak: "ecorn",
            pak_hash: "81c618609615b4ad94aff06862199e11918152a6e37efbcdae97bd48fd1fa42c",
        },
        ("level21", "e_poop", 10) => Alias {
            owner: "level21",
            owner_hashes: &["7d48991b6bc0253d4171424a1b766ad21f7ea86647f2e4b8eaacb0a80c7d8c56"],
            pak: "ebatboss",
            pak_hash: "9d586376de61e7b2996e18434a0531cd6ba3b7594c69d5ba9ce65d35c116b65b",
        },
        // Crusades reuses e_boss on each new attack. Its level script binds
        // the same seven-frame efrost2 movie in these verified revisions.
        ("soulflylevel30", "e_boss", 7) if name == family => Alias {
            owner: "soulflylevel30",
            owner_hashes: &[
                "82b76c9b4eb975dd644b29d60742ff94f70586db01d789cd5b7cd7775253f602",
                "72c2c08eb14d953d5ad4ab4644788c9f3576fc419e1acdbc43f3733863d1d3ad",
                "ae426275b1f8a51b25f3a63d28529e0946dc215b2ed657c49994c7bd163f9c6a",
            ],
            pak: "efrost2",
            pak_hash: "3b6303430585cbb1baa75bd500f7e8c7f2f226a91971ca78a0397d541e5071fa",
        },
        ("level51", "e_boss", 7) if name == family => Alias {
            owner: "level51",
            owner_hashes: &["5170513ed9ef5c1da45ff84ed6a30824e78e9d1453fcb2b268f49d6e77391db6"],
            pak: "efrost",
            pak_hash: "733d162725a60e4b5ca6f79fa5e859d47f9c54b96def88f2e98648ffe7d1bb14",
        },
        ("level36", "e_boss", 14) if name == family => Alias {
            owner: "level36",
            owner_hashes: &["ef856f018f7f82669b5fe2f49d8df2cd4d32132778a6614cd0abc26244de71ed"],
            pak: "ecyclops",
            pak_hash: "3c95cec57380a543276af4338242fa1af9e6bd232a1c41c10d80b10f0f970ac8",
        },
        ("level50", "e_boss", 24) if name == family => Alias {
            owner: "level50",
            owner_hashes: &["7c3d70f9af87649775f1edb04c54b2826256466eca2316c46f9b4c6acc318ef1"],
            pak: "ewizard",
            pak_hash: "99a2d4a1292e8786678a123535f449dd727d62f07a965b86e8c73a5a03651e58",
        },
        ("level53", "e_boss", 6) if name == family => Alias {
            owner: "level53",
            owner_hashes: &["75eb0191bb2065079590662b6fe4d89d93f3f5e29218d14277af6033b71bf70b"],
            pak: "epainter",
            pak_hash: "2e1e9b19c68ee5d3d07aa777b3a084c64233efa3baf41c67aa5247bc248e5c3c",
        },
        ("level55", "e_boss", 12) if name == family => Alias {
            owner: "level55",
            owner_hashes: &["27547fd04ffac1130ebef89b2111d47f6bbe825511baf32372b7a4eb3c9a927c"],
            pak: "eundead",
            pak_hash: "b651c2d72f7ef7a3ac742aa09b6d641d3f973cfc9871843605f1f940686b416d",
        },
        (_, "e_scorpion", 8) => Alias {
            owner: "main",
            owner_hashes: &["94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96"],
            pak: "escorp",
            pak_hash: "1d3bc618b183a26826e3a718eff7bb87e4726a8171d575db92d1fad8c1f3f8c3",
        },
        (_, "ufo", 7) => Alias {
            owner: "main",
            owner_hashes: &["94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96"],
            pak: "ufo",
            pak_hash: "962bb8fa5cea77f336dc1479fe7d374b46d04808ecbe21c59ad35ba90c6b00e5",
        },
        _ => return None,
    };
    Some(a)
}
// Bossr 2.0. These level scripts explicitly load le*.swf, even where a
// vanilla file exists under the recorder's inferred e*.pak name. Fish and
// slime are spawned via a helper. Require the recorded pool family and a
// matching named body placement as well as both movie hashes in that case.
// No MAIN or map version is inferred from a matching level.
pub(super) fn bossr(
    scene: &str,
    name: &str,
    pool: &str,
    pose: super::motion::Frame,
) -> Option<Alias> {
    if pose.root == 0 || pose.root > pose.total || pose.body > pose.duration {
        return None;
    }
    let family = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let body = (pose.root, pose.duration);
    let a = match (scene, family, pose.total) {
        ("level64", "e_warmach", 7) if name == family => Alias {
            owner: "level64",
            owner_hashes: &["a5d98ae44e227ac9fd5a6d61d531f8320f13ae670fa1bb3c6c755c75cd82f5b1"],
            pak: "lewarmach",
            pak_hash: "e212ab4f854281e4876eefc34ac92062e283352ae09c4ff14c27745e13423690",
        },
        ("level65", "e_barboss", 24) if name == family => Alias {
            owner: "level65",
            owner_hashes: &["06f46aa10617bc66388560a4a85181db80be9a1cc8c7f6930ebaf7a43ba3718a"],
            pak: "lebarboss",
            pak_hash: "5439aaedb3399edb75dbda67788184cd8679e3924f7f8b82a269fd2fa229f6da",
        },
        ("level66", "e_troll", 34) => Alias {
            owner: "level66",
            owner_hashes: &["a74935841ec91994d4bbcef6c6a3812df585cf8ec3ed79df3d369693c9bcbd75"],
            pak: "letroll",
            pak_hash: "658223166a666b920e1fa493500b3852c3d08839b8e2be7261c7688111fc6960",
        },
        ("level66", "e_trollx", 55) => Alias {
            owner: "level66",
            owner_hashes: &["a74935841ec91994d4bbcef6c6a3812df585cf8ec3ed79df3d369693c9bcbd75"],
            pak: "letrollx",
            pak_hash: "fb0ff6b4e78226187d74eacefdecc44d043ffcce8b04b49f9846cc5ca9e2cb4e",
        },
        ("level70", "le_fish", 13)
            if pool == family && pose.body > 0
                && matches!(body, (2, 9) | (3..=5, 8) | (6, 12) | (11, 48) | (13, 90)) => Alias {
            owner: "level70",
            owner_hashes: &["fe98e82ac417a550ea0efd1859a3a315a189f9b49e9821ecc87a58244a537040"],
            pak: "lefish",
            pak_hash: "b0e7529429db67baf7573eb3703fcb62c5efa1b691ac2f5bdcd50728c41cd737",
        },
        ("level71", "e_batboss", 10) if name == family => Alias {
            owner: "level71",
            owner_hashes: &["c03892fb6487e63deb15fe47f46953a08b89a4baa5e48ce3587a351fed7e3927"],
            pak: "lebatboss",
            pak_hash: "34d2a0bee3d94eecc72fef04f1c9db7b79cf1e4a263c6c3899b921aeaa4a639e",
        },
        ("level71", "e_poop", 10) => Alias {
            owner: "level71",
            owner_hashes: &["c03892fb6487e63deb15fe47f46953a08b89a4baa5e48ce3587a351fed7e3927"],
            pak: "lebatboss",
            pak_hash: "34d2a0bee3d94eecc72fef04f1c9db7b79cf1e4a263c6c3899b921aeaa4a639e",
        },
        ("level71", "e_bat", 8) => Alias {
            owner: "level71",
            owner_hashes: &["c03892fb6487e63deb15fe47f46953a08b89a4baa5e48ce3587a351fed7e3927"],
            pak: "lebat",
            pak_hash: "1909f5e8082e090c7247b08151ba27570396eff8a571b9cc8205de9fd3aa1c46",
        },
        ("level71", "le_slime", 12)
            if pool == family && pose.body > 0
                && matches!(body, (4, 13) | (5 | 6, 9) | (7 | 9, 7) | (10, 19)) => Alias {
            owner: "level71",
            owner_hashes: &["c03892fb6487e63deb15fe47f46953a08b89a4baa5e48ce3587a351fed7e3927"],
            pak: "leslime",
            pak_hash: "ce8e486c6399613ba347139b93383e165ee8ec6979aa7628b903fb02fbadab19",
        },
        ("level74", "e_boss", 15) if name == family => Alias {
            owner: "level74",
            owner_hashes: &["7a7d807f99c1786d2b92797347f996586e3c7be971de1fa93bc7fa67e2de8a79"],
            pak: "lecyclops",
            pak_hash: "f021e22469cf588095715bfad5b1d80130d11e4583e99d8786b824bce19cc2b1",
        },
        ("level81", "e_cornboss", 14) if name == family => Alias {
            owner: "level81",
            owner_hashes: &["9001ca6207c87c47681a55ec548f5833c73362699e9a53a2863c0b00cc2e5a44"],
            pak: "lecorn",
            pak_hash: "196e667bab0cec56a06dfa40752b0ee692ac8669c768a75ef4e36b5ae69f14c1",
        },
        ("level82", "e_medusa", 6) if name == family => Alias {
            owner: "level82",
            owner_hashes: &["06411824f38b49e3d70a6e5773072ae5c6a26d61706b08872a873a86bca43f4c"],
            pak: "lemedusa",
            pak_hash: "9c121f217e7c4d16470e0933dd67d01e50ea4056f517b6daa024e586913497d4",
        },
        ("level82", "e_snake", 8) => Alias {
            owner: "level82",
            owner_hashes: &["06411824f38b49e3d70a6e5773072ae5c6a26d61706b08872a873a86bca43f4c"],
            pak: "lesnake",
            pak_hash: "e2f2a46655a3014c4d5c26ff176b451de3619cb1a54e48f9ee4e6c4ef1809853",
        },
        ("level83", "e_boss", 8) if name == family => Alias {
            owner: "level83",
            owner_hashes: &["8d461d3c67a0b8192017c9bb744c11695c8603f9fc1914dc11e4c2196a425887"],
            pak: "lefrost",
            pak_hash: "c00729026200dc7d0a7c11ff584307d5558726b22694aabb9ca0f0a71e4fe8f5",
        },
        ("level85", "e_boss", 6) if name == family => Alias {
            owner: "level85",
            owner_hashes: &["9cbd9d12f9327046d146741ecda33e4263313efe41dffe498304e48743ac0d47"],
            pak: "lepainter",
            pak_hash: "73477964c498c32ff4cc32531c25a89ebe8cd37ed007b27fa0b3f71db2b304b1",
        },
        ("level86", "e_boss", 17) if name == family => Alias {
            owner: "level86",
            owner_hashes: &["51d0545f236d906c3ff22e3fc262c890712d0bd90b9a2c18cbe1cbcee953e014"],
            pak: "leundead",
            pak_hash: "861a305d903dff30555d41a5963867d4d5cdfbd25bc5fef82915f52d3ee4ad78",
        },
        ("level88", "e_boss", 25) if name == family => Alias {
            owner: "level88",
            owner_hashes: &["34ac3c14b330cd37835d01f60b29c923af4d0d1cfa9f7eee706e8e0fb3915a30"],
            pak: "lewizard",
            pak_hash: "0d57f3594f3df2510d44177ed15aaf6306bac15bd5c34484de5d232fb6ff8deb",
        },
        _ => return None,
    };
    Some(a)
}

impl Alias {
    pub fn is_bossr(&self) -> bool {
        self.pak.starts_with("le")
    }

    // The recorder probes the instance name. Only these exact, known
    // vanilla probes may coexist with a different script-bound movie.
    pub fn known_probe(&self, stem: &str, source: &Target) -> bool {
        let hash = match (self.pak, stem) {
            ("lewarmach", "ewarmach") => "45f67be3efd94752e3b474d5d672e534c29b90e07fa5574ca8960082cdca3ca4",
            ("lebarboss", "ebarboss") => "962357e3cd76890548b60d8563dbf43c22ff88a1bcf22576237413207798a3e6",
            ("letroll", "etroll") => "8ea913b48ba224c9827dff31f3efc8d1dd03ffb2894b689f10c2b3a2c9e66000",
            ("letrollx", "etrollx") => "22fcdb457391932bd7405ff85b1a9213ecfbbdba012cc0033a4ef7177c2d9526",
            ("lebatboss", "ebatboss") => "9d586376de61e7b2996e18434a0531cd6ba3b7594c69d5ba9ce65d35c116b65b",
            ("lebat", "ebat") => "bd50eb1242962641aecd524c0d47425749eeecd71eef320781e4a2c4ee9ec168",
            ("lemedusa", "emedusa") => "8bd206e82ea37cf5b90cedab439f54aa8140b886af66cf8424f07e9ff97588a6",
            ("lesnake", "esnake") => "569c699edeac385c7ac171aaf2c2ca1f660f97965d0dfab1a4c19192d02578c5",
            _ => return false,
        };
        !source.ambiguous && source.hashes.len() == 1 && source.hashes.contains(hash)
    }
}

pub(super) fn troll_scorpion() -> Alias {
    Alias {
        owner: "main",
        owner_hashes: &["e2c802702fae514de8f9959573a6bd2776bf3184c04b794c72c787d9fc63e84b"],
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
        if self.is_bossr()
            && [owner.get(self.owner), sources.get(self.pak)]
                .into_iter()
                .flatten()
                .any(|t| t.ambiguous || t.substitute || t.unavailable)
        {
            return false;
        }
        owner
            .get(self.owner)
            .is_some_and(|t| t.hashes.len() == 1 && self.owner_hashes.iter().any(|&h| t.hashes.contains(h)))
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
        scenes.insert("level53".into(), target(boss.owner_hashes[0]));
        assert!(boss.confirmed(&scenes, &sources));
        sources.insert("epainter".into(), target("different"));
        assert!(!boss.confirmed(&scenes, &sources));
        assert_eq!(alias("level41", "e_scorpion3", 8).unwrap().pak, "escorp");
    }
}
