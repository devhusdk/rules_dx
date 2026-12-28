extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;

use dx_cpanfile::{Module, Need};
use dx_lock::{Archive, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_lockfiles::cpanfile_snapshot;

const SOURCE: &str = "https://cpan.metacpan.org/authors/id/";
const CORE_MODULES: &str = include_str!("../../../../../gazelle/perl/corelist/corelist.txt");

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Cpan;

impl Resolver for Cpan {
    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        _old: Option<&Lock>,
        _known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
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
        let contents = dx_cpanfile::parse(&read(&hub.manifest)?)
            .map_err(|error| Error::new(format!("{}: {error}", hub.manifest)))?;
        let snapshot = scratch.set().join(state);
        if !snapshot
            .try_exists()
            .map_err(|error| Error::new(format!("{state}: {error}")))?
        {
            return Err(Error::new(format!(
                "{state} does not exist; run `dx update --apply cpan` to write it"
            )));
        }
        let packages = packages(&contents.modules, &read(state)?)
            .map_err(|error| Error::new(format!("{state}: {error}")))?;
        Ok(Resolution { packages })
    }
}

#[inline]
pub fn packages(modules: &[Module], snapshot: &str) -> Result<Vec<Package>, Error> {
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
    let core: BTreeSet<&str> = CORE_MODULES.lines().map(str::trim).collect();
    for wanted in modules {
        let module = wanted.name.as_str();
        if wanted.need == Need::Requires
            && !by_module.contains_key(module)
            && !core.contains(module)
        {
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
    dx_lock::run_hub("cpan", Spec::from, args, |_, _, _| Box::new(Cpan))
}
