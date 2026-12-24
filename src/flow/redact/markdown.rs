use super::*;

// Keep source bytes outside matches, including CRLF and any BOM. The marker
// alphabet excludes quotes, tag delimiters, backticks and comment terminators.
pub(super) fn replace(
    source: &str,
    ranges: impl Iterator<Item = Range<usize>>,
    marker: &str,
) -> String {
    let mut ranges: Vec<_> = ranges.collect();
    ranges.sort_unstable_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in ranges {
        if let Some(last) = merged.last_mut()
            && last.end > r.start
        {
            last.end = last.end.max(r.end)
        } else {
            merged.push(r)
        }
    }
    let encoded = marker
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect::<String>();
    let escaped = marker
        .replace('[', r"\[")
        .replace(']', r"\]")
        .replace('_', r"\_");
    let mut cursor = 0;
    let mut out = String::new();
    let mut fence = None;
    let mut front = false;
    let mut yaml = FrontMatter::default();
    let mut line_start = 0;
    let mut ranges = merged.iter().cloned().peekable();
    for line in source.split_inclusive('\n') {
        let trim = line.trim_start_matches('\u{feff}').trim();
        if trim == "---" && (line_start == 0 || front) {
            front = !front
        }
        if let Some(c) = trim.chars().next().filter(|c| matches!(c, '`' | '~')) {
            let n = trim.chars().take_while(|v| *v == c).count();
            if n >= 3 {
                if fence.is_some_and(|(ch, len)| ch == c && len <= n) {
                    fence = None
                } else if fence.is_none() {
                    fence = Some((c, n))
                }
            }
        }
        let mut plain = if front && trim != "---" {
            yaml.plain_scalars(line, line_start)
        } else {
            Vec::new()
        }
        .into_iter()
        .peekable();
        while ranges
            .peek()
            .is_some_and(|r| r.start < line_start + line.len())
        {
            let r = ranges.next().unwrap();
            if front {
                while plain.peek().is_some_and(|s| s.end <= r.start) {
                    plain.next();
                }
                if let Some(span) = plain.peek()
                    && span.start >= cursor
                    && span.start <= r.start
                    && r.end <= span.end
                    && !ranges
                        .clone()
                        .take_while(|m| m.start < span.end)
                        .any(|m| m.end > span.end)
                {
                    out.push_str(&source[cursor..span.start]);
                    let mut scalar = source[span.start..r.start].to_owned();
                    scalar.push_str(marker);
                    cursor = r.end;
                    while let Some(m) = ranges.next_if(|m| m.end <= span.end) {
                        scalar.push_str(&source[cursor..m.start]);
                        scalar.push_str(marker);
                        cursor = m.end;
                    }
                    scalar.push_str(&source[cursor..span.end]);
                    // JSON double-quoted strings are also YAML double-quoted scalars.
                    out.push_str(&serde_json::to_string(&scalar).unwrap());
                    cursor = span.end;
                } else {
                    out.push_str(&source[cursor..r.start]);
                    out.push_str(marker);
                    cursor = r.end;
                }
                continue;
            }
            let left = &source[line_start..r.start];
            let right = &source[r.end..];
            let url = left
                .rsplit_once("](")
                .is_some_and(|(_, s)| !s.contains(')'))
                || left.trim_start().starts_with('[') && left.contains("]:")
                || left
                    .split_whitespace()
                    .next_back()
                    .is_some_and(|s| s.contains("://") || s.contains("mailto:"))
                || left.ends_with('<') && right.starts_with('>');
            out.push_str(&source[cursor..r.start]);
            if fence.is_some()
                || left.matches('`').count() % 2 == 1
                || left.trim_start().starts_with("<!--")
            {
                out.push_str(marker)
            } else if url {
                out.push_str(&encoded)
            } else if left.rfind('[') > left.rfind(']')
                || right.starts_with(['[', '('])
                || right.starts_with(':')
                || marker.contains('_')
            {
                out.push_str(&escaped)
            } else {
                out.push_str(marker)
            }
            cursor = r.end;
        }
        line_start += line.len();
    }
    out.push_str(&source[cursor..]);
    out
}

// Locate plain scalar boundaries without reserializing comments, mapping
// order or untouched values. Quoted and literal content already has a type.
#[derive(Default)]
struct FrontMatter {
    flow: usize,
    block: Option<usize>,
    quote: Option<u8>,
}
impl FrontMatter {
    fn plain_scalars(&mut self, line: &str, offset: usize) -> Vec<Range<usize>> {
        let mut spans = Vec::new();
        let indent = line.len() - line.trim_start().len();
        if self
            .block
            .is_some_and(|n| indent > n || line.trim().is_empty())
        {
            return spans;
        }
        self.block = None;
        let b = line.as_bytes();
        let mut i = indent;
        while i < b.len() {
            let c = b[i];
            i += 1;
            if let Some(q) = self.quote {
                if c == q {
                    if c == b'\'' && b.get(i) == Some(&c) {
                        i += 1;
                    } else {
                        self.quote = None;
                    }
                } else if q == b'"' && c == b'\\' {
                    i += 1;
                }
                continue;
            }
            if c.is_ascii_whitespace() {
                continue;
            }
            let space = b.get(i).is_none_or(u8::is_ascii_whitespace);
            match c {
                b'#' => break,
                b'[' | b'{' => self.flow += 1,
                b']' | b'}' => self.flow = self.flow.saturating_sub(1),
                b',' if self.flow > 0 => (),
                b'\'' | b'"' => self.quote = Some(c),
                b'|' | b'>' if self.flow == 0 => {
                    self.block = Some(indent);
                    break;
                }
                b'-' | b'?' if space => (),
                b':' => (),
                b'!' | b'&' => {
                    while i < b.len() && !b[i].is_ascii_whitespace() {
                        i += 1;
                    }
                }
                _ => {
                    let start = i - 1;
                    while i < b.len() {
                        if (self.flow > 0 && b",[]{}".contains(&b[i]))
                            || (b[i] == b'#' && b[i - 1].is_ascii_whitespace())
                            || (b[i] == b':' && b.get(i + 1).is_none_or(u8::is_ascii_whitespace))
                        {
                            break;
                        }
                        i += 1;
                    }
                    let from = offset + start;
                    spans.push(from..from + line[start..i].trim_end().len());
                }
            }
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yaml_scalar_types_and_unselected_text() {
        let input = r#"---
contact: qa@example.org (work)
contacts: [qa@example.org, public]
nested: {name: qa@example.org, two: [qa@example.org mobile, false]}
list:
  - qa@example.org # label
  - 'qa@example.org'
  - "qa@example.org"
  - primary qa@example.org / qa@example.org
note: |
  qa@example.org body
---
# Body"#;
        let result = replace(
            input,
            input
                .match_indices("qa@example.org")
                .map(|(i, m)| i..i + m.len()),
            "[REDACTED]",
        );
        assert!(!result.contains("qa@example.org"));
        assert!(result.ends_with("---\n# Body"));
        #[cfg(target_os = "macos")]
        {
            // Psych is an independent test reader provided by macOS.
            use std::{
                io::Write,
                process::{Command, Stdio},
            };
            let mut reader=Command::new("/usr/bin/ruby").args(["--disable-gems","-ryaml","-e",r#"
                x = YAML.safe_load(STDIN.read)
                abort unless x == {
                  "contact"=>"[REDACTED] (work)", "contacts"=>["[REDACTED]", "public"],
                  "nested"=>{"name"=>"[REDACTED]", "two"=>["[REDACTED] mobile", false]},
                  "list"=>["[REDACTED]", "[REDACTED]", "[REDACTED]", "primary [REDACTED] / [REDACTED]"],
                  "note"=>"[REDACTED] body\n"
                }
            "#]).stdin(Stdio::piped()).spawn().unwrap();
            reader
                .stdin
                .take()
                .unwrap()
                .write_all(result.as_bytes())
                .unwrap();
            assert!(reader.wait().unwrap().success());
        }
        assert!(result.contains("contact: \"[REDACTED] (work)\""));
        assert!(result.contains("contacts: [\"[REDACTED]\", public]"));
        assert!(result.contains("  - \"[REDACTED]\" # label"));
    }
}
