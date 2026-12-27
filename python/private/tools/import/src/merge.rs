use crate::sources;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_import::Unmoved;
use dx_import::code::{self, Listed, Package, Project};

const LOCKED: &str = "locked:";

#[derive(Clone, Debug, Default)]
pub(crate) struct Index {
    pub(crate) explicit: bool,
    pub(crate) url: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Merged {
    pub(crate) conflicts: Vec<(String, Vec<String>)>,
    pub(crate) constraints: BTreeSet<String>,
    pub(crate) default_index: Option<String>,
    pub(crate) indexes: BTreeMap<String, Index>,
    pub(crate) locked: BTreeSet<(String, String)>,
    pub(crate) names: BTreeMap<String, String>,
    pub(crate) only_this_python: bool,
    pub(crate) packages: Vec<Package>,
    pub(crate) python: String,
    pub(crate) python_version: String,
    pub(crate) sources: BTreeMap<String, String>,
}

impl Merged {
    pub(crate) fn is_empty(&self) -> bool {
        self.packages.is_empty() && self.names.is_empty()
    }

    pub(crate) fn settings(projects: &mut [(String, Project)]) -> (Self, Vec<Unmoved>) {
        let mut merged = Self::default();
        let mut unmoved = Vec::new();
        for (file, project) in &mut *projects {
            let (locked, others): (BTreeMap<_, _>, BTreeMap<_, _>) =
                core::mem::take(&mut project.settings)
                    .into_iter()
                    .partition(|(key, _)| key.starts_with(LOCKED));
            project.settings = locked;
            for (key, value) in others {
                unmoved.extend(merged.set(file, &key, value));
            }
        }
        for (_, project) in projects {
            project
                .packages
                .retain(|package| !merged.names.contains_key(&package.name));
        }
        (merged, unmoved)
    }

    pub(crate) fn with(&self, mut projects: Vec<(String, Project)>) -> (Self, Vec<Unmoved>) {
        let mut locked = BTreeMap::new();
        for (_, project) in &mut projects {
            for (key, version) in core::mem::take(&mut project.settings) {
                if let Some(name) = key.strip_prefix(LOCKED) {
                    let _first = locked.entry(name.to_owned()).or_insert(version);
                }
            }
        }
        agree(&mut projects);
        let (packages, unmoved) = code::merged(projects, Listed::Once);
        let merged = Self {
            locked: locked.into_iter().collect(),
            packages,
            ..self.clone()
        };
        (merged, unmoved)
    }

    pub(crate) fn with_every_requirement(&self, projects: Vec<(String, Project)>) -> Self {
        let mut packages = Vec::new();
        for files in sources::by_folder(projects.clone()).into_values() {
            packages.extend(self.with(files).0.packages);
        }
        Self {
            packages,
            ..self.with(projects).0
        }
    }

    pub(crate) fn asks_twice(&self) -> bool {
        let mut asked = BTreeMap::new();
        self.packages
            .iter()
            .filter(|package| !package.requirement.is_empty())
            .any(|package| {
                *asked.entry(&package.name).or_insert(&package.requirement) != &package.requirement
            })
    }

    pub(crate) fn python_range(&self) -> String {
        if self.only_this_python {
            format!("=={}.*", self.python_version)
        } else {
            format!(">={}", self.python_version)
        }
    }

    fn set(&mut self, file: &str, key: &str, value: String) -> Option<Unmoved> {
        match key.split_once(':').unwrap_or((key, "")) {
            ("constraint", _) => {
                let _new = self.constraints.insert(value);
            }
            ("default-index", _) => {
                let _first = self.default_index.get_or_insert(value);
            }
            ("explicit", name) => self.indexes.entry(name.to_owned()).or_default().explicit = true,
            ("index", name) => {
                let index = self.indexes.entry(name.to_owned()).or_default();
                if index.url.is_empty() {
                    index.url = value;
                } else if index.url != value {
                    return Some(Unmoved {
                        file: file.to_owned(),
                        line: None,
                        next: format!("another file calls {} {name}", index.url),
                        what: format!("the package index {value}"),
                    });
                }
            }
            ("name", _) => {
                let _file = self.names.entry(value).or_insert_with(|| file.to_owned());
            }
            ("python", _) => self.python = value,
            ("python-version", _) => self.python_version = value,
            ("source", name) => {
                let _index = self.sources.entry(name.to_owned()).or_insert(value);
            }
            _ => {}
        }
        None
    }
}

fn agree(projects: &mut [(String, Project)]) {
    let mut options: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut everywhere = BTreeSet::new();
    let packages = || projects.iter().flat_map(|(_, project)| &project.packages);
    for package in packages() {
        options
            .entry(package.name.clone())
            .or_default()
            .extend(package.options.iter().cloned());
        if package.when.is_empty() {
            let _new = everywhere.insert(package.name.clone());
        }
    }
    for (_, project) in projects {
        for package in &mut project.packages {
            if let Some(all) = options.get(&package.name) {
                package.options = all.iter().cloned().collect();
            }
            if everywhere.contains(&package.name) {
                package.when.clear();
            }
        }
    }
}
