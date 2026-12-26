use crate::ui::components::tour::{Scene, scenes};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Welcome,
    Resume,
    Setup,
    Quick,
    Catalog,
    Zip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    Guide,
    Catalog(usize),
    Exercise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Nav {
    Catalog,
    Back,
    Practice,
    Quick,
    Full,
    Step(bool),
    Topic(usize),
    Cycle(bool),
    Jump(usize),
}

#[derive(Clone, Copy)]
pub(super) struct Lesson {
    pub id: &'static str,
    pub title: &'static str,
    pub hint: &'static str,
    pub scene: Scene,
}

macro_rules! lesson {
    ($id:literal, $scene:expr) => {
        Lesson {
            id: $id,
            title: concat!("tour-explore-", $id),
            hint: concat!("tour-explore-", $id, "-hint"),
            scene: $scene,
        }
    };
}

pub(super) const CHAPTERS: [&str; 7] = [
    "tour-explore-chapter-1",
    "tour-explore-chapter-2",
    "tour-explore-chapter-3",
    "tour-explore-chapter-4",
    "tour-explore-chapter-5",
    "tour-explore-chapter-6",
    "tour-explore-chapter-7",
];
const QUICK: [&str; 7] = [
    "shake",
    "rename",
    "compress",
    "images",
    "ocr",
    "vcompress",
    "workflow",
];
const TOPICS: [[Lesson; 5]; CHAPTERS.len()] = [
    [
        lesson!("shake", Scene::Gesture(true)),
        lesson!("collect", scenes::COLLECT),
        lesson!("paste", scenes::PASTE),
        lesson!("review", scenes::REVIEW),
        lesson!("drag", scenes::DRAG),
    ],
    [
        lesson!("dock", scenes::DOCK),
        lesson!("pin", scenes::PIN),
        lesson!("history", scenes::HISTORY),
        lesson!("rename", scenes::RENAME),
        lesson!("transfer", scenes::TRANSFER),
    ],
    [
        lesson!("quick", scenes::QUICK),
        lesson!("resize", scenes::RESIZE),
        lesson!("convert", scenes::CONVERT),
        lesson!("compress", scenes::COMPRESS),
        lesson!("strip", scenes::STRIP),
    ],
    [
        lesson!("images", scenes::IMAGES),
        lesson!("merge", scenes::MERGE),
        lesson!("combine", scenes::COMBINE),
        lesson!("optimize", scenes::OPTIMIZE),
        lesson!("searchable", scenes::SEARCHABLE),
    ],
    [
        lesson!("ocr", scenes::OCR),
        lesson!("copytext", scenes::COPYTEXT),
        lesson!("markdown", scenes::MARKDOWN),
        lesson!("redact", scenes::REDACT),
        lesson!("manual", scenes::MANUAL),
    ],
    [
        lesson!("vconvert", scenes::VCONVERT),
        lesson!("vcompress", scenes::VCOMPRESS),
        lesson!("mute", scenes::MUTE),
        lesson!("gif", scenes::GIF),
        lesson!("watch", scenes::WATCH),
    ],
    [
        lesson!("workflow", scenes::WORKFLOW),
        lesson!("compare", scenes::COMPARE),
        lesson!("retry", scenes::RETRY),
        lesson!("archive", scenes::ARCHIVE),
        lesson!("protect", scenes::PROTECT),
    ],
];

impl Lesson {
    pub fn resolve(self, shake: bool) -> Self {
        if self.id == "shake" && !shake {
            lesson!("direct", Scene::Gesture(false))
        } else {
            self
        }
    }
}

pub(super) struct Browse {
    pub view: View,
    pub full: Vec<(usize, Lesson)>,
    pub chapters: Vec<usize>,
    quick: Vec<usize>,
    pub short: bool,
    pub pos: usize,
    origin: Option<View>,
}

impl Browse {
    pub fn new(entry: Entry, allow: impl Fn(&str) -> bool) -> Self {
        let mut full = Vec::new();
        let mut quick = Vec::new();
        let mut chapters = Vec::new();
        for (topic, lessons) in TOPICS.iter().enumerate() {
            let start = full.len();
            full.extend(lessons.iter().filter(|l| allow(l.id)).map(|&l| (topic, l)));
            if start != full.len() {
                chapters.push(topic);
                let preferred = full[start..]
                    .iter()
                    .position(|(_, l)| l.id == QUICK[topic])
                    .unwrap_or(0);
                quick.push(start + preferred);
            }
        }
        let view = match entry {
            Entry::Zip => View::Exercise,
            _ if full.is_empty() => View::Exercise,
            Entry::Catalog => View::Catalog(chapters[0]),
            Entry::Quick | Entry::Welcome | Entry::Resume | Entry::Setup => View::Guide,
        };
        Self {
            full,
            chapters,
            quick,
            short: true,
            pos: 0,
            view,
            origin: None,
        }
    }

    pub fn can_return(&self) -> bool {
        self.origin.is_some()
    }

    pub fn len(&self) -> usize {
        if self.short {
            self.quick.len()
        } else {
            self.full.len()
        }
    }

    pub fn current(&self) -> Option<(usize, Lesson)> {
        let i = if self.short {
            *self.quick.get(self.pos)?
        } else {
            self.pos
        };
        self.full.get(i).copied()
    }

    pub fn navigate(&mut self, nav: Nav) -> bool {
        use Nav::*;
        use View::{Exercise, Guide};
        match (self.view, nav) {
            (Guide | Exercise, Nav::Catalog) => {
                let Some((topic, _)) = self.current() else {
                    return false;
                };
                self.view = match self.origin.take() {
                    Some(View::Catalog(previous)) => View::Catalog(previous),
                    _ => View::Catalog(topic),
                };
            }
            (View::Catalog(_), Back) => self.view = Guide,
            (Exercise, Back) => {
                let Some(origin) = self.origin.take() else {
                    return false;
                };
                self.view = origin;
            }
            (Guide | View::Catalog(_), Practice) => {
                self.origin = Some(self.view);
                self.view = Exercise;
            }
            (Guide | View::Catalog(_), Quick | Full) | (Exercise, Quick)
                if !self.full.is_empty() =>
            {
                self.origin = None;
                self.short = nav == Quick;
                self.pos = 0;
                self.view = Guide;
            }
            (Guide, Step(forward)) => {
                let Some(i) = self
                    .pos
                    .checked_add_signed(if forward { 1 } else { -1 })
                    .filter(|&i| i < self.len())
                else {
                    return false;
                };
                self.pos = i;
            }
            (View::Catalog(_), Topic(i)) if self.chapters.contains(&i) => {
                self.view = View::Catalog(i)
            }
            (View::Catalog(topic), Cycle(forward)) => {
                let Some(i) = self.chapters.iter().position(|&t| t == topic) else {
                    return false;
                };
                let n = self.chapters.len();
                self.view = View::Catalog(
                    self.chapters[if forward {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    }],
                );
            }
            (View::Catalog(topic), Jump(i))
                if self.full.get(i).is_some_and(|(t, _)| *t == topic) =>
            {
                self.pos = i;
                self.short = false;
                self.view = Guide;
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Nav::*;

    #[test]
    fn tour_catalog_all_jumps_bounds_and_return_paths() {
        let mut book = Browse::new(Entry::Quick, |_| true);
        assert_eq!((book.len(), book.full.len()), (7, 35));
        assert_eq!(
            book.full
                .iter()
                .map(|(_, l)| l.id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            35
        );
        assert_eq!(book.current().unwrap().1.resolve(false).id, "direct");
        for (i, key) in QUICK.into_iter().enumerate() {
            assert_eq!(book.current().unwrap().1.id, key);
            assert!(book.navigate(Catalog));
            assert_eq!(book.view, View::Catalog(i));
            assert!(book.navigate(Cycle(true)));
            assert!(book.navigate(Practice));
            assert!(!book.navigate(Full));
            assert!(book.navigate(Back));
            assert_eq!(book.view, View::Catalog((i + 1) % 7));
            assert!(book.navigate(Back));
            assert_eq!(book.current().unwrap().1.id, key);
            assert_eq!(book.navigate(Step(true)), i < 6);
        }
        assert!(book.navigate(Catalog));
        assert!(book.navigate(Full));
        assert!(!book.navigate(Step(false)));
        for i in 0..35 {
            assert_eq!(book.pos, i);
            assert_eq!(book.current().unwrap().1.id, book.full[i].1.id);
            assert!(book.navigate(Catalog));
            assert!(!book.navigate(Jump(usize::MAX)));
            assert!(!book.navigate(Topic(usize::MAX)));
            assert!(!book.navigate(Jump((i + 5) % 35)));
            assert!(book.navigate(Topic(i / 5)));
            assert!(book.navigate(Jump(i)));
            assert_eq!(book.pos, i);
            assert_eq!(book.navigate(Step(true)), i < 34);
        }
        for i in (0..35).rev() {
            assert_eq!(book.pos, i);
            assert_eq!(book.navigate(Step(false)), i > 0);
        }
    }

    #[test]
    fn tour_filtered_topics_keep_their_ids_and_fall_back_to_available_lessons() {
        let mut book = Browse::new(Entry::Catalog, |id| {
            matches!(id, "collect" | "pin" | "archive" | "protect")
        });
        assert_eq!(book.chapters, [0, 1, 6]);
        assert_eq!(book.len(), 3);
        assert!(book.navigate(Cycle(false)));
        assert_eq!(book.view, View::Catalog(6));
        assert!(!book.navigate(Topic(3)));
        assert!(book.navigate(Jump(3)));
        assert_eq!(book.current().unwrap().1.id, "protect");
        assert_eq!(book.len(), 4);
        assert!(!book.navigate(Step(true)));
        assert!(book.navigate(Quick));
        for key in ["collect", "pin", "archive"] {
            assert_eq!(book.current().unwrap().1.id, key);
            book.navigate(Step(true));
        }
        let mut none = Browse::new(Entry::Catalog, |_| false);
        assert_eq!(none.view, View::Exercise);
        assert!(none.current().is_none());
        assert!(!none.navigate(Back));
    }

    #[test]
    fn tour_idle_zip_menu_routes_keep_topic_and_clear_stale_origin() {
        let mut b = Browse::new(Entry::Zip, |id| matches!(id, "pin" | "protect"));
        assert!(!b.navigate(Practice));
        assert!(b.navigate(Catalog));
        assert_eq!(b.view, View::Catalog(1));
        assert!(b.navigate(Topic(6)));
        assert!(b.navigate(Practice));
        assert!(b.navigate(Catalog));
        assert_eq!(b.view, View::Catalog(6));
        assert!(!b.can_return());
        assert!(b.navigate(Jump(1)));
        assert!(b.navigate(Practice));
        assert!(b.navigate(Back));
        assert_eq!(b.current().unwrap().1.id, "protect");
        assert!(!b.short);
        assert!(b.navigate(Practice));
        assert!(b.navigate(Quick));
        assert!(b.short && !b.can_return());
        assert_eq!(b.current().unwrap().1.id, "pin");
        let mut empty = Browse::new(Entry::Zip, |_| false);
        for nav in [Catalog, Quick, Back] {
            assert!(!empty.navigate(nav));
            assert_eq!(empty.view, View::Exercise);
        }
    }
}
