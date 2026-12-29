use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use core::sync::atomic::{AtomicUsize, Ordering};
use dx_adopt::ModuleEdit;
use dx_adopt::dependency_sets::{self, Ecosystem};
use dx_atomic_fs::path_io::{read_to_string, read_to_string_if_exists};
use dx_exec_core::common::Env;
use dx_http::{Client, Settings};
use dx_lockfiles::uv;
use dx_update::backend;
use generation_result::proto::UnresolvedImport;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;

use super::wiring::{Wiring, unread};

const READERS: usize = 16;
const WHEEL_LIMIT: u64 = 64 * 1024 * 1024;
const MODULE_SUFFIXES: [&str; 4] = ["py", "pyi", "so", "pyd"];
const SHARED_FOLDERS: [&str; 4] = ["docs", "examples", "test", "tests"];

type Owners = BTreeMap<String, BTreeSet<String>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Wheel {
    File(PathBuf),
    Url(String),
}

struct Hub {
    dir: String,
    lock: String,
    name: String,
}

#[derive(Clone, Copy)]
pub(super) enum Unread {
    Fails,
    Warns,
}

pub(super) fn map_imports(
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    imports: &[UnresolvedImport],
    unread: Unread,
    head: &dx_process::BazelHead,
) -> bool {
    let report = match unread {
        Unread::Fails => Wiring::failed,
        Unread::Warns => Wiring::warn,
    };
    let unresolved: Vec<_> = imports
        .iter()
        .filter(|import| import.language == "python")
        .collect();
    if unresolved.is_empty() {
        return false;
    }
    let hubs = match uv_hubs(env.workspace) {
        Ok(hubs) => hubs,
        Err(message) => {
            report(wiring, env.err, message);
            return false;
        }
    };
    let mut wanted: BTreeMap<usize, Vec<&UnresolvedImport>> = BTreeMap::new();
    for error in unresolved {
        if let Some(hub) = nearest(&hubs, &error.package) {
            wanted.entry(hub).or_default().push(error);
        }
    }
    let mut mappings: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (at, errors) in wanted {
        let Some(hub) = hubs.get(at) else {
            continue;
        };
        let (owners, broken) = match module_owners(env.workspace, head, hub, &errors) {
            Ok(found) => found,
            Err(message) => {
                report(wiring, env.err, message);
                continue;
            }
        };
        if !broken.is_empty() {
            let message = unread_wheels(&broken);
            if errors
                .iter()
                .all(|error| !owned_modules(&owners, error).is_empty())
            {
                wiring.warn(env.err, message);
            } else {
                report(wiring, env.err, message);
            }
        }
        for error in errors {
            let Some(dir) = directive_dir(&hubs, hub, &error.package) else {
                continue;
            };
            for (module, package) in owned_modules(&owners, error) {
                let _new = mappings.entry(dir).or_default().insert(format!(
                    "# gazelle:resolve python {module} @{}//{}",
                    hub.name,
                    package.replace('-', "_")
                ));
            }
        }
    }
    let mut wrote = false;
    for (dir, lines) in mappings {
        match write_directives(env.workspace, dir, &lines) {
            Ok(Some(path)) => {
                wrote = true;
                wiring.info(env.err, format!("wrote Python import mappings to {path}"));
            }
            Ok(None) => {}
            Err(message) => wiring.failed(env.err, message),
        }
    }
    wrote
}

fn owned_modules<'found>(
    owners: &'found Owners,
    error: &'found UnresolvedImport,
) -> BTreeMap<&'found str, &'found String> {
    iter::once(&error.import)
        .chain(&error.modules)
        .filter_map(|module| {
            module
                .match_indices('.')
                .map(|(end, _)| end)
                .chain([module.len()])
                .filter_map(|end| module.get(..end))
                .find_map(|name| Some((name, owners.get(name).and_then(only)?)))
        })
        .collect()
}

fn only(owners: &BTreeSet<String>) -> Option<&String> {
    owners.first().filter(|_| owners.len() == 1)
}

fn uv_hubs(workspace: &Path) -> Result<Vec<Hub>, String> {
    let registry =
        dependency_sets::load(workspace).map_err(|error| unread("Python locks", &error))?;
    Ok(registry
        .into_iter()
        .flat_map(|registry| registry.sets)
        .filter(|set| set.ecosystem == Ecosystem::Uv)
        .filter_map(|set| {
            let lock = set.locks.into_iter().next()?;
            let dir = lock.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
            let declared = set.hub.name?;
            let name = set
                .hub
                .imports
                .into_iter()
                .find(|import| import.repo == declared)
                .map_or(declared, |import| import.alias);
            Some(Hub { dir, lock, name })
        })
        .collect())
}

fn is_at_or_below(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn nearest(hubs: &[Hub], package: &str) -> Option<usize> {
    let depth = |hub: &Hub| hub.dir.len();
    let above = |hub: &&Hub| is_at_or_below(package, &hub.dir);
    let longest = hubs.iter().filter(above).map(depth).max()?;
    let mut found = hubs
        .iter()
        .enumerate()
        .filter(|(_, hub)| above(hub) && depth(hub) == longest);
    let (at, _) = found.next()?;
    found.next().is_none().then_some(at)
}

fn directive_dir<'dir>(hubs: &[Hub], hub: &'dir Hub, package: &'dir str) -> Option<&'dir str> {
    [hub.dir.as_str(), package].into_iter().find(|dir| {
        hubs.iter()
            .all(|other| other.dir == hub.dir || !is_at_or_below(&other.dir, dir))
    })
}

fn module_owners(
    workspace: &Path,
    head: &dx_process::BazelHead,
    hub: &Hub,
    wanted: &[&UnresolvedImport],
) -> Result<(Owners, Vec<String>), String> {
    let path = workspace.join(&hub.lock);
    let lock = read_to_string(&path)
        .map_err(|error| error.to_string())
        .and_then(|text| uv::lock(&text).map_err(|error| error.to_string()))
        .map_err(|error| unread(&hub.lock, &error))?;
    let wheels = locked_wheels(&workspace.join(&hub.dir), &lock);
    let client = backend::download_client(workspace, head, Settings::default())
        .map_err(|error| unread("Python wheels", &error))?;
    let listed = read_all(&wheels, &|wheel| wheel_files(&client, wheel))
        .map_err(|error| unread("Python wheels", &error))?;
    let mut owners = Owners::new();
    let mut broken = Vec::new();
    for ((package, _), files) in wheels.iter().zip(listed) {
        let names = match files {
            Ok(names) => names,
            Err(error) => {
                broken.push(format!("{package}: {error}"));
                continue;
            }
        };
        for modules in names.iter().filter_map(|name| modules(name)) {
            let is_wanted = |error: &&UnresolvedImport| {
                modules.first().map(String::as_str) == error.import.split('.').next()
            };
            if !wanted.iter().any(is_wanted) {
                continue;
            }
            for module in modules {
                let _new = owners.entry(module).or_default().insert(package.clone());
            }
        }
    }
    Ok((owners, broken))
}

fn unread_wheels(broken: &[String]) -> String {
    unread("Python wheels", &broken.join("; "))
}

fn has_extension(name: &str, extension: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|found| found == extension)
}

fn locked_wheels(dir: &Path, lock: &uv::Lock) -> Vec<(String, Wheel)> {
    lock.packages
        .iter()
        .filter_map(|package| {
            let wheel = match package.source {
                uv::Source::Path(ref path) if has_extension(path, "whl") => {
                    Wheel::File(dir.join(path))
                }
                uv::Source::Path(_)
                | uv::Source::Directory(_)
                | uv::Source::Editable(_)
                | uv::Source::Git(_)
                | uv::Source::Registry(_)
                | uv::Source::Url(_)
                | uv::Source::Virtual(_) => Wheel::Url(package.wheels.first()?.clone()),
            };
            Some((package.name.clone(), wheel))
        })
        .collect()
}

fn wheel_files(client: &Client, wheel: &Wheel) -> Result<Vec<String>, String> {
    match *wheel {
        Wheel::File(ref path) => File::open(path)
            .and_then(dx_archive::zip_names)
            .map_err(|error| format!("{}: {error}", path.display())),
        Wheel::Url(ref url) => {
            let file = client
                .remote_file(url, WHEEL_LIMIT)
                .map_err(|error| error.to_string())?;
            dx_archive::zip_names(file).map_err(|error| format!("{url}: {error}"))
        }
    }
}

pub(super) fn read_all(
    wheels: &[(String, Wheel)],
    read: &(dyn Fn(&Wheel) -> Result<Vec<String>, String> + Sync),
) -> Result<Vec<Result<Vec<String>, String>>, String> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(BTreeMap::new());
    thread::scope(|scope| {
        for _ in 0..READERS.min(wheels.len()) {
            let _reader = scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some((_, wheel)) = wheels.get(at) else {
                        return;
                    };
                    let listed = read(wheel);
                    if let Ok(mut done) = done.lock() {
                        let _new = done.insert(at, listed);
                    }
                }
            });
        }
    });
    Ok(done
        .into_inner()
        .map_err(|error| error.to_string())?
        .into_values()
        .collect())
}

pub(super) fn modules(name: &str) -> Option<Vec<String>> {
    let path = match name.split_once('/') {
        Some((top, rest)) if has_extension(top, "data") => rest
            .strip_prefix("purelib/")
            .or_else(|| rest.strip_prefix("platlib/"))?,
        _ => name,
    };
    let suffix = path.rsplit_once('.')?.1;
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let stem = file.split_once('.')?.0;
    let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
    if stem != "__init__" {
        parts.push(stem);
    }
    if !MODULE_SUFFIXES.contains(&suffix) || SHARED_FOLDERS.contains(parts.first()?) {
        return None;
    }
    let mut found: Vec<String> = Vec::new();
    for part in parts.into_iter().take_while(|part| is_name(part)) {
        found.push(match found.last() {
            Some(parent) => format!("{parent}.{part}"),
            None => part.to_owned(),
        });
    }
    (!found.is_empty()).then_some(found)
}

fn is_name(part: &str) -> bool {
    !part.is_empty()
        && part
            .chars()
            .all(|letter| letter.is_alphanumeric() || letter == '_')
        && !part.starts_with(|first: char| first.is_ascii_digit())
}

fn write_directives(
    workspace: &Path,
    dir: &str,
    lines: &BTreeSet<String>,
) -> Result<Option<String>, String> {
    let in_dir = |file: &str| {
        if dir.is_empty() {
            file.to_owned()
        } else {
            format!("{dir}/{file}")
        }
    };
    let path = ["BUILD.bazel", "BUILD"]
        .map(in_dir)
        .into_iter()
        .find(|path| workspace.join(path).is_file())
        .unwrap_or_else(|| in_dir("BUILD.bazel"));
    let old = read_to_string_if_exists(&workspace.join(&path))
        .map_err(|error| unread(&path, &error))?
        .unwrap_or_default();
    let Some(new) = with_directives(&old, lines) else {
        return Ok(None);
    };
    let edit = ModuleEdit {
        new,
        old,
        path: path.clone(),
    };
    dx_adopt::write_edit_or_create(workspace, &edit)
        .map_err(|error| format!("{path} not written: {error}"))?;
    Ok(Some(path))
}

pub(super) fn with_directives(build: &str, lines: &BTreeSet<String>) -> Option<String> {
    let old: Vec<&str> = build.lines().collect();
    let new: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|line| {
            let mapping = line.rsplit_once(' ').map_or(*line, |(mapping, _)| mapping);
            !old.iter().any(|kept| {
                kept.strip_prefix(mapping)
                    .is_some_and(|rest| rest.starts_with(' '))
            })
        })
        .collect();
    if new.is_empty() {
        return None;
    }
    let last = old.iter().rposition(|line| line.starts_with("# gazelle:"));
    let at = last.map_or_else(
        || old.iter().take_while(|line| line.starts_with('#')).count(),
        |last| last.saturating_add(1),
    );
    let (before, after) = old.split_at_checked(at)?;
    let mut all = before.to_vec();
    if last.is_none() && !before.is_empty() {
        all.push("");
    }
    all.extend(new);
    if last.is_none() && after.first().is_some_and(|line| !line.is_empty()) {
        all.push("");
    }
    all.extend(after);
    let mut text = all.join("\n");
    text.push('\n');
    Some(text)
}
