use castle_telemetry_studio::{
    assets::{self, Image, Manifest},
    container::{Container, Writer},
    session::Session,
};
use std::fs;

fn png(index: u8) -> Vec<u8> {
    // Grow an otherwise tiny valid PNG with an ignorable ancillary chunk.
    // The payload compresses well, so this fixture needs no game assets.
    let base = include_bytes!("../examples/art/player.png");
    let pos = base.len() - 12;
    let mut data = base[..pos].to_vec();
    data.extend_from_slice(&1_048_576u32.to_be_bytes());
    let start = data.len();
    data.extend_from_slice(b"teSt");
    data.resize(data.len() + 1_048_576, index);
    data.extend_from_slice(&crc32fast::hash(&data[start..]).to_be_bytes());
    data.extend_from_slice(&base[pos..]);
    data
}

#[test]
fn art_larger_than_64_mib_can_be_opened_and_read_in_either_direction() {
    let d = tempfile::tempdir().unwrap();
    let raw = d.path().join("raw.cctlog");
    let mut w = Writer::new(Vec::new()).unwrap();
    w.frame(1,b"{\"event\":\"tick_end\",\"context\":3,\"tick\":1,\"scene\":\"test\"}\n{\"event\":\"stopped\"}\n").unwrap();
    fs::write(&raw, w.finish().unwrap()).unwrap();
    let mut m = Manifest {
        version: 1,
        ..Default::default()
    };
    for i in 0..65u8 {
        let name = format!("{i}.png");
        fs::write(d.path().join(&name), png(i)).unwrap();
        m.images.push(Image {
            id: i.to_string(),
            file: name,
            ..Default::default()
        });
    }
    let spec = d.path().join("art.json");
    fs::write(&spec, serde_json::to_vec(&m).unwrap()).unwrap();
    let output = d.path().join("art.cctlog");
    assets::bundle(&raw, &spec, &output).unwrap();
    let mut s = Session::open(&output, |_| {}).unwrap();
    let art = s.info.assets.as_ref().unwrap();
    assert_eq!(art.sources.len(), 65);
    assert!(s.container.lengths[2] > 64 * 1024 * 1024);
    for i in [64, 0, 30, 1, 64] {
        let hash = &art.image(&format!("0:{i}")).unwrap().sha256;
        assert_eq!(art.load(&mut s.container, hash).unwrap(), png(i));
    }
    assert!(art.load(&mut s.container, "no-such-id").is_err());
    let mut other = Container::open(&raw).unwrap();
    assert!(
        art.load(&mut other, &art.image("0:42").unwrap().sha256)
            .is_err()
    );
}
