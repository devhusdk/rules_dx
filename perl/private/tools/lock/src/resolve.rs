#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;

use dx_lock::{Archive, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_lockfiles::cpanfile::{self, Requirement};
use dx_lockfiles::cpanfile_snapshot;

const SOURCE: &str = "https://cpan.metacpan.org/authors/id/";

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Cpan;

impl Resolver for Cpan {
    #[inline]
    fn resolve(&self, scratch: &Scratch, _old: Option<&Lock>) -> Result<Resolution, Error> {
        let hub =
            dx_families::hub("cpan").ok_or_else(|| Error::new("cpan has no registry entry"))?;
        let read = |name: &str| {
            fs::read_to_string(scratch.set().join(name))
                .map_err(|error| Error::new(format!("{name}: {error}")))
        };
        let state = hub
            .state
            .as_deref()
            .ok_or_else(|| Error::new("cpan has no state file"))?;
        let requirements = cpanfile::requirements(&read(&hub.manifest)?)
            .map_err(|error| Error::new(format!("{}: {error}", hub.manifest)))?;
        let packages = packages(&requirements, &read(state)?)
            .map_err(|error| Error::new(format!("{state}: {error}")))?;
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages,
        })
    }
}

#[inline]
pub fn packages(requirements: &[Requirement], snapshot: &str) -> Result<Vec<Package>, Error> {
    let distributions = cpanfile_snapshot::distributions(snapshot)
        .map_err(|error| Error::new(error.to_string()))?;
    let mut by_module: BTreeMap<&str, &str> = BTreeMap::new();
    let mut names = BTreeSet::new();
    for distribution in &distributions {
        let name = distribution.name.as_str();
        if !names.insert(name) {
            return Err(Error::new(format!("{name} is pinned twice")));
        }
        for module in &distribution.provides {
            let _kept = by_module.entry(&module.name).or_insert(name);
        }
    }
    for requirement in requirements {
        let module = requirement.module.as_str();
        if requirement.keyword == "requires" && !by_module.contains_key(module) {
            return Err(Error::new(format!(
                "{module} is in no distribution of the snapshot; run carton install"
            )));
        }
    }
    Ok(distributions
        .iter()
        .map(|distribution| {
            let deps: BTreeSet<String> = distribution
                .requirements
                .iter()
                .filter_map(|module| by_module.get(module.name.as_str()))
                .filter(|dep| **dep != distribution.name)
                .map(|dep| (*dep).to_owned())
                .collect();
            Package {
                archives: vec![Archive {
                    strip_prefix: distribution.release.clone(),
                    urls: vec![format!("{SOURCE}{}", distribution.pathname)],
                    ..Archive::default()
                }],
                deps: deps.into_iter().collect(),
                name: distribution.name.clone(),
                provides: distribution
                    .provides
                    .iter()
                    .map(|module| module.name.clone())
                    .collect(),
                version: distribution
                    .version
                    .clone()
                    .unwrap_or_else(|| "undef".to_owned()),
                ..Package::default()
            }
        })
        .collect())
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("cpan") else {
        return dx_lock::missing_hub("cpan");
    };
    let spec = Spec::from(hub);
    dx_lock::run_process(&spec, &Cpan, args)
}
