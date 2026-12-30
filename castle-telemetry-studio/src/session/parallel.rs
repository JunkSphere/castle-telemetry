//! Read compact blocks in order. Parse in parallel, and always commit in
//! file order. Each worker owns at most one outstanding batch.
use super::*;
use std::{
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
};
#[derive(Default)]
struct Batch {
    bytes: Vec<u8>,
    lines: Vec<(u64, usize, usize)>,
    rows: Vec<(u64, u32, Value)>,
}
// Native display pages often account for most of the logical byte count.
// Validate the full row, but do not allocate its hex payload when indexing.
// Any new key or layout goes through the generic reader, preserving discovery.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Page<'a> {
    event: &'a str,
    context: u32,
    tick: u64,
    #[serde(default, deserialize_with = "present")]
    qpc: Option<u64>,
    #[serde(rename = "nodes")]
    _nodes: &'a str,
    #[serde(default, borrow, deserialize_with = "present")]
    colours: Option<&'a str>,
    seq: u64,
    #[serde(rename = "flags")]
    _flags: u32,
    #[serde(rename = "thread")]
    _thread: u32,
    #[serde(default, deserialize_with = "present")]
    uid: Option<u64>,
    #[serde(rename = "first")]
    _first: u32,
}

// Numeric property writes contain many small, nested arrays. Validate the
// native tuple format without allocating a JSON tree for every change.
// Strings, object references, missing values and new shapes take the full path.
type NumericWrite<'a> = (u64, u64, u64, &'a str, [u32; 2], [u32; 2]);

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NumericWrites<'a> {
    event: &'a str,
    seq: u64,
    context: u32,
    tick: u64,
    qpc: u64,
    #[serde(rename = "thread")]
    _thread: u32,
    #[serde(rename = "flags")]
    _flags: u32,
    #[serde(borrow)]
    changes: Vec<NumericWrite<'a>>,
}

// An omitted key is distinct from an explicit null. Unknown shapes,
// including nulls, must go through the ordinary JSON field discovery.
fn present<'de, D, T>(input: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(input).map(Some)
}

// Each worker discovers every field on the first page of each shape. Later
// pages with the same keys can borrow the artwork strings while indexing.
#[derive(Default)]
struct PageLayouts([u8; 4]);

impl PageLayouts {
    fn seen(&mut self, page: &Page<'_>) -> bool {
        let event = match page.event {
            "display_tree" => 0,
            "screen_tree" => 1,
            "visual_tree" => 2,
            "vm_tree" => 3,
            _ => return false,
        };
        let layout = u8::from(page.uid.is_some())
            | (u8::from(page.colours.is_some()) << 1)
            | (u8::from(page.qpc.is_some()) << 2);
        let flag = 1u8 << layout;
        let seen = self.0[event] & flag != 0;
        self.0[event] |= flag;
        seen
    }
}

// Native effect records dominate busy scenes. Validate this one scalar
// schema and keep only the timeline and slot keys during the index pass.
// First use of every field combination takes the general path for discovery.
// Queries always read the complete source row. Extra fields fall back too.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Axes<'a> {
    #[serde(borrow)]
    x: Component<'a>,
    #[serde(borrow)]
    y: Component<'a>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Component<'a> {
    status: &'a str,
    raw_bits: &'a str,
    r#type: u32,
    value: f64,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Effect<'a> {
    event: &'a str,
    seq: u64,
    qpc: u64,
    thread: u64,
    context: u32,
    tick: u64,
    flags: u32,
    role: &'a str,
    slot: u64,
    object: &'a str,
    allocation_cookie: u32,
    uid: u64,
    properties: Axes<'a>,
    frame: u16,
    frames: u16,
    x_scale: f64,
    y_scale: f64,
    facing: &'a str,
    display_depth: i64,
    display_visible: bool,
    fx_label: &'a str,
    display_critical: Option<bool>,
    body_frame: Option<f64>,
    body_frames: Option<f64>,
    child_frame: Option<f64>,
    child_frames: Option<f64>,
    inner_frame: Option<f64>,
    inner_frames: Option<f64>,
    spin_frame: Option<f64>,
    spin_frames: Option<f64>,
    laser_frame: Option<f64>,
    laser_frames: Option<f64>,
    body_x_scale: Option<f64>,
    body_y_scale: Option<f64>,
    body_offset_x: Option<f64>,
    body_offset_y: Option<f64>,
    body_rotation: Option<f64>,
    display_number: Option<f64>,
}
impl Effect<'_> {
    fn layout(&self) -> u32 {
        [
            self.body_frame.is_some(),
            self.body_frames.is_some(),
            self.child_frame.is_some(),
            self.child_frames.is_some(),
            self.inner_frame.is_some(),
            self.inner_frames.is_some(),
            self.spin_frame.is_some(),
            self.spin_frames.is_some(),
            self.laser_frame.is_some(),
            self.laser_frames.is_some(),
            self.body_x_scale.is_some(),
            self.body_y_scale.is_some(),
            self.body_offset_x.is_some(),
            self.body_offset_y.is_some(),
            self.body_rotation.is_some(),
            self.display_number.is_some(),
            self.display_critical.is_some(),
        ]
        .into_iter()
        .fold(0, |a, b| a * 2 + u32::from(b))
    }
}
impl Batch {
    fn parse(&mut self, fields: &mut Fields, pages: &mut PageLayouts) -> Result<()> {
        self.rows.clear();
        for &(off, start, end) in &self.lines {
            let slice = &self.bytes[start..end];
            // The first complete row discovers every field. Later rows only
            // need timing and location here. Tick details use the original bytes.
            if slice.starts_with(b"{\"event\":\"attribute_writes\",")
                && slice.len() <= 8192
                && let Ok(row) = serde_json::from_slice::<NumericWrites<'_>>(slice)
                && !row.changes.is_empty()
                && std::mem::replace(&mut fields.numeric_writes_seen, true)
            {
                let v = serde_json::json!({"event": row.event, "seq": row.seq,
                    "context": row.context, "tick": row.tick, "qpc": row.qpc});
                self.rows.push((off, (end - start) as u32, v));
                continue;
            }
            if (slice.starts_with(b"{\"event\":\"display_tree\",")
                || slice.starts_with(b"{\"event\":\"visual_tree\",")
                || slice.starts_with(b"{\"event\":\"screen_tree\",")
                || slice.starts_with(b"{\"event\":\"vm_tree\","))
                && let Ok(page) = serde_json::from_slice::<Page<'_>>(slice)
                && pages.seen(&page)
            {
                let mut v = serde_json::json!({"event":page.event,"seq":page.seq,"context":page.context,"tick":page.tick});
                if let Some(qpc) = page.qpc {
                    v["qpc"] = qpc.into();
                }
                self.rows.push((off, (end - start) as u32, v));
                continue;
            }
            if slice.starts_with(b"{\"event\":\"entity\",")
                && memchr::memmem::find(&slice[..slice.len().min(180)], b"\"role\":\"fx\",")
                    .is_some()
                && memchr::memmem::find(slice, b":null").is_none()
                && let Ok(f) = serde_json::from_slice::<Effect<'_>>(slice)
                && f.role == "fx"
                && f.properties.x.status == "ok"
                && f.properties.y.status == "ok"
                && !fields.fx_seen.insert(f.layout())
            {
                // Preserve the visual identity even after this layout was seen.
                // Distinct mod labels can use identical compact FX schemas.
                let mut v = serde_json::json!({"event":"entity","seq":f.seq,"context":f.context,"tick":f.tick,"qpc":f.qpc,"role":"fx","uid":f.uid,"slot":f.slot,"fx_label":f.fx_label});
                if let Some(number) = f.display_number {
                    v["display_number"] = number.into();
                }
                if f.fx_label.trim().is_empty() {
                    v["frame"] = f.frame.into();
                    v["frames"] = f.frames.into();
                }
                self.rows.push((off, (end - start) as u32, v));
                continue;
            }
            let v: Value = serde_json::from_slice(slice)
                .with_context(|| format!("Invalid JSON at logical byte {off}"))?;
            let event = v["event"].as_str().unwrap_or("unknown");
            ensure!(event.len() <= 128, "Invalid event name");
            fields.observe(event, &v);
            self.rows.push((off, (end - start) as u32, v))
        }
        self.bytes.clear();
        self.lines.clear();
        Ok(())
    }
}
struct Worker {
    tx: SyncSender<Batch>,
    rx: Receiver<Result<Batch>>,
}
impl Worker {
    fn collect(&self, visit: &mut impl FnMut(u64, u32, &mut Value) -> Result<()>) -> Result<Batch> {
        let mut b = self.rx.recv().context("Index worker stopped")??;
        for (off, len, v) in &mut b.rows {
            visit(*off, *len, v)?
        }
        Ok(b)
    }
}
pub(super) fn scan(
    c: &mut Container,
    fields: &mut Fields,
    visit: impl FnMut(u64, u32, &mut Value) -> Result<()>,
) -> Result<()> {
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(1)
        .min(4);
    scan_with(
        c,
        fields,
        visit,
        if c.lengths[0] < 8 * 1024 * 1024 {
            0
        } else {
            workers
        },
    )
}
fn scan_with(
    c: &mut Container,
    fields: &mut Fields,
    mut visit: impl FnMut(u64, u32, &mut Value) -> Result<()>,
    workers: usize,
) -> Result<()> {
    if workers == 0 {
        return c.visit_json(|off, len, mut v| {
            fields.observe(v["event"].as_str().unwrap_or("unknown"), &v);
            visit(off, len, &mut v)
        });
    }
    thread::scope(|scope| -> Result<()> {
        let mut jobs = vec![];
        let mut pool = vec![];
        let skip_discovery = fields.skip_discovery;
        for i in 0..workers {
            let (tx, input) = sync_channel::<Batch>(1);
            let (output, rx) = sync_channel(1);
            jobs.push(
                thread::Builder::new()
                    .name(format!("record-reader-{i}"))
                    .spawn_scoped(scope, move || {
                        let mut paths = Fields { skip_discovery, ..Fields::default() };
                        let mut pages = PageLayouts::default();
                        for mut b in input {
                            let result = b.parse(&mut paths, &mut pages).map(|()| b);
                            if output.send(result).is_err() {
                                break;
                            }
                        }
                        paths.names
                    })?,
            );
            pool.push(Worker { tx, rx });
        }
        let mut batch = Batch::default();
        let mut issued = 0;
        let mut dispatch = |b: &mut Batch| -> Result<()> {
            let w = &pool[issued % workers];
            let mut free = if issued >= workers {
                w.collect(&mut visit)?
            } else {
                Batch::default()
            };
            // Return parsed rows to the worker that allocated them. Its next
            // parse clears them in parallel with indexing, instead of making
            // the ordered reader free every nested JSON allocation.
            std::mem::swap(&mut b.bytes, &mut free.bytes);
            std::mem::swap(&mut b.lines, &mut free.lines);
            w.tx.send(free)
                .map_err(|_| anyhow::anyhow!("Reader closed"))?;
            issued += 1;
            Ok(())
        };
        c.visit_lines(|off, line| {
            if !batch.lines.is_empty()
                && (batch.bytes.len() + line.len() > 192 * 1024 || batch.lines.len() >= 2048)
            {
                dispatch(&mut batch)?
            }
            let pos = batch.bytes.len();
            batch.bytes.extend_from_slice(line);
            batch.lines.push((off, pos, batch.bytes.len()));
            Ok(())
        })?;
        if !batch.lines.is_empty() {
            dispatch(&mut batch)?
        }
        for i in issued.saturating_sub(workers)..issued {
            pool[i % workers].collect(&mut visit)?;
        }
        drop(pool);
        for job in jobs {
            for name in job.join().map_err(|_| anyhow::anyhow!("Parser stopped"))? {
                if fields.names.len() > 8192 {
                    break;
                }
                fields.names.insert(name);
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn push(batch: &mut Batch, line: &str) {
        let start = batch.bytes.len();
        batch.bytes.extend_from_slice(line.as_bytes());
        batch.lines.push((start as u64, start, batch.bytes.len()));
    }

    #[test]
    fn numeric_writes_discover_fields_and_keep_other_layouts_intact() {
        let mut fields = Fields::default();
        let mut pages = PageLayouts::default();
        let mut batch = Batch::default();
        let prefix = r#"{"event":"attribute_writes","seq":1,"tick":2,"context":3,"qpc":4,"thread":5,"flags":0,"changes":"#;
        let changes = r#"[[1,2,3,"x",[16,0],[16,4294967295]]]"#;
        let native = format!("{prefix}{changes}}}");
        push(&mut batch, &native);
        push(&mut batch, &native);
        batch.parse(&mut fields, &mut pages).unwrap();
        let original = serde_json::from_str::<Value>(&native).unwrap();
        assert_eq!(batch.rows[0].2, original);
        assert!(fields.names.contains("attribute_writes.changes[][][]"));
        let (off, len, indexed) = &batch.rows[1];
        assert_eq!((*off, *len), (native.len() as u64, native.len() as u32));
        assert_eq!(indexed, &serde_json::json!({"event":"attribute_writes","seq":1,"tick":2,"context":3,"qpc":4}));
        for row in [
            native.replace("[16,0]", "null"),
            native.replace("[16,0]", r#"[4,6,"name",1]"#),
            native.replace("[16,0]", "[5,6,7,8]"),
            native.replace(changes, "[]"),
            native.replace("\"flags\":0", "\"flags\":0,\"extra\":42"),
        ] {
            push(&mut batch, &row);
            batch.parse(&mut fields, &mut pages).unwrap();
            assert_eq!(batch.rows[0].2, serde_json::from_str::<Value>(&row).unwrap());
        }
        assert!(fields.names.contains("attribute_writes.extra"));
        push(&mut batch, &native[..native.len()-1]);
        assert!(batch.parse(&mut fields, &mut pages).is_err());
    }

    #[test]
    fn borrowed_pages_preserve_optional_keys_discovery_and_timing() {
        let mut fields = Fields::default();
        let mut pages = PageLayouts::default();
        let mut batch = Batch::default();
        for event in ["display_tree", "screen_tree", "visual_tree", "vm_tree"] {
            for flags in 0..8 {
                let uid = if flags & 1 != 0 { r#","uid":42"# } else { "" };
                let colours = if flags & 2 != 0 { r#","colours":"ffaacc""# } else { "" };
                let qpc = if flags & 4 != 0 { r#","qpc":97"# } else { "" };
                let line = format!(
                    r#"{{"event":"{event}","seq":1,"context":2,"tick":3,"thread":4,"flags":0,"first":0,"nodes":"00"{uid}{colours}{qpc}}}"#
                );
                push(&mut batch, &line);
                batch.parse(&mut fields, &mut pages).unwrap();
                let first = serde_json::from_str::<Value>(&line).unwrap();
                assert_eq!(batch.rows[0].2, first);
                for key in first.as_object().unwrap().keys() {
                    assert!(fields.names.contains(&format!("{event}.{key}")));
                }
                push(&mut batch, &line);
                batch.parse(&mut fields, &mut pages).unwrap();
                let (offset, len, row) = &batch.rows[0];
                assert_eq!((*offset, *len), (0, line.len() as u32));
                assert!(row.get("nodes").is_none() && row.get("colours").is_none());
                for key in ["event", "seq", "tick", "context", "qpc"] {
                    assert_eq!(row.get(key), first.get(key));
                }
            }
        }
    }

    #[test]
    fn unfamiliar_or_malformed_pages_keep_generic_reader_behaviour() {
        let mut fields = Fields::default();
        let mut pages = PageLayouts([u8::MAX; 4]);
        let mut batch = Batch::default();
        let prefix = r#"{"event":"display_tree","seq":1,"context":2,"tick":3,"thread":4,"flags":0,"first":0"#;
        for suffix in [
            r#"}"#,
            r#","nodes":"00","qpc":null}"#,
            r#","nodes":"00","uid":null}"#,
            r#","nodes":"00","colours":null}"#,
            r#","nodes":"00","colours":[1,2]}"#,
            r#","nodes":"00","colours":"ff","qpc":-1}"#,
            r#","nodes":"00","future":{"value":17}}"#,
        ] {
            let line = format!("{prefix}{suffix}");
            push(&mut batch, &line);
            batch.parse(&mut fields, &mut pages).unwrap();
            assert_eq!(batch.rows[0].2, serde_json::from_str::<Value>(&line).unwrap());
        }
        assert!(fields.names.contains("display_tree.future.value"));
        push(&mut batch, prefix);
        assert!(batch.parse(&mut fields, &mut pages).is_err());
    }

    fn run(path: &Path, workers: usize) -> (u64, u64, u64, usize) {
        let mut c = Container::open(path).unwrap();
        let mut fields = Fields::default();
        let mut result = (0u64, 0u64, 0u64, 0);
        scan_with(
            &mut c,
            &mut fields,
            |off, n, v| {
                assert_eq!(off, result.1);
                result.1 += u64::from(n);
                result.0 += 1;
                result.2 = result
                    .2
                    .wrapping_mul(31)
                    .wrapping_add(v["seq"].as_u64().unwrap_or_default());
                Ok(())
            },
            workers,
        )
        .unwrap();
        result.3 = fields.names.len();
        result
    }
    #[test]
    fn repeated_fx_layout_retains_each_visual_type() {
        let axis = serde_json::json!({"status":"ok","raw_bits":"00","type":4,"value":1.0});
        let row = serde_json::json!({
            "seq":4,"qpc":1,"thread":1,"context":5,"tick":4,"flags":0,
            "slot":3,"object":"0x1","allocation_cookie":9,"uid":7,
            "properties":{"x":axis,"y":axis},"frame":12,"frames":250,
            "x_scale":1.0,"y_scale":1.0,"facing":"left","display_depth":23,
            "display_visible":true
        });
        let mut batch = Batch::default();
        for name in ["first", "second", "damage_val", ""] {
            let line = format!(
                r#"{{"event":"entity","role":"fx","fx_label":"{name}",{}"#,
                &row.to_string()[1..]
            );
            let start = batch.bytes.len();
            batch.bytes.extend_from_slice(line.as_bytes());
            batch.lines.push((start as u64, start, batch.bytes.len()));
        }
        let mut fields = Fields::default();
        batch.parse(&mut fields, &mut PageLayouts::default()).unwrap();
        assert_eq!(fields.fx_seen.len(), 1);
        assert!(batch.rows[1].2.get("object").is_none());
        assert_eq!(visual_type(&batch.rows[1].2, &Value::Null), "FX · second");
        assert_eq!(visual_group(&batch.rows[2].2, &Value::Null), "damage");
        assert_eq!(
            visual_type(&batch.rows[3].2, &Value::Null),
            "Unlabelled FX · root 12/250"
        );
    }
    #[test]
    fn retained_metadata_survives_reusing_the_same_worker() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("metadata.jsonl");
        let out = dir.path().join("metadata.cctlog");
        let mut lines =
            String::from("{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":10000000}\n");
        for n in 0..4 {
            use std::fmt::Write;
            writeln!(lines, r#"{{"event":"actor_source","data":{{"id":{n}}}}}"#).unwrap();
            // Force another batch before the next retained row.
            lines.push_str(&"{\"event\":\"case\",\"payload\":[1,2,3]}\n".repeat(2048));
        }
        std::fs::write(&json, lines).unwrap();
        crate::container::convert(&json, None, &out).unwrap();
        for workers in [0, 1, 2] {
            let mut metadata = Vec::new();
            let mut c = Container::open(&out).unwrap();
            let mut fields = Fields::default();
            scan_with(&mut c, &mut fields, |_, _, v| {
                if v["event"] == "actor_source" {
                    metadata.push(v.take());
                }
                Ok(())
            }, workers).unwrap();
            assert_eq!(metadata.len(), 4);
            for (id, row) in metadata.iter().enumerate() {
                assert_eq!(row["data"]["id"], id);
            }
            assert!(fields.names.contains("actor_source.data.id"));
        }
    }
    #[test]
    fn parallel_scan_preserves_offsets_fields_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("test.jsonl");
        let out = dir.path().join("test.cctlog");
        let mut lines =
            String::from("{\"event\":\"session\",\"schema\":1,\"qpc_frequency\":10000000}\n");
        for i in 0..21000 {
            use std::fmt::Write;
            if i % 3 == 0 {
                writeln!(lines,"{{\"event\":\"display_tree\",\"context\":5,\"tick\":4,\"qpc\":2,\"thread\":9,\"flags\":0,\"first\":0,\"nodes\":\"00\",\"seq\":{i}}}").unwrap();
                continue;
            }
            writeln!(
                lines,
                "{{\"event\":\"case\",\"seq\":{i},\"value\":{{\"attribute{}\":{i}}}}}",
                i % 163
            )
            .unwrap();
        }
        std::fs::write(&json, lines).unwrap();
        crate::container::convert(&json, None, &out).unwrap();
        let baseline = run(&out, 0);
        assert_eq!(baseline.0, 21001);
        for n in [1, 2, 4] {
            assert_eq!(run(&out, n), baseline)
        }
    }
    #[test]
    #[ignore = "Set CT_BENCH_LOG to a recording for parser timing"]
    fn compare_parsers() {
        let p = std::path::PathBuf::from(std::env::var_os("CT_BENCH_LOG").unwrap());
        let mut previous = None;
        for n in [0, 4, 4, 0] {
            let start = std::time::Instant::now();
            let result = run(&p, n);
            println!("{n} workers {:?} {:?}", start.elapsed(), result);
            if let Some(r) = previous {
                assert_eq!(result, r)
            }
            previous = Some(result);
        }
    }
}
