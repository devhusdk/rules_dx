use std::collections::{BTreeMap, BTreeSet};

use dx_import::code::{self, Listed, Package, Project};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::Error;
use dx_manifest::Pyproject;
use std::fs;
use std::path::Path;

const PYPI: &str = "https://pypi.org/simple";
const MARKER: &str = " ; ";

#[inline]
pub fn import(python: &Path, request: &Request) -> Result<Imported, Error> {
    let request = Request {
        files: with_uncompiled(request)?,
        root: request.root.clone(),
    };
    let (manifest, unmoved) = manifest(code::driver(&request, python)?)?;
    Ok(Imported {
        manifest,
        unmoved,
        ..Imported::default()
    })
}

fn with_uncompiled(request: &Request) -> Result<Vec<String>, Error> {
    let mut files: BTreeSet<String> = request.files.iter().cloned().collect();
    for file in &request.files {
        let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
        let failed = |error: std::io::Error| Error::new(format!("{file}: {error}"));
        for entry in fs::read_dir(request.root.join(folder)).map_err(failed)? {
            let path = entry.map_err(failed)?.path();
            let name = path.file_name().and_then(|name| name.to_str());
            if let Some(name) = name
                && name.contains("requirements")
                && path.extension().is_some_and(|extension| extension == "in")
                && path.is_file()
                && !path.with_extension("txt").exists()
            {
                let _new = files.insert(if folder.is_empty() {
                    name.to_owned()
                } else {
                    format!("{folder}/{name}")
                });
            }
        }
    }
    Ok(files.into_iter().collect())
}

fn manifest(mut projects: Vec<(String, Project)>) -> Result<(String, Vec<Unmoved>), Error> {
    let indexes = indexes(&projects);
    name_with_extras_and_marker(&mut projects);
    let (packages, unmoved) = code::merged(projects, Listed::Once);
    let mut groups: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut everywhere = Vec::new();
    for package in &packages {
        let line = requirement(package);
        if package.groups.is_empty() {
            everywhere.push(line.clone());
        }
        for group in &package.groups {
            groups.entry(group).or_default().push(line.clone());
        }
    }
    let mut lines = vec!["[project]\nname = \"workspace\"\nversion = \"0.0.0\"\n".to_owned()];
    lines.push(list("dependencies", &everywhere));
    if !groups.is_empty() {
        lines.push("\n[dependency-groups]\n".to_owned());
        lines.extend(groups.iter().map(|(group, asked)| list(group, asked)));
    }
    for (url, default) in indexes {
        let default = if default { "default = true\n" } else { "" };
        lines.push(format!("\n[[tool.uv.index]]\nurl = {url:?}\n{default}"));
    }
    Ok((code::checked(&Pyproject, lines.concat())?, unmoved))
}

fn indexes(projects: &[(String, Project)]) -> BTreeMap<String, bool> {
    let mut found = BTreeMap::new();
    for url in projects
        .iter()
        .flat_map(|(_, project)| project.settings.keys())
    {
        if url.trim_end_matches('/') == PYPI {
            continue;
        }
        let default = projects
            .iter()
            .filter(|(_, project)| !project.packages.is_empty())
            .all(|(_, project)| {
                project
                    .settings
                    .get(url)
                    .is_some_and(|kind| kind == "default")
            });
        let _old = found.insert(url.clone(), default);
    }
    found
}

fn name_with_extras_and_marker(projects: &mut [(String, Project)]) {
    let mut extras: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unmarked = BTreeSet::new();
    let packages = || projects.iter().flat_map(|(_, project)| &project.packages);
    for package in packages() {
        let (asked, marker) = options(package);
        extras.entry(package.name.clone()).or_default().extend(
            asked
                .split(',')
                .filter(|extra| !extra.is_empty())
                .map(str::to_owned),
        );
        if marker.is_empty() {
            let _new = unmarked.insert(package.name.clone());
        }
    }
    for package in projects
        .iter_mut()
        .flat_map(|(_, project)| &mut project.packages)
    {
        let mut name = package.name.clone();
        if let Some(asked) = extras.get(&package.name).filter(|asked| !asked.is_empty()) {
            let asked: Vec<&str> = asked.iter().map(String::as_str).collect();
            name = format!("{name}[{}]", asked.join(","));
        }
        let (_, marker) = options(package);
        if !marker.is_empty() && !unmarked.contains(&package.name) {
            name = format!("{name}{MARKER}{marker}");
        }
        package.name = name;
    }
}

fn options(package: &Package) -> (&str, &str) {
    match package.options.as_slice() {
        [extras, marker] => (extras, marker),
        _ => ("", ""),
    }
}

fn requirement(package: &Package) -> String {
    let (name, marker) = package
        .name
        .split_once(MARKER)
        .map_or((package.name.as_str(), String::new()), |(name, marker)| {
            (name, format!("{MARKER}{marker}"))
        });
    let space = if package.requirement.starts_with('@') {
        " "
    } else {
        ""
    };
    format!("{name}{space}{}{marker}", package.requirement)
}

fn list(key: &str, requirements: &[String]) -> String {
    let lines: Vec<String> = requirements
        .iter()
        .map(|requirement| format!("    {requirement:?},\n"))
        .collect();
    if lines.is_empty() {
        return format!("{key} = []\n");
    }
    format!("{key} = [\n{}]\n", lines.concat())
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("python_import", ["--python"], args, |[python], rest| {
        dx_import::run_process("python_import", rest, |request| import(&python, request))
    })
}
