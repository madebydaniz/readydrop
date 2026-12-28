use super::*;
use crate::{identity::Identity, shelf::Source};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
};

pub(super) const CHANGED: &str = "flow-changed";
pub(super) const READ: &str = "flow-read";
pub(super) const MISSING: &str = "flow-missing";
pub(super) const EMPTY: &str = "flow-empty";
pub(super) const MAX_STEPS: usize = 16;
const MAX_INPUT: u64 = 128 << 20;

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Stamp {
    pub identity: Identity,
    pub hash: [u8; 32],
    modified: Option<std::time::SystemTime>,
}

impl Stamp {
    pub fn read(path: &Path, expected: Option<&Identity>) -> Result<(Self, Vec<u8>)> {
        let (id, meta) = Identity::at(path).map_err(|_| READ)?;
        if !meta.is_file() {
            return Err(UNSUPPORTED);
        }
        if expected.is_some_and(|e| *e != id) {
            return Err(CHANGED);
        }
        if meta.len() > MAX_INPUT {
            return Err(LIMIT);
        }
        let f = File::open(path).map_err(|_| READ)?;
        Self::read_open(path, &f, id, meta)
    }

    fn read_open(
        path: &Path,
        f: &File,
        id: Identity,
        meta: std::fs::Metadata,
    ) -> Result<(Self, Vec<u8>)> {
        if Identity::of(f).map_err(|_| READ)? != id {
            return Err(CHANGED);
        }
        let mut data = Vec::new();
        f.take(MAX_INPUT + 1)
            .read_to_end(&mut data)
            .map_err(|_| READ)?;
        let (current, status) = Identity::at(path).map_err(|_| READ)?;
        let modified = meta.modified().ok();
        if data.len() as u64 != meta.len()
            || current != id
            || status.len() != meta.len()
            || status.modified().ok() != modified
            || !status.is_file()
        {
            return Err(CHANGED);
        }
        Ok((
            Self {
                identity: id,
                modified,
                hash: Sha256::digest(&data).into(),
            },
            data,
        ))
    }
    pub fn verify_locked(&self, path: &Path, file: &File) -> Result<()> {
        let (id, meta) = Identity::at(path).map_err(|_| READ)?;
        if id != self.identity
            || !meta.is_file()
            || meta.len() > MAX_INPUT
            || meta.modified().ok() != self.modified
        {
            return Err(CHANGED);
        }
        let (stamp, _) = Self::read_open(path, file, id, meta)?;
        if *self != stamp {
            return Err(CHANGED);
        }
        Ok(())
    }

    pub fn checked(&self, path: &Path) -> Result<Vec<u8>> {
        let (now, data) = Self::read(path, Some(&self.identity))?;
        if now != *self {
            return Err(CHANGED);
        }
        Ok(data)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) enum Input {
    Shelf(Uuid),
    Output { step: Uuid, item: Uuid },
    Slot(Option<Uuid>, usize),
}
impl Input {
    pub fn output(step: Uuid, tool: u8, source: Option<Self>) -> Self {
        let mut hash = Sha256::new();
        hash.update([tool]);
        match source {
            Some(Self::Shelf(id)) => hash.update(id.as_bytes()),
            Some(Self::Output { step, item }) => {
                hash.update(step.as_bytes());
                hash.update(item.as_bytes());
            }
            Some(Self::Slot(..)) => unreachable!(),
            None => (),
        }
        let item = Uuid::from_bytes(hash.finalize()[..16].try_into().unwrap());
        Self::Output { step, item }
    }
    pub fn validate(inputs: &[Self]) -> Result<()> {
        if inputs.is_empty() {
            return Err(EMPTY);
        }
        if inputs.len() > 512 {
            return Err(LIMIT);
        }
        if inputs.iter().collect::<HashSet<_>>().len() != inputs.len() {
            return Err("flow-duplicate");
        }
        Ok(())
    }

    pub fn toggle(inputs: &mut Vec<Self>, key: Self) -> Option<Self> {
        if inputs.contains(&key) {
            inputs.retain(|k| *k != key);
        } else if let Some(slot) = inputs
            .iter_mut()
            .find(|k| matches!(k, Self::Slot(source, _) if *source == key.producer()))
        {
            return Some(std::mem::replace(slot, key));
        } else {
            inputs.push(key);
        }
        None
    }

    pub fn producer(self) -> Option<Uuid> {
        match self {
            Self::Output { step, .. } => Some(step),
            Self::Shelf(_) => None,
            Self::Slot(step, _) => step,
        }
    }
}
pub(super) struct InputGroup {
    pub producer: Option<Uuid>,
    pub keys: Vec<Input>,
}

impl InputGroup {
    pub fn new(producer: Option<Uuid>, choices: impl Iterator<Item = Input>) -> Self {
        let mut seen = HashSet::new();
        let keys = choices
            .filter(|k| {
                k.producer() == producer && !matches!(k, Input::Slot(..)) && seen.insert(*k)
            })
            .collect();
        Self { producer, keys }
    }
    pub fn apply(&self, inputs: &mut Vec<Input>, all: bool) {
        // Preserve the interleaving and order of all other groups.
        let keys = if all { self.keys.as_slice() } else { &[] };
        let mut next = keys.iter().copied();
        inputs.retain_mut(|k| {
            if k.producer() != self.producer {
                return true;
            }
            if let Some(replacement) = next.next() {
                *k = replacement;
                true
            } else {
                false
            }
        });
        inputs.extend(next);
    }
}

#[derive(Clone)]
pub(super) struct Original {
    pub managed: bool,
    pub key: Input,
    pub path: PathBuf,
    pub info: Result<(Stamp, Kind)>,
    pub alpha: bool,
    pub sheets: Vec<markdown::Sheet>,
}
impl Original {
    pub fn scan(source: Source) -> Self {
        let path = source.path;
        source.reference.remember(&path);
        let mut alpha = false;
        let mut sheets = vec![];
        let info = if source.content.textual() {
            Err("flow-unsupported")
        } else if source.directory {
            Err("flow-folder")
        } else {
            Stamp::read(&path, source.reference.identity().as_ref()).and_then(|(stamp, data)| {
                let kind = if is_pdf(&data) {
                    pdf::scan(&data)?
                } else if markdown::office(&path) {
                    markdown::scan(&path, &data, &mut sheets)?
                } else {
                    let picture = pixels::decode(&data)?;
                    alpha = picture.has_alpha();
                    picture.kind()
                };
                Ok((stamp, kind))
            })
        };
        Self {
            key: Input::Shelf(Uuid::new_v4()),
            managed: source.content.managed(),
            path,
            alpha,
            sheets,
            info,
        }
    }
}
#[derive(Clone, Debug)]
pub(super) struct Step {
    pub id: Uuid,
    pub name: String,
    pub tool: Tool,
    pub options: Options,
    pub inputs: Vec<Input>,
    pub sheets: HashMap<Input, Vec<String>>,
}
impl Step {
    pub fn new(tool: Tool, options: Options) -> Self {
        let name = match tool {
            Resize => "Resized",
            Convert => "Converted",
            Strip => "Clean",
            Compress => "Compressed",
            Images => "Images",
            Merge => "Merged",
            Combine => "Document",
            Optimize => "Optimized",
            Extract => "Extracted Text",
            Searchable => "Searchable",
            Word => "Word",
            Markdown => "Markdown",
        };
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            tool,
            options,
            inputs: vec![],
            sheets: Default::default(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty()
            || self.name.len() > 160
            || matches!(self.name.as_str(), "." | "..")
            || !crate::transfer::batch_rename::valid(&self.name)
        {
            return Err("flow-invalid-name");
        }
        if self.tool == Merge && self.inputs.len() < 2 {
            return Err("flow-merge-minimum");
        }
        Input::validate(&self.inputs)?;
        self.validate_options()
    }
    pub fn toggle_input(&mut self, key: Input) {
        if let Some(slot) = Input::toggle(&mut self.inputs, key)
            && let Some(sheets) = self.sheets.remove(&slot)
        {
            self.sheets.insert(key, sheets);
        }
    }

    pub fn select_inputs(&mut self, group: &InputGroup, all: bool) {
        if all && self.inputs.iter().any(|k| matches!(k, Input::Slot(..))) {
            for &key in &group.keys {
                if !self.inputs.contains(&key) {
                    self.toggle_input(key);
                }
            }
        }
        group.apply(&mut self.inputs, all);
    }

    pub(super) fn validate_options(&self) -> Result<()> {
        if self.tool == Markdown
            && self
                .inputs
                .iter()
                .any(|k| self.sheets.get(k).is_some_and(Vec::is_empty))
        {
            return Err("md-no-sheets");
        }
        if self.tool == Strip && self.options.metadata.empty() {
            return Err("quick-select-tags");
        }
        if self.tool.uses_ocr() && self.options.ocr.languages.empty() {
            return Err("ocr-language");
        }
        if self.tool == Resize && !(1..=16384).contains(&self.options.limit) {
            return Err("flow-dimension");
        }
        if self.tool.document() && self.options.margin > 250 {
            return Err("flow-margin-error");
        }
        Ok(())
    }
    fn output(&self, source: Option<&Item>, kind: Kind) -> Item {
        let key = Input::output(self.id, self.tool as u8, source.map(|i| i.key));
        let stem = if let Some(i) = source.filter(|_| matches!(self.tool, Word | Markdown)) {
            Path::new(&i.name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else if let Some(source) = source.filter(|_| self.inputs.len() > 1) {
            let stem = Path::new(&source.name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            format!("{} - {}", self.name, stem)
        } else {
            self.name.clone()
        };
        Item {
            key,
            name: format!("{}.{}", stem, kind.ext()),
            kind,
        }
    }
    fn outputs(&self, available: &HashMap<Input, Item>) -> Result<Vec<Item>> {
        self.validate()?;
        let items = self
            .inputs
            .iter()
            .map(|k| {
                available
                    .get(k)
                    .filter(|i| self.tool.accepts(i.kind))
                    .ok_or(MISSING)
            })
            .collect::<Result<Vec<_>>>()?;
        if self.tool == Markdown
            && self.options.markdown.mode != markdown::Mode::Off
            && self.options.ocr.languages.empty()
            && items
                .iter()
                .any(|i| matches!(i.kind, Kind::Pdf(_) | Kind::ReadPdf(_)))
        {
            return Err("ocr-language");
        }
        if self.tool.combined() {
            let pages = items.iter().map(|i| i.kind.pages()).sum();
            if pages > 1000 {
                return Err(LIMIT);
            }
            return Ok(vec![self.output(
                None,
                if self.tool == Extract {
                    Kind::Text
                } else {
                    Kind::Pdf(pages)
                },
            )]);
        }
        let o = self.options;
        items
            .into_iter()
            .map(|i| {
                let kind = match (self.tool, i.kind) {
                    (Resize, Kind::Image(f, w, h)) => {
                        let (w, h) = pixels::dimensions(w, h, o)?;
                        Kind::Image(f, w, h)
                    }
                    (Markdown, _) => Kind::Markdown,
                    (Word, _) => Kind::Docx,
                    (Convert, Kind::Image(_, w, h)) => Kind::Image(o.format, w, h),
                    _ => i.kind,
                };
                if self.tool != Strip
                    && matches!(kind, Kind::Image(Format::Jpeg, ..))
                    && !(1..=100).contains(&o.quality)
                {
                    return Err("flow-quality-error");
                }
                Ok(self.output(Some(i), kind))
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub(super) struct Item {
    pub key: Input,
    pub name: String,
    pub kind: Kind,
}
#[derive(Clone)]
pub(super) struct Graph<F, S> {
    pub files: Vec<F>,
    pub steps: Vec<S>,
}
impl<F, S> Default for Graph<F, S> {
    fn default() -> Self {
        Self {
            files: vec![],
            steps: vec![],
        }
    }
}
pub(super) type Plan = Graph<Original, Step>;
impl Plan {
    pub(super) fn has_pdf(&self, s: &Step) -> bool {
        s.inputs.iter().any(|key| {
            key.producer().is_some()
                || self.files.iter().any(|f| {
                    f.key == *key && matches!(f.info, Ok((_, Kind::Pdf(_) | Kind::ReadPdf(_))))
                })
        })
    }
    pub(super) fn needs_models(&self, s: &Step) -> bool {
        s.tool.uses_ocr()
            || (s.tool == Markdown
                && s.options.markdown.mode != markdown::Mode::Off
                && self.has_pdf(s))
    }
    pub(super) fn quick_output(&self, step: &Step) -> QuickOutput {
        let managed = self
            .files
            .iter()
            .any(|f| f.managed && step.inputs.contains(&f.key));
        step.tool.quick_output(managed)
    }

    pub fn originals(&self) -> Vec<Item> {
        self.files
            .iter()
            .filter_map(|f| {
                Some(Item {
                    key: f.key,
                    name: f.path.file_name()?.to_string_lossy().into_owned(),
                    kind: f.info.as_ref().ok()?.1,
                })
            })
            .collect()
    }
    pub fn preview(&self) -> Vec<Result<Vec<Item>>> {
        let mut available: HashMap<_, _> =
            self.originals().into_iter().map(|f| (f.key, f)).collect();
        let mut ids = HashSet::new();
        self.steps
            .iter()
            .map(|s| {
                if !ids.insert(s.id) {
                    return Err(MISSING);
                }
                let rows = s.outputs(&available)?;
                for row in &rows {
                    available.insert(row.key, row.clone());
                }
                Ok(rows)
            })
            .collect()
    }
    pub fn choices(&self, at: usize) -> Vec<Item> {
        let mut files = self.originals();
        files.extend(self.preview().into_iter().take(at).flatten().flatten());
        files
    }
    pub fn add(&mut self, tool: Tool, options: Options) {
        let mut step = Step::new(tool, options);
        let last = self.steps.last().map(|s| s.id);
        step.inputs = self
            .choices(self.steps.len())
            .into_iter()
            .filter(|i| i.key.producer() == last && tool.accepts(i.kind))
            .map(|i| i.key)
            .collect();
        self.steps.push(step);
    }
}
