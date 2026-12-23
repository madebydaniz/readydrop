use super::super::{
    plan::{Graph, MAX_STEPS, MISSING},
    recipes::Rule,
};
use super::*;
use crate::shelf::Source;
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
pub(super) struct Clip {
    pub key: Input,
    pub source: Source,
    pub selected: bool,
}
impl Clip {
    pub fn new(source: Source, selected: bool) -> Self {
        Self {
            key: Input::Shelf(Uuid::new_v4()),
            source,
            selected,
        }
    }
}

pub(super) type Plan = Graph<Clip, Step>;

#[derive(Clone)]
pub(super) struct Choice {
    pub key: Input,
    pub file: usize,
    pub stage: Option<usize>,
    container: Option<Container>,
}
impl Choice {
    fn accepts(&self, tool: Tool) -> bool {
        self.container.is_some_and(|c| c != Container::Gif)
            && (tool != Tool::Strip
                || matches!(self.container, Some(Container::Mp4 | Container::Mov)))
    }
}
impl Step {
    fn output_key(&self, key: Input) -> Input {
        Input::output(self.id, self.tool as u8, Some(key))
    }
    fn check(&self) -> Result<()> {
        if matches!(self.tool, Tool::Convert | Tool::Compress)
            && !Encoding::from_step(self).valid(self.tool)
        {
            return Err(INVALID.into());
        }
        if self.tool == Tool::Strip && self.metadata.empty() {
            return Err("quick-select-tags".into());
        }
        Ok(())
    }
}

pub(super) struct Link {
    pub from: Option<usize>,
    pub key: Input,
    pub stage: usize,
    pub publish: bool,
}

// Only this executor uses local indices. Flow and presets address nodes by UUID.
pub(super) struct Task {
    pub source: Source,
    pub steps: Vec<Step>,
    pub links: Vec<Link>,
}
impl Task {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            steps: vec![],
            links: vec![],
        }
    }
    fn push(&mut self, step: &Step, stage: usize, from: Option<usize>, key: Input, publish: bool) {
        let mut op = step.clone();
        op.inputs = Vec::new();
        self.steps.push(op);
        self.links.push(Link {
            from,
            key,
            stage,
            publish,
        });
    }
}
impl Plan {
    fn catalog(&self, end: usize) -> Vec<Choice> {
        let mut rows: Vec<_> = self
            .files
            .iter()
            .enumerate()
            .map(|(file, clip)| Choice {
                key: clip.key,
                file,
                stage: None,
                container: Container::for_path(&clip.source.path),
            })
            .collect();
        let mut by_key: HashMap<_, _> = rows.iter().enumerate().map(|(n, r)| (r.key, n)).collect();
        for (stage, step) in self.steps.iter().take(end).enumerate() {
            for input in &step.inputs {
                let Some(&pos) = by_key.get(input) else {
                    continue;
                };
                let original = &rows[pos];
                if !original.accepts(step.tool) {
                    continue;
                }
                let row = Choice {
                    key: step.output_key(*input),
                    file: original.file,
                    stage: Some(stage),
                    container: match step.tool {
                        Tool::Convert => Some(step.output.container),
                        Tool::Gif => Some(Container::Gif),
                        _ => original.container,
                    },
                };
                by_key.insert(row.key, rows.len());
                rows.push(row);
            }
        }
        rows
    }
    pub fn choices(&self, n: usize, tool: Tool) -> Vec<Choice> {
        self.catalog(n)
            .into_iter()
            .filter(|row| row.accepts(tool))
            .collect()
    }
    fn defaults_for(&self, n: usize, tool: Tool) -> Vec<Input> {
        self.choices(n, tool)
            .into_iter()
            .filter(|r| r.stage.is_some() || self.files[r.file].selected)
            .map(|r| r.key)
            .collect()
    }
    pub fn append(&mut self, mut step: Step) {
        let last = self
            .steps
            .last()
            .filter(|s| s.tool != Tool::Gif)
            .map(|s| s.id);
        step.inputs = self
            .defaults_for(self.steps.len(), step.tool)
            .into_iter()
            .filter(|k| k.producer() == last)
            .collect();
        self.steps.push(step);
    }
    pub fn validate(&self) -> Result<()> {
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(INVALID.into());
        }
        let mut ids = HashSet::new();
        for s in &self.steps {
            if !ids.insert(s.id) {
                return Err(MISSING.into());
            }
            s.check()?;
            Input::validate(&s.inputs)?;
        }
        let rows = self.catalog(self.steps.len());
        if rows.len() != self.files.len() + self.steps.iter().map(|s| s.inputs.len()).sum::<usize>()
        {
            return Err(MISSING.into());
        }
        Ok(())
    }
    pub fn tasks(&self) -> Result<Vec<Task>> {
        self.validate()?;
        let mut tasks: Vec<_> = self
            .files
            .iter()
            .map(|f| Task::new(f.source.clone()))
            .collect();
        let mut route: HashMap<_, _> = self
            .files
            .iter()
            .enumerate()
            .map(|(n, f)| (f.key, (n, None)))
            .collect();
        let used: HashSet<_> = self
            .steps
            .iter()
            .flat_map(|s| &s.inputs)
            .filter_map(|k| k.producer())
            .collect();
        for (stage, s) in self.steps.iter().enumerate() {
            for input in &s.inputs {
                let &(file, from) = route.get(input).ok_or(MISSING)?;
                let task = &mut tasks[file];
                let key = s.output_key(*input);
                route.insert(key, (file, Some(task.steps.len())));
                task.push(s, stage, from, key, s.keep || !used.contains(&s.id));
            }
        }
        tasks.retain(|t| !t.steps.is_empty());
        Ok(tasks)
    }
    pub fn sample(&self, n: usize) -> Option<(Source, Vec<Step>)> {
        let step = self.steps.get(n)?;
        let mut key = *step.inputs.first()?;
        let mut out = vec![];
        if step.tool != Tool::Crop {
            out.push(step.clone());
        }
        for parent in self.steps[..n].iter().rev() {
            if key.producer() == Some(parent.id) {
                key = *parent
                    .inputs
                    .iter()
                    .find(|k| !matches!(k, Input::Slot(..)) && parent.output_key(**k) == key)?;
                out.push(parent.clone());
            }
        }
        out.reverse();
        Some((
            self.files.iter().find(|f| f.key == key)?.source.clone(),
            out,
        ))
    }
    pub fn recipe(&self) -> Recipe {
        Recipe {
            version: 2,
            steps: self
                .steps
                .iter()
                .enumerate()
                .map(|(n, s)| {
                    let rules = Rule::capture(&s.inputs, &self.defaults_for(n, s.tool));
                    let mut step = s.clone();
                    step.inputs = Vec::new();
                    Template { step, rules }
                })
                .collect(),
        }
    }
    pub fn load(&mut self, recipe: &Recipe) {
        self.steps.clear();
        for t in &recipe.steps {
            let mut step = t.step.clone();
            step.inputs = Rule::bind(&t.rules, &self.defaults_for(self.steps.len(), step.tool));
            self.steps.push(step);
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Template {
    step: Step,
    rules: Vec<Rule>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(try_from = "Stored")]
pub(super) struct Recipe {
    version: u8,
    steps: Vec<Template>,
}

#[derive(Deserialize)]
struct Legacy {
    from: Option<usize>,
    #[serde(flatten)]
    step: Step,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Current { version: u8, steps: Vec<Template> },
    Legacy(Vec<Legacy>),
}
impl TryFrom<Stored> for Recipe {
    type Error = &'static str;
    fn try_from(value: Stored) -> std::result::Result<Self, Self::Error> {
        let recipe = match value {
            Stored::Current { version, steps } => Self { version, steps },
            Stored::Legacy(old) => {
                let mut steps: Vec<Template> = vec![];
                for item in old {
                    let source = item
                        .from
                        .map(|i| steps.get(i).map(|t| t.step.id).ok_or(MISSING))
                        .transpose()?;
                    steps.push(Template {
                        step: item.step,
                        rules: vec![Rule::All(source)],
                    });
                }
                Self { version: 2, steps }
            }
        };
        recipe.valid().then_some(recipe).ok_or(INVALID)
    }
}
impl Recipe {
    pub fn valid(&self) -> bool {
        let mut seen = HashMap::new();
        self.version == 2
            && (1..=MAX_STEPS).contains(&self.steps.len())
            && self.steps.iter().all(|t| {
                t.step.check().is_ok()
                    && (1..=512).contains(&t.rules.len())
                    && t.rules.iter().all(|r| {
                        let (Rule::All(id) | Rule::Pick(id)) = *r;
                        id.is_none_or(|id| seen.get(&id).is_some_and(|tool| *tool != Tool::Gif))
                    })
                    && seen.insert(t.step.id, t.step.tool).is_none()
            })
    }
    pub fn automatic(&self) -> bool {
        self.steps
            .iter()
            .all(|t| t.rules.iter().all(|r| matches!(r, Rule::All(_))))
    }
    pub fn task(&self, source: Source) -> Result<Task> {
        let mut plan = Plan {
            files: vec![Clip::new(source, true)],
            steps: vec![],
        };
        plan.load(self);
        plan.tasks()?.pop().ok_or_else(|| INVALID.into())
    }
}
