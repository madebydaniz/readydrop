use super::*;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, Write},
};
use tempfile::NamedTempFile;

// A complete ordered group can be rebound automatically. Partial or reordered groups
// become empty input slots, never an index or a filename from the previous shelf.
#[derive(Clone, Serialize, Deserialize)]
enum Rule {
    All(Option<Uuid>),
    Pick(Option<Uuid>),
}
#[derive(Clone, Serialize, Deserialize)]
struct Template {
    id: Uuid,
    name: String,
    tool: Tool,
    options: Options,
    rules: Vec<Rule>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Recipe(Vec<Template>);
impl Plan {
    pub fn recipe(&self) -> Recipe {
        let mut templates = vec![];
        for (n, s) in self.steps.iter().enumerate() {
            let choices = self.choices(n);
            let mut rules = vec![];
            let mut rest = s.inputs.as_slice();
            while let Some(first) = rest.first() {
                let source = first.producer();
                let group: Vec<_> = choices
                    .iter()
                    .filter(|x| x.key.producer() == source && s.tool.accepts(x.kind))
                    .map(|x| x.key)
                    .collect();
                if !group.is_empty() && rest.starts_with(&group) {
                    rules.push(Rule::All(source));
                    rest = &rest[group.len()..]
                } else {
                    rules.push(Rule::Pick(source));
                    rest = &rest[1..]
                }
            }
            templates.push(Template {
                id: s.id,
                name: s.name.clone(),
                tool: s.tool,
                options: s.options,
                rules,
            });
        }
        Recipe(templates)
    }
    pub fn load(&mut self, recipe: &Recipe) {
        self.steps.clear();
        for t in &recipe.0 {
            let choices = self.choices(self.steps.len());
            let mut inputs = vec![];
            for (slot, rule) in t.rules.iter().enumerate() {
                match *rule {
                    Rule::Pick(source) => inputs.push(Input::Slot(source, slot)),
                    Rule::All(source) => {
                        let before = inputs.len();
                        inputs.extend(
                            choices
                                .iter()
                                .filter(|i| i.key.producer() == source && t.tool.accepts(i.kind))
                                .map(|i| i.key),
                        );
                        if before == inputs.len() {
                            inputs.push(Input::Slot(source, slot));
                        }
                    }
                }
            }
            self.steps.push(Step {
                id: t.id,
                name: t.name.clone(),
                tool: t.tool,
                options: t.options,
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
    pub last_pdf_dir: Option<PathBuf>,
    #[serde(default)]
    pub video: super::video::Library,
    pub defaults: Defaults,
    pub recipes: BTreeMap<String, Recipe>,
}
pub(super) struct Store {
    file: PathBuf,
    pub library: Library,
    pub unreadable: bool,
}
impl Store {
    pub fn results(&self) -> PathBuf {
        self.file.with_file_name("Results")
    }
    pub fn open(file: PathBuf) -> Self {
        let content = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice::<Library>(&bytes).ok().filter(|v| {
                v.video.valid()
                    && v.recipes.values().all(|r| {
                        let ids: HashMap<_, _> =
                            r.0.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
                        !r.0.is_empty()
                            && r.0.len() <= MAX_STEPS
                            && ids.len() == r.0.len()
                            && r.0.iter().all(|t| t.rules.len() <= 512)
                    })
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Library::default()),
            Err(_) => None,
        };
        Self {
            file,
            unreadable: content.is_none(),
            library: content.unwrap_or_default(),
        }
    }
    pub fn update(&mut self, change: impl FnOnce(&mut Library)) -> io::Result<()> {
        if self.unreadable {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut next = self.library.clone();
        change(&mut next);
        let mut tmp =
            NamedTempFile::new_in(self.file.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        tmp.write_all(&serde_json::to_vec_pretty(&next)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.file)?;
        self.library = next;
        Ok(())
    }
}
