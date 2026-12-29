use crate::merge::Entry;
use crate::projects::{Key, Library, Output, Project};
use alloc::collections::{BTreeMap, BTreeSet};

const MAIN: &str = "runtime";
const TEST: &str = "testRuntime";
const PROCESSOR: &str = "annotationProcessor";
const TEST_PROCESSOR: &str = "testAnnotationProcessor";

pub(crate) type Bundles = BTreeMap<String, Vec<usize>>;

pub(crate) fn bundles(output: &Output, entries: &[Entry]) -> Bundles {
    let indexes: BTreeMap<&Key, usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.bom)
        .map(|(index, entry)| (&entry.key, index))
        .collect();
    let moved: Vec<&Project> = output
        .projects
        .iter()
        .filter(|project| project.listed && !project.makes_plugins && project.error.is_none())
        .collect();
    let modules: BTreeMap<&str, &Project> = moved
        .iter()
        .filter_map(|&project| Some((project.module.as_deref()?, project)))
        .collect();
    let members = |projects: &[&Project], wanted: fn(&Library) -> bool| -> BTreeSet<usize> {
        projects
            .iter()
            .flat_map(|project| &project.libraries)
            .filter(|library| wanted(library))
            .filter_map(|library| indexes.get(&library.key()).copied())
            .collect()
    };
    let processors = |names: &[String]| -> BTreeSet<usize> {
        entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| !entry.bom && names.contains(&entry.key.module))
            .map(|(index, _)| index)
            .collect()
    };
    let mut folders: BTreeMap<&str, (BTreeSet<usize>, BTreeSet<usize>)> = BTreeMap::new();
    let mut compiled: BTreeMap<&str, (BTreeSet<usize>, BTreeSet<usize>)> = BTreeMap::new();
    for &project in &moved {
        let main = members(&closure(&modules, project), |library| library.runtime);
        let needed: Vec<&Project> = project
            .test_projects
            .iter()
            .filter_map(|module| modules.get(module.as_str()).copied())
            .flat_map(|needed| closure(&modules, needed))
            .collect();
        let mut test = members(&needed, |library| library.runtime);
        test.extend(members(&[project], |library| library.test_runtime));
        let folder = folders.entry(folder(&project.file)).or_default();
        folder.0.extend(main);
        folder.1.extend(test);
        let used = compiled.entry(self::folder(&project.file)).or_default();
        used.0.extend(processors(&project.processors));
        used.1.extend(processors(&project.test_processors));
    }
    let mut bundles = Bundles::new();
    for (name, (main, test)) in &folders {
        let extra: Vec<usize> = test.difference(main).copied().collect();
        add(
            &mut bundles,
            &folders,
            name,
            [(MAIN, main.iter().copied().collect()), (TEST, extra)],
        );
    }
    for (name, (main, test)) in &compiled {
        add(
            &mut bundles,
            &compiled,
            name,
            [
                (PROCESSOR, main.iter().copied().collect()),
                (TEST_PROCESSOR, test.iter().copied().collect()),
            ],
        );
    }
    bundles
}

fn add(
    bundles: &mut Bundles,
    folders: &BTreeMap<&str, (BTreeSet<usize>, BTreeSet<usize>)>,
    name: &str,
    wanted: [(&str, Vec<usize>); 2],
) {
    let inherits = ancestors(name).any(|above| {
        folders
            .get(above)
            .is_some_and(|(used, tried)| !used.is_empty() || !tried.is_empty())
    });
    for (bundle, listed) in wanted {
        if !listed.is_empty() || inherits {
            bundles
                .entry(format!("{bundle}{}", suffix(name)))
                .or_default()
                .extend(listed);
        }
    }
}

fn closure<'output>(
    modules: &BTreeMap<&str, &'output Project>,
    start: &'output Project,
) -> Vec<&'output Project> {
    let mut seen = BTreeSet::new();
    let mut found = vec![start];
    let mut next = 0;
    while let Some(&project) = found.get(next) {
        next += 1;
        for module in &project.runtime_projects {
            if let Some(&needed) = modules.get(module.as_str())
                && seen.insert(module.as_str())
            {
                found.push(needed);
            }
        }
    }
    found
}

fn folder(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn ancestors(name: &str) -> impl Iterator<Item = &str> {
    core::iter::successors((!name.is_empty()).then(|| folder(name)), |above| {
        (!above.is_empty()).then(|| folder(above))
    })
}

fn suffix(folder: &str) -> String {
    if folder.is_empty() {
        return String::new();
    }
    let words: String = folder
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect();
    format!("-{words}")
}
