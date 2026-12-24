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
    let mut line_start = 0;
    let mut ranges = merged.into_iter().peekable();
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
        while ranges
            .peek()
            .is_some_and(|r| r.start < line_start + line.len())
        {
            let r = ranges.next().unwrap();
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
            } else if front {
                if left.trim_end().ends_with(':')
                    && right.lines().next().is_none_or(|v| v.trim().is_empty())
                {
                    out.push('"');
                    out.push_str(marker);
                    out.push('"')
                } else {
                    out.push_str(marker)
                }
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
