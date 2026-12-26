use super::*;

enum Approval {
    Masks(Vec<Rect>),
    Unchanged,
}

pub(super) struct VisualCheck {
    required: bool,
    preselect: bool,
    approval: Option<Approval>,
}

impl VisualCheck {
    pub(super) fn new(text: &str, recognition: Option<ocr::Settings>) -> Self {
        // Even a nonempty Latin transcription can miss an entire script.
        let rtl = text.chars().any(|c| matches!(c, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'));
        Self {
            required: rtl || recognition.is_some(),
            preselect: !rtl
                && !recognition
                    .is_some_and(|s| s.languages.contains("fas") || text.trim().is_empty()),
            approval: None,
        }
    }
}

impl Picture {
    fn partial(&self, range: &Range<usize>) -> bool {
        [range.start, range.end].into_iter().any(|at| {
            let i = self.words.partition_point(|(word, _)| word.end <= at);
            self.words.get(i).is_some_and(|(word, _)| word.start < at)
        })
    }

    pub(super) fn preselect(&mut self, range: &Range<usize>) -> bool {
        let partial = self.partial(range);
        self.check.required |= partial;
        self.check.preselect && !partial
    }
}

impl Review {
    pub fn needs_inspection(&self) -> bool {
        self.picture.as_ref().is_some_and(|p| p.check.required)
    }

    pub fn partial_word(&self, hit: &Finding) -> bool {
        hit.category != MANUAL && self.picture.as_ref().is_some_and(|p| p.partial(&hit.range))
    }

    // A manual replacement deliberately overrides discarded suggestions.
    // Automatic decisions on shared pixels must agree, including after edits.
    pub fn conflict(&self) -> bool {
        self.overlaps_rejected(false)
    }

    pub fn overlaps_rejected(&self, manual: bool) -> bool {
        if self.picture.is_none()
            || !self
                .hits
                .iter()
                .any(|h| !h.selected && h.category != MANUAL)
        {
            return false;
        }
        let mut chosen = self
            .hits
            .iter()
            .filter(|h| h.selected && (h.category == MANUAL) == manual)
            .flat_map(|h| h.boxes.iter())
            .collect::<Vec<_>>();
        if chosen.is_empty() {
            return false;
        }
        chosen.sort_unstable_by_key(|r| r[1]);
        self.hits
            .iter()
            .filter(|h| !h.selected && h.category != MANUAL)
            .flat_map(|h| &h.boxes)
            .any(|&[l, t, r, b]| {
                chosen[..chosen.partition_point(|x| x[1] < b)]
                    .iter()
                    .any(|x| x[3] > t && x[0] < r && x[2] > l)
            })
    }

    pub(in crate::flow) fn selected_boxes(&self) -> impl Iterator<Item = Rect> + '_ {
        self.hits
            .iter()
            .filter(|h| h.selected)
            .flat_map(|h| h.boxes.iter().copied())
    }

    pub fn invalidate_review(&mut self) {
        self.reviewed = false;
        if let Some(pic) = &mut self.picture {
            pic.check.approval = None;
        }
    }

    pub fn leave_unchanged(&mut self) -> bool {
        if self.selected() != 0 {
            return false;
        }
        let Some(pic) = &mut self.picture else {
            return false;
        };
        pic.check.approval = Some(Approval::Unchanged);
        self.reviewed = true;
        true
    }

    pub fn confirm(&mut self, showing_masks: bool) -> bool {
        if self.conflict() {
            return false;
        }
        if self.needs_inspection() {
            if !showing_masks || self.selected() == 0 {
                return false;
            }
            let masks = self.selected_boxes().collect();
            if let Some(pic) = &mut self.picture {
                pic.check.approval = Some(Approval::Masks(masks));
            }
        }
        self.reviewed = true;
        true
    }

    pub(super) fn confirmed(&self) -> bool {
        self.reviewed
            && self
                .picture
                .as_ref()
                .is_none_or(|pic| match &pic.check.approval {
                    Some(Approval::Unchanged) => self.selected() == 0,
                    Some(Approval::Masks(masks)) => {
                        self.selected_boxes().eq(masks.iter().copied()) && !self.conflict()
                    }
                    None => !pic.check.required && !self.conflict(),
                })
    }
}
