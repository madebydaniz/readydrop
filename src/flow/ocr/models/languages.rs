use super::CATALOG;
use serde::{Deserialize, Serialize};

// Keep Options copyable. Only stable model IDs cross the persistence boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(try_from = "Selection", into = "Vec<&'static str>")]
pub(crate) struct Languages([u8; CATALOG.len()]);

#[derive(Deserialize)]
#[serde(untagged)]
enum Selection {
    Legacy([bool; 3]),
    Ids(Vec<String>),
}
impl TryFrom<Selection> for Languages {
    type Error = &'static str;
    fn try_from(value: Selection) -> Result<Self, Self::Error> {
        match value {
            Selection::Legacy(flags) => Ok(flags.into()),
            Selection::Ids(ids) => {
                let mut selected = Self::default();
                for id in ids {
                    if selected.contains(&id) || !selected.insert(&id) {
                        return Err("Invalid OCR model ID");
                    }
                }
                Ok(selected)
            }
        }
    }
}
impl From<[bool; 3]> for Languages {
    fn from(flags: [bool; 3]) -> Self {
        let mut selected = Self::default();
        for (on, code) in flags.into_iter().zip(["eng", "deu", "fas"]) {
            if on {
                selected.insert(code);
            }
        }
        selected
    }
}
impl From<Languages> for Vec<&'static str> {
    fn from(languages: Languages) -> Self {
        languages.ids().collect()
    }
}
impl Languages {
    pub fn ids(self) -> impl Iterator<Item = &'static str> {
        self.0
            .into_iter()
            .take_while(|&n| n != 0)
            .map(|n| CATALOG[usize::from(n) - 1].id)
    }
    pub fn contains(self, code: &str) -> bool {
        self.ids().any(|id| id == code)
    }
    pub fn empty(self) -> bool {
        self.0[0] == 0
    }
    fn insert(&mut self, code: &str) -> bool {
        if let Some(i) = CATALOG.iter().position(|m| m.id == code)
            && let Some(n) = self.0.iter_mut().find(|n| **n == 0)
        {
            *n = (i + 1) as u8;
            return true;
        }
        false
    }
    pub fn toggle(&mut self, code: &str) {
        if let Some(i) = self.ids().position(|id| id == code) {
            self.0[i..].rotate_left(1);
            self.0[CATALOG.len() - 1] = 0;
        } else {
            self.insert(code);
        }
    }
    pub fn preferred(locale: &str) -> Self {
        let primary = locale.split(['-', '_', '.']).next().unwrap_or_default();
        let code = CATALOG
            .iter()
            .find(|m| {
                primary.eq_ignore_ascii_case(m.locale)
                    && !(primary.eq_ignore_ascii_case("zh")
                        && ["TW", "HK", "Hant", "MO"]
                            .iter()
                            .any(|r| locale.contains(r)))
            })
            .map_or("eng", |m| m.id);
        let mut selected = Self::default();
        selected.insert(code);
        selected
    }
}
