use super::*;

pub(super) enum VisualCheck {
    Standard,
    Pending,
    Confirmed(Vec<Rect>),
}

impl VisualCheck {
    pub(super) fn new(text: &str, recognition: Option<ocr::Settings>) -> Self {
        // OCR can return Latin text or nothing even for a Persian scan.
        let rtl = text.chars().any(|c| matches!(c, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'));
        if rtl || recognition.is_some_and(|s| s.languages.contains("fas") || text.trim().is_empty())
        {
            Self::Pending
        } else {
            Self::Standard
        }
    }
}

impl Review {
    pub fn needs_inspection(&self) -> bool {
        self.picture
            .as_ref()
            .is_some_and(|p| !matches!(p.check, VisualCheck::Standard))
    }

    pub(super) fn selected_boxes(&self) -> impl Iterator<Item = Rect> + '_ {
        self.hits
            .iter()
            .filter(|h| h.selected)
            .flat_map(|h| h.boxes.iter().copied())
    }

    pub fn invalidate_review(&mut self) {
        self.reviewed = false;
        if let Some(pic) = &mut self.picture
            && matches!(pic.check, VisualCheck::Confirmed(_))
        {
            pic.check = VisualCheck::Pending;
        }
    }

    pub fn confirm(&mut self, showing_masks: bool) -> bool {
        if self.needs_inspection() {
            if !showing_masks {
                return false;
            }
            let masks = self.selected_boxes().collect();
            if let Some(pic) = &mut self.picture {
                pic.check = VisualCheck::Confirmed(masks);
            }
        }
        self.reviewed = true;
        true
    }

    pub(super) fn confirmed(&self) -> bool {
        self.reviewed
            && match self.picture.as_ref().map(|pic| &pic.check) {
                Some(VisualCheck::Pending) => false,
                Some(VisualCheck::Confirmed(masks)) => {
                    self.selected_boxes().eq(masks.iter().copied())
                }
                _ => true,
            }
    }
}
