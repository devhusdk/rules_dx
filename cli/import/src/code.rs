use alloc::collections::{BTreeMap, BTreeSet};
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
use dx_manifest::Format;
use serde::Deserialize;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use crate::{Request, Unmoved};

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    pub packages: Vec<Package>,
    pub settings: BTreeMap<String, String>,
    pub unmoved: Vec<Left>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Package {
    pub groups: BTreeSet<String>,
    pub line: Option<u32>,
    pub name: String,
    pub options: Vec<String>,
    pub requirement: String,
    pub when: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Left {
    pub line: Option<u32>,
    pub next: String,
    pub what: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Listed {
    Once,
    PerGroup,
}

#[inline]
pub fn projects(
    request: &Request,
    mut command: impl FnMut(&Scratch, &Path, &Path) -> Command,
    mut read: impl FnMut(&[u8]) -> Result<Project, Error>,
) -> Result<Vec<(String, Project)>, Error> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut all = Vec::new();
    for file in &request.files {
        let failed = |error: Error| Error::new(format!("{file}: {error}"));
        let source = request.root.join(file);
        let scratch = Scratch::new()?;
        let out = scratch.tmp().join("project.json");
        let mut run = command(&scratch, &source, &out);
        let folder = source.parent().unwrap_or(&request.root);
        let stdout = Scratch::run(run.current_dir(folder).env("PATH", &path), RESOLVER_TIMEOUT)
            .map_err(failed)?;
        let written = match fs::read(&out) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => stdout,
            other => other.map_err(|error| failed(Error::new(error.to_string())))?,
        };
        all.push((file.clone(), read(&written).map_err(failed)?));
    }
    Ok(all)
}

#[inline]
pub fn driver(
    request: &Request,
    program: &Path,
    extra: &[&Path],
) -> Result<Vec<(String, Project)>, Error> {
    projects(
        request,
        |scratch, source, out| {
            let mut run = scratch.command(program);
            let _args = run.arg(source).arg(out).args(extra);
            run
        },
        |written| {
            serde_json::from_slice(written)
                .map_err(|error| Error::new(format!("the project gave no package list: {error}")))
        },
    )
}

#[must_use]
#[inline]
pub fn merged(projects: Vec<(String, Project)>, listed: Listed) -> (Vec<Package>, Vec<Unmoved>) {
    merged_by(projects, listed, newest)
}

#[must_use]
#[inline]
pub fn merged_by<K: Ord>(
    projects: Vec<(String, Project)>,
    listed: Listed,
    order: impl Fn(&str) -> K,
) -> (Vec<Package>, Vec<Unmoved>) {
    let mut unmoved = Vec::new();
    let mut found: BTreeMap<_, Vec<(String, Package)>> = BTreeMap::new();
    for (file, project) in projects {
        unmoved.extend(project.unmoved.into_iter().map(|left| Unmoved {
            file: file.clone(),
            line: left.line,
            next: left.next,
            what: left.what,
        }));
        for package in project.packages {
            let groups = match listed {
                Listed::Once => BTreeSet::new(),
                Listed::PerGroup => package.groups.clone(),
            };
            found
                .entry((groups, package.name.clone(), package.when.clone()))
                .or_default()
                .push((file.clone(), package));
        }
    }
    let mut packages = Vec::new();
    for mut asked in found.into_values() {
        let everywhere = asked.iter().any(|(_, package)| package.groups.is_empty());
        let groups = asked
            .iter()
            .filter(|_| !everywhere)
            .flat_map(|(_, package)| package.groups.iter().cloned())
            .collect();
        asked.sort_by_cached_key(|(_, package)| {
            (order(&package.requirement), package.options.len())
        });
        let Some((from, mut taken)) = asked.pop() else {
            continue;
        };
        unmoved.extend(
            asked
                .into_iter()
                .filter_map(|(file, other)| lost(&from, &taken, file, &other)),
        );
        taken.groups = groups;
        packages.push(taken);
    }
    packages.sort_by(|left, right| {
        (&left.groups, &left.name, &left.when).cmp(&(&right.groups, &right.name, &right.when))
    });
    (packages, unmoved)
}

fn lost(from: &str, taken: &Package, file: String, other: &Package) -> Option<Unmoved> {
    let options: Vec<&str> = other
        .options
        .iter()
        .filter(|option| !taken.options.contains(option))
        .map(String::as_str)
        .collect();
    let (next, what) = if !other.requirement.is_empty() && other.requirement != taken.requirement {
        (
            format!(
                "{from} asks for {}, which the import took",
                taken.requirement
            ),
            format!("{} {}", other.name, other.requirement),
        )
    } else if options.is_empty() {
        return None;
    } else {
        (
            format!("the import took the entry of {from}; add them there if you need them"),
            format!("the options {} of {}", options.join(", "), other.name),
        )
    };
    Some(Unmoved {
        file,
        line: other.line,
        next,
        what,
    })
}

fn newest(requirement: &str) -> Vec<u64> {
    requirement
        .split(',')
        .map(str::trim)
        .filter(|part| !part.starts_with(['<', '!']))
        .flat_map(|part| part.split(|ch: char| !ch.is_ascii_digit() && ch != '.'))
        .map(|version| {
            version
                .split('.')
                .filter_map(|part| part.parse().ok())
                .collect()
        })
        .max()
        .unwrap_or_default()
}

#[inline]
pub fn state(
    request: &Request,
    sibling: impl Fn(&str) -> Option<&'static str>,
    name: &str,
) -> Result<BTreeMap<String, String>, Error> {
    let [file] = request.files.as_slice() else {
        return Ok(BTreeMap::new());
    };
    let (folder, base) = file.rsplit_once('/').unwrap_or(("", file));
    let Some(from) = sibling(base).filter(|from| !folder.is_empty() || *from != name) else {
        return Ok(BTreeMap::new());
    };
    let path = request.root.join(folder).join(from);
    match fs::read_to_string(&path) {
        Ok(text) => Ok([(name.to_owned(), text)].into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(Error::new(format!("{}: {error}", path.display()))),
    }
}

#[inline]
pub fn checked(format: &dyn Format, text: String) -> Result<String, Error> {
    match format.read(&text) {
        Ok(_) => Ok(text),
        Err(error) => Err(Error::new(format!(
            "dx can't write these packages as a plain list: {error}\n{text}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, requirement: &str, groups: &[&str]) -> Package {
        Package {
            groups: groups.iter().map(|&group| group.to_owned()).collect(),
            name: name.to_owned(),
            requirement: requirement.to_owned(),
            ..Package::default()
        }
    }

    fn lines(packages: &[Package]) -> Vec<String> {
        packages
            .iter()
            .map(|found| {
                let groups: Vec<&str> = found.groups.iter().map(String::as_str).collect();
                format!(
                    "{} {} [{}]",
                    found.name,
                    found.requirement,
                    groups.join(" ")
                )
            })
            .collect()
    }

    #[test]
    fn projects_merge_to_one_entry_for_each_package() {
        for (first, second, listed, packages, left) in [
            (
                package("rack", "~> 3.9", &[]),
                package("rack", "~> 3.10", &["test"]),
                Listed::Once,
                &["rack ~> 3.10 []"][..],
                &["a: rack ~> 3.9; b asks for ~> 3.10, which the import took"][..],
            ),
            (
                package("rack", ">= 1.0, < 9", &["dev"]),
                package("rack", ">= 2.0, < 3", &["test"]),
                Listed::Once,
                &["rack >= 2.0, < 3 [dev test]"],
                &["a: rack >= 1.0, < 9; b asks for >= 2.0, < 3, which the import took"],
            ),
            (
                package("rack", "1.0", &[]),
                package("rack", "", &[]),
                Listed::Once,
                &["rack 1.0 []"],
                &[],
            ),
            (
                package("Moo", "2.0", &[]),
                package("Moo", "2.0", &["test"]),
                Listed::PerGroup,
                &["Moo 2.0 []", "Moo 2.0 [test]"],
                &[],
            ),
        ] {
            let projects = [("a", first), ("b", second)]
                .map(|(file, found)| {
                    (
                        file.to_owned(),
                        Project {
                            packages: vec![found],
                            ..Project::default()
                        },
                    )
                })
                .into();
            let (merged, unmoved) = merged(projects, listed);
            assert_eq!(lines(&merged), packages);
            let unmoved: Vec<String> = unmoved
                .iter()
                .map(|entry| format!("{}: {}; {}", entry.file, entry.what, entry.next))
                .collect();
            assert_eq!(unmoved, left);
        }
    }

    #[test]
    fn options_that_the_kept_entry_lacks_are_kept_or_named() {
        let with = |options: &[&str]| Package {
            options: options.iter().map(|&option| option.to_owned()).collect(),
            ..package("plug", "~> 1.15", &[])
        };
        for (first, second, kept, left) in [
            (
                &["override: true"][..],
                &[][..],
                &["override: true"][..],
                &[][..],
            ),
            (&[], &["override: true"], &["override: true"], &[]),
            (
                &["runtime: false"],
                &["override: true"],
                &["override: true"],
                &["a: the options runtime: false of plug"],
            ),
        ] {
            let projects = [("a", with(first)), ("b", with(second))]
                .map(|(file, found)| {
                    (
                        file.to_owned(),
                        Project {
                            packages: vec![found],
                            ..Project::default()
                        },
                    )
                })
                .into();
            let (merged, unmoved) = merged(projects, Listed::Once);
            let options: Vec<&[String]> = merged.iter().map(|found| &*found.options).collect();
            assert_eq!(options, [kept]);
            let unmoved: Vec<String> = unmoved
                .iter()
                .map(|entry| format!("{}: {}", entry.file, entry.what))
                .collect();
            assert_eq!(unmoved, left);
        }
    }

    #[test]
    fn a_driver_that_writes_no_package_list_is_an_error_that_names_the_file() {
        let root = dx_test_scratch::tempdir("dx-import-driver-");
        dx_test_scratch::write_file(root.path(), "app/Gemfile", "");
        let request = Request {
            files: vec!["app/Gemfile".to_owned()],
            root: root.path().to_path_buf(),
        };
        let own = env::current_exe().unwrap();
        let error = projects(
            &request,
            |scratch, _, out| {
                let mut run = scratch.command(&own);
                let _args = run.arg("--list");
                fs::write(out, "{\"packages\": 3}").unwrap();
                run
            },
            |written| {
                serde_json::from_slice(written).map_err(|error| Error::new(error.to_string()))
            },
        )
        .unwrap_err()
        .to_string();
        assert!(error.starts_with("app/Gemfile: "), "{error}");
    }

    #[test]
    fn the_state_file_beside_a_single_project_comes_along() {
        let root = dx_test_scratch::tempdir("dx-import-state-");
        for file in ["Gemfile.lock", "app/Gemfile.lock"] {
            dx_test_scratch::write_file(root.path(), file, file);
        }
        let sibling = |base: &str| (base == "Gemfile").then_some("Gemfile.lock");
        for (files, kept) in [
            (&["app/Gemfile"][..], Some("app/Gemfile.lock")),
            (&["Gemfile"], None),
            (&["other/Gemfile"], None),
            (&["app/gems.rb"], None),
            (&["app/Gemfile", "Gemfile"], None),
        ] {
            let request = Request {
                files: files.iter().map(|&file| file.to_owned()).collect(),
                root: root.path().to_path_buf(),
            };
            let found = state(&request, sibling, "Gemfile.lock").unwrap();
            assert_eq!(
                found.get("Gemfile.lock").map(String::as_str),
                kept,
                "{files:?}"
            );
        }
    }
}
