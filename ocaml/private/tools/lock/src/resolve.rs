#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use std::fs;

use dx_lock::{Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_lockfiles::opam::{self, LOCKED_SUFFIX};

const REPOSITORY: &str = concat!(
    "https://raw.githubusercontent.com/ocaml/opam-repository/",
    env!("OPAM_REPOSITORY_COMMIT"),
    "/packages"
);

pub const UNPINNED: &str = "opam_unpinned";

pub struct Opam<'src> {
    download: &'src dyn Download,
    repository: &'src str,
}

impl fmt::Debug for Opam<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opam")
            .field("repository", &self.repository)
            .finish_non_exhaustive()
    }
}

impl<'src> Opam<'src> {
    #[must_use]
    #[inline]
    pub const fn new(repository: &'src str, download: &'src dyn Download) -> Self {
        Self {
            download,
            repository,
        }
    }

    fn opam_file(&self, name: &str, version: &str) -> Result<String, Error> {
        let url = format!("{}/{name}/{name}.{version}/opam", self.repository);
        let bytes = self
            .download
            .bytes(&url)
            .map_err(|error| Error::new(format!("{url}: {error}")))?;
        String::from_utf8(bytes).map_err(|error| Error::new(format!("{url} is not UTF-8: {error}")))
    }

    #[inline]
    pub fn packages(&self, pins: &BTreeMap<String, String>) -> Result<Vec<Package>, Error> {
        let mut out = Vec::new();
        for (name, version) in pins {
            if opam::is_toolchain(name) {
                continue;
            }
            let text = self.opam_file(name, version)?;
            let failed =
                |error: dx_lockfiles::Error| Error::new(format!("{name} {version} {error}"));
            let source = opam::source(&text).map_err(failed)?;
            let mut deps = BTreeSet::new();
            let mut unpinned = BTreeSet::new();
            for item in opam::dependencies(&text, "depends").map_err(failed)? {
                let dep = item.name;
                if item.dev || opam::is_toolchain(&dep) || dep == *name {
                    continue;
                }
                let _inserted = if pins.contains_key(&dep) {
                    deps.insert(dep)
                } else {
                    unpinned.insert(dep)
                };
            }
            let mut extra = BTreeMap::new();
            if !unpinned.is_empty() {
                let _previous = extra.insert(UNPINNED.to_owned(), serde_json::json!(unpinned));
            }
            out.push(Package {
                archives: vec![Archive {
                    sha256: source.sha256.unwrap_or_default(),
                    strip_prefix: format!("{name}-{version}"),
                    urls: vec![source.src],
                    ..Archive::default()
                }],
                deps: deps.into_iter().collect(),
                extra,
                name: name.clone(),
                provides: vec![library(name)],
                version: version.clone(),
                ..Package::default()
            });
        }
        Ok(out)
    }
}

impl Resolver for Opam<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, _old: Option<&Lock>) -> Result<Resolution, Error> {
        let mut names: Vec<String> = fs::read_dir(scratch.set())
            .map_err(|error| Error::new(error.to_string()))?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.ends_with(LOCKED_SUFFIX))
            .collect();
        names.sort();
        if names.is_empty() {
            return Err(Error::new(format!(
                "the set has no {LOCKED_SUFFIX} file; run opam lock"
            )));
        }
        let mut pins = BTreeMap::new();
        for name in &names {
            let text = fs::read_to_string(scratch.set().join(name))
                .map_err(|error| Error::new(format!("{name}: {error}")))?;
            for (package, pin) in
                opam::pins(&text).map_err(|error| Error::new(format!("{name} {error}")))?
            {
                if pin.dev {
                    continue;
                }
                let version = pin.version;
                if let Some(other) = pins.insert(package.clone(), version.clone())
                    && other != version
                {
                    return Err(Error::new(format!(
                        "{package} is pinned at {other} and {version}"
                    )));
                }
            }
        }
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages: self.packages(&pins)?,
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

fn library(name: &str) -> String {
    name.replace(['-', '.'], "_")
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("opam", Spec::from, args, |_, _, http| {
        Box::new(Opam::new(REPOSITORY, http))
    })
}
