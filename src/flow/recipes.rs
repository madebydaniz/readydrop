use super::*;
use crate::profile_store::Snapshot;
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
};

// A complete ordered group can be rebound automatically. Partial or reordered groups
// become empty input slots, never an index or a filename from the previous shelf.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) enum Rule {
    All(Option<Uuid>),
    Pick(Option<Uuid>),
}

impl Rule {
    pub fn capture(mut inputs: &[Input], available: &[Input]) -> Vec<Self> {
        let mut rules = Vec::new();
        while let Some(first) = inputs.first() {
            let source = first.producer();
            let group: Vec<_> = available
                .iter()
                .copied()
                .filter(|key| key.producer() == source)
                .collect();
            if !group.is_empty() && inputs.starts_with(&group) {
                rules.push(Self::All(source));
                inputs = &inputs[group.len()..];
            } else {
                rules.push(Self::Pick(source));
                inputs = &inputs[1..];
            }
        }
        rules
    }
    pub fn bind(rules: &[Self], available: &[Input]) -> Vec<Input> {
        let mut inputs = vec![];
        for (slot, &rule) in rules.iter().enumerate() {
            match rule {
                Self::Pick(source) => inputs.push(Input::Slot(source, slot)),
                Self::All(source) => {
                    let before = inputs.len();
                    inputs.extend(
                        available
                            .iter()
                            .copied()
                            .filter(|key| key.producer() == source),
                    );
                    if before == inputs.len() {
                        inputs.push(Input::Slot(source, slot));
                    }
                }
            }
        }
        inputs
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Template {
    id: Uuid,
    name: String,
    tool: Tool,
    options: Options,
    rules: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sheets: Vec<(usize, Vec<String>)>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Recipe(Vec<Template>);
impl Plan {
    pub fn recipe(&self) -> Recipe {
        let mut templates = vec![];
        for (n, s) in self.steps.iter().enumerate() {
            let choices: Vec<_> = self
                .choices(n)
                .into_iter()
                .filter(|i| s.tool.accepts(i.kind))
                .map(|i| i.key)
                .collect();
            let rules = Rule::capture(&s.inputs, &choices);
            templates.push(Template {
                id: s.id,
                name: s.name.clone(),
                tool: s.tool,
                options: s.options,
                rules,
                sheets: s
                    .inputs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, k)| s.sheets.get(k).map(|names| (i, names.clone())))
                    .collect(),
            });
        }
        Recipe(templates)
    }
    pub fn load(&mut self, recipe: &Recipe) {
        self.steps.clear();
        for t in &recipe.0 {
            let choices: Vec<_> = self
                .choices(self.steps.len())
                .into_iter()
                .filter(|i| t.tool.accepts(i.kind))
                .map(|i| i.key)
                .collect();
            let inputs = Rule::bind(&t.rules, &choices);
            self.steps.push(Step {
                id: t.id,
                name: t.name.clone(),
                tool: t.tool,
                options: t.options,
                sheets: t
                    .sheets
                    .iter()
                    .map(|(i, names)| {
                        (
                            inputs.get(*i).copied().unwrap_or(Input::Slot(None, *i)),
                            names.clone(),
                        )
                    })
                    .collect(),
                inputs,
            });
        }
    }
    pub fn example(&mut self, example: usize, defaults: &Defaults) {
        self.steps.clear();
        if example == 0 {
            self.add(
                Resize,
                Options {
                    limit: 1280,
                    ..defaults.get(Resize)
                },
            );
            self.add(
                Convert,
                Options {
                    format: Format::Webp,
                    ..defaults.get(Convert)
                },
            );
        } else {
            self.add(Images, defaults.get(Images));
            if example == 2 {
                self.add(Merge, defaults.get(Merge));
                let pdfs = self
                    .originals()
                    .into_iter()
                    .filter(|f| Merge.accepts(f.kind))
                    .map(|f| f.key);
                let count = self.steps[1].inputs.len();
                self.steps[1].inputs.extend(pdfs);
                if self.steps[1].inputs.len() == count {
                    self.steps[1].inputs.push(Input::Slot(None, 0));
                }
            }
        }
    }
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Defaults(BTreeMap<String, Options>);
impl Defaults {
    pub fn get(&self, tool: Tool) -> Options {
        self.0.get(tool.label()).copied().unwrap_or_default()
    }
    pub fn set(&mut self, tool: Tool, opt: Option<Options>) {
        if let Some(o) = opt {
            self.0.insert(tool.label().into(), o);
        } else {
            self.0.remove(tool.label());
        }
    }
    pub fn custom(&self, tool: Tool) -> bool {
        self.0.contains_key(tool.label())
    }
    pub fn empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn effective(&self, shelf: &Self) -> Self {
        let mut result = self.clone();
        result.0.extend(shelf.0.clone());
        result
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Library {
    #[serde(default)]
    pub privacy: redact::Preferences,
    #[serde(default)]
    pub last_pdf_dir: Option<PathBuf>,
    #[serde(default)]
    pub languages: Option<ocr::models::Languages>,
    #[serde(default)]
    pub video: super::video::Library,
    pub defaults: Defaults,
    pub recipes: BTreeMap<String, Recipe>,
}
pub(super) struct Store {
    file: PathBuf,
    pub library: Library,
    pub unreadable: bool,
    snapshot: Snapshot,
}
impl Library {
    pub fn dependent_recipes(&self, id: &str) -> Vec<&str> {
        self.recipes
            .iter()
            .filter_map(|(name, r)| {
                r.0.iter()
                    .any(|t| t.tool.uses_ocr() && t.options.ocr.languages.contains(id))
                    .then_some(name.as_str())
            })
            .collect()
    }
}
fn decode(bytes: &[u8]) -> Option<Library> {
    serde_json::from_slice::<Library>(bytes).ok().filter(|v| {
        v.video.valid()
            && v.recipes.values().all(|r| {
                let ids: HashMap<_, _> = r.0.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
                !r.0.is_empty()
                    && r.0.len() <= MAX_STEPS
                    && ids.len() == r.0.len()
                    && r.0.iter().all(|t| t.rules.len() <= 512)
            })
    })
}

pub(crate) fn valid_store(bytes: &[u8]) -> bool {
    decode(bytes).is_some()
}

impl Store {
    pub fn results(&self) -> PathBuf {
        self.file.with_file_name("Results")
    }
    pub fn open(file: PathBuf) -> Self {
        let content = match fs::read(&file) {
            Ok(bytes) => Snapshot::read(&bytes, decode),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Some((Snapshot::default(), Library::default()))
            }
            Err(_) => None,
        };
        let unreadable = content.is_none();
        let (snapshot, content) = content.unwrap_or_default();
        Self {
            file,
            unreadable,
            snapshot,
            library: content,
        }
    }
    pub fn update(&mut self, change: impl FnOnce(&mut Library)) -> io::Result<()> {
        if self.unreadable {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut next = self.library.clone();
        change(&mut next);
        self.snapshot.save(&self.file, &next)?;
        self.library = next;
        Ok(())
    }
}

#[test]
fn extensions_follow_surviving_steps_and_never_resurrect_a_deleted_recipe() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("flows.json");
    let mut store = Store::open(file.clone());
    let mut plan = Plan {
        files: vec![],
        steps: vec![],
    };
    plan.add(Tool::Resize, Options::default());
    plan.add(Tool::Compress, Options::default());
    store
        .update(|lib| {
            lib.recipes.insert("adjust".into(), plan.recipe());
        })
        .unwrap();
    let mut raw: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    raw["recipes"]["adjust"][0]["future"] = true.into();
    fs::write(&file, serde_json::to_vec(&raw).unwrap()).unwrap();
    let mut store = Store::open(file.clone());
    store
        .update(|lib| {
            let steps = &mut lib.recipes.get_mut("adjust").unwrap().0;
            steps[0].name = "Edited".into();
            steps.swap(0, 1);
        })
        .unwrap();
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(data["recipes"]["adjust"][1]["future"], true);
    assert_eq!(data["recipes"]["adjust"][1]["name"], "Edited");
    assert!(data["recipes"]["adjust"][0].get("future").is_none());
    store.update(|lib| lib.recipes.clear()).unwrap();
    assert!(Store::open(file).library.recipes.is_empty());
}
