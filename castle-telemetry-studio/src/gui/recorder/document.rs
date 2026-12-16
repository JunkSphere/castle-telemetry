//! Keep the original text and edit only value spans in the recorder section.
//! Other plug-in settings, comments and whitespace stay byte-for-byte intact.
use anyhow::{Result, bail, ensure};
use std::{collections::BTreeMap, ops::Range};

#[derive(Clone, Copy, Debug)]
enum Encoding {
    Utf8,
    Legacy,
    Utf16Le,
}

impl Encoding {
    fn decode(bytes: &[u8]) -> Result<(Self, String)> {
        if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
            ensure!(rest.len() % 2 == 0, "Incomplete UTF-16 character in INI");
            let units = rest
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect::<Vec<_>>();
            return Ok((Self::Utf16Le, String::from_utf16(&units)?));
        }
        // Windows profile APIs recognise the little-endian UTF-16 marker.
        // A UTF-8 marker can hide the first section from the recorder.
        if bytes.starts_with(b"\xef\xbb\xbf") || bytes.starts_with(&[0xfe, 0xff]) {
            bail!("Save the INI as UTF-8 without BOM or UTF-16 LE with BOM, then reopen it.");
        }
        Ok(match std::str::from_utf8(bytes) {
            Ok(text) => (Self::Utf8, text.to_owned()),
            // Windows may use the machine's local code page. Keep a reversible
            // byte mapping instead of replacing invalid UTF-8 with U+FFFD.
            Err(_) => (
                Self::Legacy,
                bytes.iter().copied().map(char::from).collect(),
            ),
        })
    }

    fn encode(self, text: String) -> Vec<u8> {
        match self {
            Self::Utf8 => text.into_bytes(),
            Self::Legacy => text.chars().map(|c| c as u8).collect(),
            Self::Utf16Le => std::iter::once(0xfeff)
                .chain(text.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Document {
    text: String,
    encoding: Encoding,
    values: BTreeMap<String, String>,
    spans: BTreeMap<String, Range<usize>>,
    end: usize,
}

// Integer reads end at a trailing comment. GetPrivateProfileStringW reads the
// complete string for lists, including # or ; in a mod's property names.
fn value_span(key: &str, raw: &str, offset: usize) -> Range<usize> {
    let trimmed = raw.trim_start_matches([' ', '\t']);
    let mut start = offset + raw.len() - trimmed.len();
    let mut value = trimmed;
    if !matches!(key, "world_path" | "properties" | "trace_functions")
        && let Some(i) = trimmed.find([';', '#'])
    {
        value = &trimmed[..i];
    }
    value = value.trim_end_matches([' ', '\t']);
    if let Some(quote @ ('\'' | '"')) = value.chars().next()
        && value.len() >= 2
        && value.ends_with(quote)
    {
        start += 1;
        value = &value[1..value.len() - 1];
    }
    start..start + value.len()
}

impl Document {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        let (encoding, text) = Encoding::decode(bytes)?;
        ensure!(
            !text.contains('\0'),
            "The INI contains unexpected zero bytes"
        );
        let mut values = BTreeMap::new();
        let mut spans = BTreeMap::new();
        let mut found = false;
        let mut active = false;
        let mut end = text.len();
        let mut cursor = 0;
        for line in text.split_inclusive('\n') {
            let offset = cursor;
            cursor += line.len();
            let raw = line.trim_end_matches(['\r', '\n']);
            let trimmed = raw.trim_start_matches([' ', '\t']);
            if trimmed.is_empty() || trimmed.starts_with([';', '#']) {
                continue;
            }
            if let Some(header) = trimmed.strip_prefix('[') {
                if active {
                    end = offset;
                }
                let Some((name, _)) = header.split_once(']') else {
                    bail!("Incomplete section heading in INI");
                };
                active = name.trim().eq_ignore_ascii_case("telemetry");
                ensure!(!(active && found), "Duplicate [telemetry] section in INI");
                found |= active;
            } else if active && let Some((key, raw_value)) = raw.split_once('=') {
                let key = key.trim().to_ascii_lowercase();
                let span = value_span(&key, raw_value, offset + raw.len() - raw_value.len());
                ensure!(
                    !values.contains_key(&key),
                    "Duplicate [telemetry] key ‘{key}’"
                );
                values.insert(key.clone(), text[span.clone()].to_owned());
                spans.insert(key, span);
            }
        }
        ensure!(found, "Select an INI with a [telemetry] section");
        Ok(Self {
            text,
            encoding,
            values,
            spans,
            end,
        })
    }

    pub(super) fn values(&self) -> &BTreeMap<String, String> {
        &self.values
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn supports_unicode(&self) -> bool {
        matches!(self.encoding, Encoding::Utf16Le)
    }

    /// Only UTF-16LE documents support entering names outside ASCII reliably.
    pub(super) fn render(&self, changes: &BTreeMap<String, String>) -> Vec<u8> {
        let mut edits = Vec::new();
        let mut additions = Vec::new();
        for (key, value) in changes {
            if let Some(span) = self.spans.get(key) {
                if &self.text[span.clone()] != value {
                    edits.push((span, value));
                }
            } else {
                additions.push(format!("{key}={value}"));
            }
        }
        edits.sort_unstable_by_key(|(span, _)| span.start);
        let mut output = String::with_capacity(self.text.len());
        let mut cursor = 0;
        for (span, value) in edits {
            output.push_str(&self.text[cursor..span.start]);
            output.push_str(value);
            cursor = span.end;
        }
        output.push_str(&self.text[cursor..self.end]);
        if !additions.is_empty() {
            let nl = match self.text.split_once('\n') {
                Some((line, _)) if !line.ends_with('\r') => "\n",
                _ => "\r\n",
            };
            let terminated = output.ends_with('\n');
            if !terminated {
                output.push_str(nl);
            }
            output.push_str(&additions.join(nl));
            if terminated {
                output.push_str(nl);
            }
        }
        output.push_str(&self.text[self.end..]);
        self.encoding.encode(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disable() -> BTreeMap<String, String> {
        BTreeMap::from([("enabled".into(), "0".into())])
    }

    #[test]
    fn preserves_comments_sections_case_values_and_mixed_endings() {
        let before = b"[other]\nenabled=7\n  [Telemetry]\r\n; notes\r\n EnAbLeD = \"1\"  ; keep\r\n# enabled=0\nmod_key=a=b\n[custom]\nenabled=9";
        let doc = Document::parse(before).unwrap();
        assert_eq!(doc.values()["enabled"], "1");
        assert_eq!(doc.values()["mod_key"], "a=b");
        assert_eq!(doc.render(doc.values()), before);
        let mut changes = disable();
        changes.insert("sounds".into(), "1".into());
        assert_eq!(
            doc.render(&changes),
            b"[other]\nenabled=7\n  [Telemetry]\r\n; notes\r\n EnAbLeD = \"0\"  ; keep\r\n# enabled=0\nmod_key=a=b\nsounds=1\n[custom]\nenabled=9"
        );
    }

    #[test]
    fn edits_can_change_length_or_fill_empty_values() {
        let doc = Document::parse(b"[telemetry]\nenabled=1 \t; keep\nproperties=\nflush_ms=10000")
            .unwrap();
        let changes = BTreeMap::from([
            ("enabled".into(), "0".into()),
            ("properties".into(), "x,y,wander".into()),
            ("flush_ms".into(), "500".into()),
            ("sounds".into(), "1".into()),
        ]);
        let after = doc.render(&changes);
        assert_eq!(
            after,
            b"[telemetry]\nenabled=0 \t; keep\nproperties=x,y,wander\nflush_ms=500\nsounds=1"
        );
        assert_eq!(Document::parse(&after).unwrap().values(), &changes);
    }

    #[test]
    fn missing_values_use_windows_endings_in_new_files() {
        let doc = Document::parse(b"[telemetry]\r\n").unwrap();
        assert_eq!(doc.render(&disable()), b"[telemetry]\r\nenabled=0\r\n");
        let doc = Document::parse(b"[telemetry]").unwrap();
        assert_eq!(doc.render(&disable()), b"[telemetry]\r\nenabled=0");
    }

    #[test]
    fn keeps_legacy_comment_bytes_and_utf16le() {
        let doc = Document::parse(b"[telemetry]\r\n; \x96\x80\r\nenabled=1\r\n").unwrap();
        assert!(!doc.supports_unicode());
        assert_eq!(
            doc.render(&disable()),
            b"[telemetry]\r\n; \x96\x80\r\nenabled=0\r\n"
        );
        let text = "[telemetry]\n; 日本語\nenabled=1";
        let utf16 = Encoding::Utf16Le.encode(text.into());
        let doc = Document::parse(&utf16).unwrap();
        assert!(doc.supports_unicode());
        assert_eq!(doc.text(), text);
        assert_eq!(doc.render(&BTreeMap::new()), utf16);
        assert_eq!(
            doc.render(&disable()),
            Encoding::Utf16Le.encode(text.replace('1', "0"))
        );
    }

    #[test]
    fn list_fields_keep_unusual_mod_names() {
        let doc = Document::parse(b"[telemetry]\ntrace_functions='a#1,b;2'").unwrap();
        assert_eq!(doc.values()["trace_functions"], "a#1,b;2");
        let changes = BTreeMap::from([("trace_functions".into(), "f_New".into())]);
        assert_eq!(
            doc.render(&changes),
            b"[telemetry]\ntrace_functions='f_New'"
        );
    }

    #[test]
    fn rejects_ambiguous_sections_keys_and_encodings() {
        for input in [
            &b"[other]\nenabled=0"[..],
            b"[telemetry]\n[other]\n[TELEMETRY]",
            b"[telemetry]\nenabled=1\n Enabled =0",
            b"[telemetry]\n[broken",
            b"\xef\xbb\xbf[telemetry]\nenabled=0",
            b"\xff\xfe\x00",
            b"[telemetry]\n\x00",
        ] {
            assert!(Document::parse(input).is_err());
        }
    }
}
