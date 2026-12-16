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
    qpc: u64,
    #[serde(rename = "nodes")]
    _nodes: &'a str,
    seq: u64,
    #[serde(rename = "flags")]
    _flags: u32,
    #[serde(rename = "thread")]
    _thread: u32,
    #[serde(default, rename = "uid")]
    _uid: Option<u64>,
    #[serde(rename = "first")]
    _first: u32,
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
    fn parse(&mut self, fields: &mut Fields) -> Result<()> {
        self.rows.clear();
        for &(off, start, end) in &self.lines {
            let slice = &self.bytes[start..end];
            if (slice.starts_with(b"{\"event\":\"display_tree\",")
                || slice.starts_with(b"{\"event\":\"visual_tree\",")
                || slice.starts_with(b"{\"event\":\"screen_tree\",")
                || slice.starts_with(b"{\"event\":\"vm_tree\","))
                && let Ok(page) = serde_json::from_slice::<Page<'_>>(slice)
            {
                let key = match page.event {
                    "display_tree" => "display_tree.nodes",
                    "screen_tree" => "screen_tree.nodes",
                    "visual_tree" => "visual_tree.nodes",
                    _ => "vm_tree.nodes",
                };
                if fields.names.contains(key) {
                    let v = serde_json::json!({"event":page.event,"seq":page.seq,"context":page.context,"tick":page.tick,"qpc":page.qpc});
                    self.rows.push((off, (end - start) as u32, v));
                    continue;
                }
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
    fn collect(&self, visit: &mut impl FnMut(u64, u32, Value) -> Result<()>) -> Result<Batch> {
        let mut b = self.rx.recv().context("Index worker stopped")??;
        for (off, len, v) in b.rows.drain(..) {
            visit(off, len, v)?
        }
        Ok(b)
    }
}
pub(super) fn scan(
    c: &mut Container,
    fields: &mut Fields,
    visit: impl FnMut(u64, u32, Value) -> Result<()>,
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
    mut visit: impl FnMut(u64, u32, Value) -> Result<()>,
    workers: usize,
) -> Result<()> {
    if workers == 0 {
        return c.visit_json(|off, len, v| {
            fields.observe(v["event"].as_str().unwrap_or("unknown"), &v);
            visit(off, len, v)
        });
    }
    thread::scope(|scope| -> Result<()> {
        let mut jobs = vec![];
        let mut pool = vec![];
        for i in 0..workers {
            let (tx, input) = sync_channel::<Batch>(1);
            let (output, rx) = sync_channel(1);
            jobs.push(
                thread::Builder::new()
                    .name(format!("record-reader-{i}"))
                    .spawn_scoped(scope, move || {
                        let mut paths = Fields::default();
                        for mut b in input {
                            let result = b.parse(&mut paths).map(|()| b);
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
            let free = if issued >= workers {
                w.collect(&mut visit)?
            } else {
                Batch::default()
            };
            w.tx.send(std::mem::replace(b, free))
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
        batch.parse(&mut fields).unwrap();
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
