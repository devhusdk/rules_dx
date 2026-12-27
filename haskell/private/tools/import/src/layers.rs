use alloc::collections::BTreeMap;
use std::fs;
use std::path::Path;

use dx_import::Unmoved;
use dx_lock::Error;
use dx_lockfiles::stack::{self, Dependency, Layer, Other, Parent};

use crate::folders::joined;
use crate::{Download, named};

const DEEPEST: usize = 32;
const FOR_STACK_ONLY: &[&str] = &[
    "name",
    "require-stack-version",
    "save-hackage-creds",
    "user-message",
];

pub(crate) type Flags = BTreeMap<String, BTreeMap<String, bool>>;

pub(crate) struct Source {
    pub file: String,
    pub found: Other,
    pub line: Option<u32>,
    pub subdirs: bool,
}

pub(crate) struct Project {
    pub allow_newer: Vec<String>,
    pub compiler: String,
    pub compiler_line: Option<u32>,
    pub file: String,
    pub flags: Flags,
    pub folders: Vec<String>,
    pub own: Vec<String>,
    pub pins: BTreeMap<String, String>,
    pub snapshot_flags: Flags,
    pub sources: Vec<Source>,
    pub unmoved: Vec<Unmoved>,
}

struct Read {
    file: Option<String>,
    layer: Layer,
    text: String,
}

pub(crate) fn line_of(text: &str, found: impl Fn(&str) -> bool) -> Option<u32> {
    let at = text.lines().position(found)?;
    u32::try_from(at.saturating_add(1)).ok()
}

fn key_line(text: &str, keys: &[&str]) -> Option<u32> {
    line_of(text, |line| {
        line.split_once(':')
            .is_some_and(|(key, _)| keys.contains(&key.trim_end()))
    })
}

fn chain(root: &Path, file: &str, download: Download<'_>) -> Result<Vec<Read>, Error> {
    let text = named(file, fs::read_to_string(root.join(file)))?;
    let layer = named(file, stack::project(&text))?;
    let mut parent = layer.parent.clone();
    let mut layers = vec![Read {
        file: Some(file.to_owned()),
        layer,
        text,
    }];
    while let Some(Parent::File(_) | Parent::Url(_)) = parent {
        if layers.len() > DEEPEST {
            return Err(Error::new(format!("{file}: its snapshots name each other")));
        }
        let from = layers.last().and_then(|read| read.file.clone());
        let read = match (&parent, from) {
            (Some(Parent::File(path)), Some(from)) => {
                let local = joined(&from, path);
                let snapshot = named(&local, fs::read_to_string(root.join(&local)))?;
                Read {
                    layer: named(&local, stack::layer(&snapshot))?,
                    file: Some(local),
                    text: snapshot,
                }
            }
            (Some(Parent::Url(url)), _) => {
                let bytes = named(url, download(url))?;
                let snapshot = String::from_utf8_lossy(&bytes).into_owned();
                Read {
                    file: None,
                    layer: named(url, stack::layer(&snapshot))?,
                    text: snapshot,
                }
            }
            _ => {
                return Err(Error::new(format!(
                    "{file}: a snapshot on the network names a local file"
                )));
            }
        };
        parent.clone_from(&read.layer.parent);
        layers.push(read);
    }
    Ok(layers)
}

fn compiler(layers: &[Read]) -> String {
    layers
        .iter()
        .find_map(|read| match (&read.layer.compiler, &read.layer.parent) {
            (Some(name), _) | (None, Some(Parent::Compiler(name))) => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

pub(crate) fn project(root: &Path, file: &str, download: Download<'_>) -> Result<Project, Error> {
    let layers = chain(root, file, download)?;
    let mut project = Project {
        allow_newer: Vec::new(),
        compiler: compiler(&layers),
        compiler_line: None,
        file: file.to_owned(),
        flags: Flags::new(),
        folders: Vec::new(),
        own: Vec::new(),
        pins: BTreeMap::new(),
        snapshot_flags: Flags::new(),
        sources: Vec::new(),
        unmoved: Vec::new(),
    };
    for (depth, read) in layers.into_iter().enumerate().rev() {
        let Read {
            file: local,
            layer,
            text,
        } = read;
        for name in &layer.dropped {
            drop(project.pins.remove(name));
            drop(project.snapshot_flags.remove(name));
        }
        for package in &layer.packages {
            if let Dependency::Hackage(found) = package {
                drop(project.snapshot_flags.remove(&found.name));
            }
        }
        if depth == 0 {
            project.compiler_line = key_line(&text, &["compiler", "resolver", "snapshot"]);
            project.folders = layer.folders;
            project.flags = layer.flags;
            if layer.allow_newer {
                project.allow_newer = if layer.allow_newer_deps.is_empty() {
                    vec!["*".to_owned()]
                } else {
                    layer.allow_newer_deps
                };
            }
        } else {
            project.snapshot_flags.extend(layer.flags);
        }
        let named_in = local.clone().unwrap_or_else(|| file.to_owned());
        for package in layer.packages {
            match package {
                Dependency::Hackage(found) => {
                    if depth == 0 {
                        project.own.push(found.name.clone());
                    }
                    drop(project.pins.insert(found.name, found.version));
                }
                Dependency::Other { found, subdirs } => {
                    let written = found.origin.text();
                    let short = written
                        .strip_prefix("https://github.com/")
                        .unwrap_or(written);
                    project.sources.push(Source {
                        line: line_of(&text, |line| {
                            !line.trim_start().starts_with('#') && line.contains(short)
                        })
                        .filter(|_| local.is_some()),
                        file: named_in.clone(),
                        found,
                        subdirs,
                    });
                }
            }
        }
        if local.is_some() {
            let kept = layer
                .settings
                .iter()
                .filter(|key| !FOR_STACK_ONLY.contains(&key.as_str()));
            project.unmoved.extend(kept.map(|key| Unmoved {
                file: named_in.clone(),
                line: key_line(&text, &[key]),
                next: "set it in cabal.project if you still need it".to_owned(),
                what: format!("the setting {key}"),
            }));
        }
    }
    Ok(project)
}
