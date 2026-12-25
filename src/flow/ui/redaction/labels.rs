use super::{Batch, redact};
use crate::i18n::counted;
use std::ops::Range;

#[derive(Default)]
pub(super) struct ReviewSummary {
    pub(super) ready: usize,
    selected: usize,
    unreviewed: usize,
    failed: usize,
    pub(super) pending: bool,
    pub(super) retry: bool,
    pub(super) blocked: Option<&'static str>,
}

impl ReviewSummary {
    pub(super) fn new(batch: &Batch, scanning: bool) -> Self {
        let mut summary = Self::default();
        let mut needs_page = false;
        let mut scanned = false;
        for file in batch.files.iter().filter(|f| f.output.is_none()) {
            let failed = file.error.is_some();
            let pending = file.pending();
            summary.ready += usize::from(file.ready());
            summary.selected += file.selected();
            summary.failed += usize::from(failed);
            summary.pending |= pending && !failed;
            summary.retry |= failed && !pending;
            scanned |= !pending;
            if !file.reviewed() && !(failed && pending) {
                summary.unreviewed += 1;
                needs_page |= file.pdf;
            }
        }
        summary.blocked = if scanning {
            Some("red-wait-scan")
        } else if batch.can_apply() {
            None
        } else if !batch.preferences.valid() {
            Some("red-invalid")
        } else if summary.pending {
            Some("red-continue-first")
        } else if summary.unreviewed > 0 {
            Some(if needs_page {
                "red-check-pages"
            } else {
                "red-check-files"
            })
        } else if !scanned && summary.failed > 0 {
            Some("red-scan-failed")
        } else {
            Some("red-select-first")
        };
        summary
    }

    pub(super) fn label(&self) -> String {
        [
            counted("red-ready-count", self.ready),
            counted("red-selected-count", self.selected),
            counted("red-unreviewed", self.unreviewed),
        ]
        .into_iter()
        .chain((self.failed > 0).then(|| counted("red-failed-count", self.failed)))
        .collect::<Vec<_>>()
        .join("  ·  ")
    }
}

// PDF text order can differ from the visual order. Only use a short,
// aligned line directly below a standalone value, based on the scan.
fn caption<'a>(
    text: &'a str,
    range: &Range<usize>,
    words: &[(Range<usize>, redact::Rect)],
) -> Option<&'a str> {
    let i = words.partition_point(|(word, _)| word.end <= range.start);
    let (word, [x, top, _, bottom]) = words.get(i)?;
    if word.start != range.start {
        return None;
    }
    let h = bottom - top;
    let (line, _) = words[i + 1..]
        .iter()
        .take(32)
        .filter(|(r, [left, y, _, _])| {
            *y >= *bottom
                && *y - bottom < h
                && x.abs_diff(*left) <= h / 2
                && text[..r.start].ends_with('\n')
        })
        .min_by_key(|(_, b)| b[1])?;
    let tail = &text[line.start..];
    let len = tail.chars().take_while(|c| *c != '\n').take(41).count();
    if len > 40 {
        return None;
    }
    let label = tail.lines().next()?.trim();
    (label.chars().any(char::is_alphanumeric) && !label.contains(&text[range.clone()]))
        .then_some(label)
}

pub(super) fn context(
    text: &str,
    range: &Range<usize>,
    words: &[(Range<usize>, redact::Rect)],
) -> String {
    let (left, right) = (&text[..range.start], &text[range.end..]);
    let value = &text[range.clone()];
    let start = left
        .char_indices()
        .rev()
        .take_while(|(_, c)| !matches!(c, '\n' | '\r'))
        .take(22)
        .last()
        .map_or(left.len(), |(i, _)| i);
    let end = right
        .char_indices()
        .take_while(|(_, c)| !matches!(c, '\n' | '\r'))
        .take(22)
        .last()
        .map_or(0, |(i, c)| i + c.len_utf8());
    let before = left[start..].replace(value, "");
    let after = right[..end].replace(value, "");
    let useful = |s: &str| s.chars().any(char::is_alphanumeric);
    match (useful(&before), useful(&after)) {
        (true, true) => format!("{} … {}", before.trim(), after.trim()),
        (true, false) => before.trim().to_owned(),
        (false, true) => after.trim().to_owned(),
        _ if start == left.len() && end == 0 => {
            caption(text, range, words).unwrap_or_default().to_owned()
        }
        _ => String::new(),
    }
}

#[cfg(test)]
#[test]
fn redaction_context_excludes_the_match_and_recognizes_short_captions() {
    for (text, value, expected) in [
        ("other\nexample.org\n\nnext", "example.org", ""),
        ("qa@test.org\nInternal copy", "qa@test.org", ""),
        ("qa@test.org\r\nqa@test.org", "qa@test.org", ""),
        ("qa@test.org · qa@test.org", "qa@test.org", ""),
        (
            "Owner: user@test.org (work)",
            "user@test.org",
            "Owner: … (work)",
        ),
        ("شماره ۱۲۳ تماس", "۱۲۳", "شماره … تماس"),
    ] {
        let start = text.find(value).unwrap();
        assert_eq!(context(text, &(start..start + value.len()), &[]), expected);
    }

    let text = "one\none\nfirst\nsecond";
    let words = [
        (0..3, [20, 10, 70, 30]),
        (4..7, [20, 90, 70, 110]),
        (8..13, [20, 40, 60, 55]),
        (14..20, [20, 120, 80, 135]),
    ];
    assert_eq!(context(text, &(0..3), &words), "first");
    assert_eq!(context(text, &(4..7), &words), "second");
    assert_eq!(context(text, &(4..7), &words[..3]), "");
}
