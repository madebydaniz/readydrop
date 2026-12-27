use super::*;
use regex::Regex;
use std::{net::IpAddr, sync::LazyLock};

pub(crate) const CATEGORIES: [&str; 7] = [
    "red-email",
    "red-phone",
    "red-card",
    "red-iban",
    "red-ip",
    "red-token",
    "red-password",
];
pub(in crate::flow) const CUSTOM: usize = CATEGORIES.len();
pub(in crate::flow) const MANUAL: usize = CUSTOM + 1;

static RULES: LazyLock<[Regex; CATEGORIES.len()]> = LazyLock::new(|| {
    [
    r"(?i-u)\b[A-Z0-9_+%-]+(?:\.[A-Z0-9_+%-]+)*@[A-Z0-9](?:[A-Z0-9-]*[A-Z0-9])?(?:\.[A-Z0-9](?:[A-Z0-9-]*[A-Z0-9])?)*\.[A-Z]{2,63}\b",
    r"(?-u:\b|\+|\()[0-9](?:[ .()-]{0,3}[0-9]){7,18}\b",
    r"\b[0-9](?:[ -]?[0-9]){12,18}\b",
    r"(?i-u)\b[A-Z]{2}[0-9]{2}(?: ?[A-Z0-9]){11,30}\b",
    r"(?i-u)(?:[0-9A-F]{0,4}:){2,7}[0-9A-F:.]*|(?:[0-9]{1,3}\.){3}[0-9]{1,3}",
    r"(?-u)\b(?:gh[pousr]_[A-Za-z0-9]{36,255}|github_pat_[A-Za-z0-9_]{40,255}|(?:AKIA|ASIA)[A-Z0-9]{16}|(?:sk-|sk_live_|sk_test_|xox[baprs]-)[A-Za-z0-9_-]{16,512}|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{8,}|(?i:Bearer)[ \t]+([A-Za-z0-9._~+/-]{12,}={0,2}))",
    r#"(?i)\b(?:password|passwd|passwort|رمز[ \t‌]+عبور)\b["']?[ \t]*(?:[:=：])[ \t]*(?:"([^"\r\n]+)"|'([^'\r\n]+)'|([^\s"'<>`|&]+))"#,
].map(|s| Regex::new(s).unwrap())
});

fn valid(category: usize, s: &str) -> bool {
    match category {
        1 => {
            let digits = s.bytes().filter(u8::is_ascii_digit).count();
            (8..=15).contains(&digits)
                && (s.starts_with(['+', '0', '('])
                    || s.contains([' ', '(', ')', '-'])
                    || digits == 10)
                && !s.contains("  ")
                && s.matches('-').count() <= 3
                && !(s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-')
                && !valid(2, s)
        }
        2 => {
            let digits: Vec<_> = s
                .bytes()
                .filter(u8::is_ascii_digit)
                .map(|d| d - b'0')
                .collect();
            (13..=19).contains(&digits.len())
                && digits.iter().any(|d| *d != digits[0])
                && digits
                    .iter()
                    .rev()
                    .enumerate()
                    .map(|(i, &d)| {
                        if i % 2 == 0 {
                            d
                        } else if d > 4 {
                            2 * d - 9
                        } else {
                            2 * d
                        }
                    })
                    .sum::<u8>()
                    .is_multiple_of(10)
        }
        3 => {
            let normalized = s.replace(' ', "").to_ascii_uppercase();
            let bytes = normalized.as_bytes();
            bytes[4..].iter().chain(&bytes[..4]).fold(0u32, |acc, &c| {
                if c.is_ascii_digit() {
                    (10 * acc + u32::from(c - b'0')) % 97
                } else {
                    (100 * acc + u32::from(c - b'A' + 10)) % 97
                }
            }) == 1
        }
        4 => s.parse::<IpAddr>().is_ok(),
        _ => true,
    }
}

// Sparse deltas map normalized byte boundaries back to original UTF-8 bytes.
fn digits(source: &str) -> (String, Vec<(usize, usize)>) {
    let mut plain = String::with_capacity(source.len());
    let mut deltas = vec![(0, 0)];
    for (pos, c) in source.char_indices() {
        let n = match c {
            '۰'..='۹' => c as u32 - '۰' as u32,
            '٠'..='٩' => c as u32 - '٠' as u32,
            _ => {
                plain.push(c);
                continue;
            }
        };
        plain.push((b'0' + n as u8) as char);
        deltas.push((plain.len(), pos + c.len_utf8() - plain.len()));
    }
    (plain, deltas)
}

pub(super) fn find(
    source: &str,
    enabled: Flags,
    progress: &Progress,
) -> Result<Vec<(usize, Range<usize>)>> {
    let mut out = Vec::new();
    if !enabled.contains(&true) {
        return Ok(out);
    }
    let (text, map) = digits(source);
    let offset = |p: usize| p + map[map.partition_point(|(n, _)| *n <= p) - 1].1;
    for (id, on) in enabled.into_iter().enumerate() {
        if !on {
            continue;
        }
        progress.check()?;
        for capture in RULES[id].captures_iter(&text) {
            progress.check()?;
            let m = capture
                .iter()
                .skip(1)
                .flatten()
                .next()
                .unwrap_or_else(|| capture.get(0).unwrap());
            let mut s = m.as_str();
            if id == 4 {
                s = s.trim_end_matches('.');
                if text[..m.start()].ends_with(|c: char| c.is_ascii_alphanumeric())
                    || text[m.end()..].starts_with(|c: char| c.is_ascii_alphanumeric())
                {
                    continue;
                }
            }
            if id == 6 && !matches!(text.as_bytes()[m.start() - 1], b'\'' | b'"') {
                s = s.trim_end_matches([',', ';', ']', ')', '}']);
            }
            if id == 3 {
                while s.len() >= 15 && !valid(3, s) {
                    let Some((shorter, _)) = s.rsplit_once(' ') else {
                        break;
                    };
                    s = shorter;
                }
                if s.len() < 15 {
                    continue;
                }
            }
            if s.is_empty() || !valid(id, s) {
                continue;
            }
            if out.len() >= MAX_FINDINGS {
                return Err(LIMIT);
            }
            out.push((id, offset(m.start())..offset(m.start() + s.len())));
        }
    }
    out.sort_by_key(|(_, r)| r.start);
    Ok(out)
}
