use super::*;
use regex::{Regex, RegexBuilder};
use std::{collections::HashSet, sync::atomic::AtomicBool};

pub(in crate::flow) const REGEX: usize = MANUAL + 1;
const PATTERN_BYTES: usize = 1024;
const PROGRAM_BYTES: usize = 1 << 20;
const MAX_WORDS: usize = 65_536;
const MAX_VISITS: usize = 8192;
const SEARCH_BYTES: usize = 128 << 20;
const TOO_LARGE: &str = "red-regex-limit";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::flow) enum Mode {
    #[default]
    Plain,
    Regex,
}

#[derive(Clone)]
pub(in crate::flow) enum Query {
    Plain(String),
    Regex(Regex),
}

impl From<&str> for Query {
    fn from(s: &str) -> Self {
        Self::Plain(s.to_owned())
    }
}

impl Query {
    pub fn compile(mode: Mode, text: &str) -> Result<Self> {
        if mode == Mode::Plain || text.is_empty() {
            return Ok(Self::from(text));
        }
        if text.len() > PATTERN_BYTES {
            return Err("red-regex-length");
        }
        RegexBuilder::new(text)
            .size_limit(PROGRAM_BYTES)
            .dfa_size_limit(PROGRAM_BYTES)
            .nest_limit(64)
            .build()
            .map(Self::Regex)
            .map_err(|error| match error {
                regex::Error::CompiledTooBig(_) => "red-regex-program",
                _ => "red-regex-syntax",
            })
    }

    pub fn empty(&self) -> bool {
        matches!(self, Self::Plain(t) if t.trim().is_empty())
    }
}

pub(in crate::flow) struct Input {
    text: String,
    units: Units,
    words: Option<Vec<(Range<usize>, Rect)>>,
}

enum Units {
    Whole,
    Lines,
    Ranges(Vec<Range<usize>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::flow) struct Counts {
    pub matched: usize,
    pub added: usize,
    pub duplicates: usize,
}

#[derive(Default)]
pub(in crate::flow) struct Matches(Vec<Finding>);

impl Input {
    pub fn snapshot(doc: &Review) -> Result<Self> {
        let words = doc.picture.as_ref().map(Picture::words);
        if doc.text.len() > MAX_TEXT || words.is_some_and(|w| w.len() > MAX_WORDS) {
            return Err(TOO_LARGE);
        }
        Ok(Self {
            text: doc.text.clone(),
            units: if let Some(book) = &doc.book {
                Units::Ranges(book.units())
            } else if doc.word.is_some() {
                Units::Lines
            } else {
                Units::Whole
            },
            words: words.map(<[_]>::to_vec),
        })
    }

    pub fn find(&self, query: &Query, cancel: &AtomicBool) -> Result<Matches> {
        let check = || {
            if cancel.load(Relaxed) {
                Err("flow-stopped")
            } else {
                Ok(())
            }
        };
        check()?;
        let mut found = Matches::default();
        if query.empty() {
            return Ok(found);
        }
        let mut visits = 0;
        let mut budget = SEARCH_BYTES;
        let mut search = |start: usize, unit: &str| -> Result<()> {
            check()?;
            if unit.is_empty() {
                return Ok(());
            }
            let mut add = |category, range: Range<usize>| -> Result<()> {
                check()?;
                if range.is_empty() {
                    return Ok(());
                }
                if found.0.len() == MAX_FINDINGS {
                    return Err("red-regex-cap");
                }
                let range = start + range.start..start + range.end;
                let boxes = if let Some(words) = &self.words {
                    let mapped = word_boxes(words, &range);
                    if mapped.is_empty() {
                        return Err("red-regex-unmapped");
                    }
                    mapped
                } else {
                    vec![]
                };
                found.0.push(Finding {
                    category,
                    range,
                    boxes,
                    selected: true,
                });
                Ok(())
            };
            match query {
                Query::Plain(phrase) => {
                    for (at, s) in unit.match_indices(phrase.as_str()) {
                        add(CUSTOM, at..at + s.len())?;
                    }
                }
                Query::Regex(re) => {
                    // Bound repeated searches even for patterns that rescan the entire suffix.
                    let mut cursor = 0;
                    let mut matches = re.find_iter(unit);
                    loop {
                        check()?;
                        budget = budget.checked_sub(unit.len() - cursor).ok_or(TOO_LARGE)?;
                        let Some(hit) = matches.next() else { break };
                        cursor = hit.end();
                        visits += 1;
                        if visits > MAX_VISITS {
                            return Err(TOO_LARGE);
                        }
                        add(REGEX, hit.range())?;
                    }
                }
            }
            Ok(())
        };
        match &self.units {
            Units::Ranges(cells) => {
                for range in cells {
                    search(range.start, &self.text[range.clone()])?;
                }
            }
            Units::Whole => search(0, &self.text)?,
            Units::Lines => {
                let mut start = 0;
                for line in self.text.split(['\n', '\r', '\t']) {
                    search(start, line)?;
                    start += line.len() + 1;
                }
            }
        }
        check()?;
        Ok(found)
    }
}

impl Matches {
    // Resolve duplicates against live decisions only once, immediately before committing.
    pub fn append(self, doc: &mut Review) -> Result<Counts> {
        let matched = self.0.len();
        let mut known: HashSet<_> = doc.hits.iter().map(|h| h.range.clone()).collect();
        let mut additions: Vec<_> = self
            .0
            .into_iter()
            .filter(|h| known.insert(h.range.clone()))
            .collect();
        let added = additions.len();
        if doc.hits.len() + added > MAX_FINDINGS {
            return Err("red-regex-cap");
        }
        if added != 0 {
            if let Some(pic) = &mut doc.picture {
                for hit in &mut additions {
                    hit.selected = pic.preselect(&hit.range);
                }
            }
            doc.hits.extend(additions);
            doc.invalidate_review();
        }
        Ok(Counts {
            matched,
            added,
            duplicates: matched - added,
        })
    }
}
