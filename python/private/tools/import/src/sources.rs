use crate::{MANIFEST, manifest};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_import::code::Project;
use dx_import::{Request, Unmoved};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Other,
    Pipfile,
    Pyproject,
    Requirements,
    SetupCfg,
    SetupPy,
}

fn split(file: &str) -> (&str, &str) {
    file.rsplit_once('/').unwrap_or(("", file))
}

fn kind_of(file: &str) -> Kind {
    match split(file).1 {
        MANIFEST => Kind::Pyproject,
        "Pipfile" => Kind::Pipfile,
        "setup.cfg" => Kind::SetupCfg,
        "setup.py" => Kind::SetupPy,
        name => match name.rsplit_once('.') {
            Some((_, "txt" | "in")) => Kind::Requirements,
            _ => Kind::Other,
        },
    }
}

pub(crate) fn project_folder(file: &str) -> &str {
    let (folder, _) = split(file);
    match split(folder) {
        (parent, "requirements") if kind_of(file) == Kind::Requirements => parent,
        _ => folder,
    }
}

pub(crate) type Files = Vec<(String, Project)>;

const CONSTRAINT_FILE: &str = "constraint-file:";

pub(crate) fn drop_constraint_files(root: &Path, projects: &mut Files) {
    let limits: BTreeSet<PathBuf> = projects
        .iter()
        .flat_map(|(_, project)| project.settings.keys())
        .filter_map(|key| key.strip_prefix(CONSTRAINT_FILE))
        .filter_map(|file| fs::canonicalize(file).ok())
        .collect();
    projects.retain(|(file, _)| {
        fs::canonicalize(root.join(file)).map_or(true, |found| !limits.contains(&found))
    });
}

pub(crate) fn only_requirements(files: &[(String, Project)]) -> bool {
    files
        .iter()
        .all(|(file, _)| kind_of(file) == Kind::Requirements)
}

pub(crate) fn by_folder(projects: Files) -> BTreeMap<String, Files> {
    let mut folders: BTreeMap<String, Files> = BTreeMap::new();
    for (file, project) in projects {
        let folder = project_folder(&file).to_owned();
        folders.entry(folder).or_default().push((file, project));
    }
    folders
}

pub(crate) fn chosen(request: &Request) -> (Vec<String>, Vec<Unmoved>) {
    let mut folders: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for file in &request.files {
        if kind_of(file) != Kind::Pyproject || !manifest::has_only_settings(request, file) {
            folders.entry(project_folder(file)).or_default().push(file);
        }
    }
    let mut files = Vec::new();
    let mut unmoved = Vec::new();
    for found in folders.into_values() {
        let first = |kind: Kind| found.iter().copied().find(|file| kind_of(file) == kind);
        let pyproject = first(Kind::Pyproject);
        let lister = match pyproject {
            Some(file) if manifest::names_listing_tool(request, file) => Some(file),
            _ => first(Kind::Pipfile),
        };
        for &file in &found {
            let kind = kind_of(file);
            let covered = match kind {
                Kind::Pipfile | Kind::Requirements => lister.filter(|&other| other != file),
                Kind::SetupCfg if first(Kind::SetupPy).is_some() => continue,
                Kind::SetupCfg | Kind::SetupPy if pyproject.is_some() => continue,
                Kind::Other | Kind::Pyproject | Kind::SetupCfg | Kind::SetupPy => None,
            };
            match covered {
                None => files.push(file.to_owned()),
                Some(other) => unmoved.push(Unmoved {
                    file: file.to_owned(),
                    line: None,
                    next: "add what it lacks by hand".to_owned(),
                    what: format!("not read, because {other} lists the packages"),
                }),
            }
        }
    }
    unmoved.extend(
        files
            .iter()
            .filter(|file| kind_of(file) == Kind::Pyproject)
            .filter_map(|file| manifest::settings_left(request, file)),
    );
    files.sort();
    (files, unmoved)
}
