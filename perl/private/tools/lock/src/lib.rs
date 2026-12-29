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
    let mut by_module: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    let mut names = BTreeSet::new();
    for distribution in &distributions {
        let name = distribution.name.as_str();
        if !names.insert(name) {
            return Err(Error::new(format!("{name} is pinned twice")));
        }
        for module in &distribution.provides {
            let _kept = by_module
                .entry(&module.name)
                .or_insert((name, &module.version));
        }
    }
    let core: BTreeSet<&str> = CORE_MODULES.lines().map(str::trim).collect();
    for wanted in modules {
        let module = wanted.name.as_str();
        if wanted.need != Need::Requires {
            continue;
        }
        match by_module.get(module) {
            Some(&(_, found)) => accept(module, found, &wanted.version)?,
            None if core.contains(module) => {}
            None => {
                return Err(Error::new(format!(
                    "{module} is in no distribution of the snapshot; run carton install"
                )));
            }
        }
    }
    Ok(distributions
        .iter()
        .map(|distribution| {
            let deps: BTreeSet<String> = distribution
                .requirements
                .iter()
                .filter_map(|module| by_module.get(module.name.as_str()))
                .filter(|(dep, _)| *dep != distribution.name)
                .map(|&(dep, _)| dep.to_owned())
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

fn accept(module: &str, found: &str, range: &str) -> Result<(), Error> {
    if matches!(range.trim(), "" | "0") {
        return Ok(());
    }
    let have = version(found).ok_or_else(|| {
        Error::new(format!(
            "{module}: cannot read the version `{found}` of the snapshot"
        ))
    })?;
    for clause in range.split(',').map(str::trim) {
        let (operator, operand) = [">=", "<=", "==", "!=", ">", "<"]
            .into_iter()
            .find_map(|operator| Some((operator, clause.strip_prefix(operator)?)))
            .unwrap_or((">=", clause));
        let wanted = version(operand.trim()).ok_or_else(|| {
            Error::new(format!(
                "{module}: cannot read the version requirement `{range}` of the cpanfile"
            ))
        })?;
        let order = have.cmp(&wanted);
        let holds = match operator {
            ">=" => order.is_ge(),
            "<=" => order.is_le(),
            "==" => order.is_eq(),
            "!=" => order.is_ne(),
            ">" => order.is_gt(),
            _ => order.is_lt(),
        };
        if !holds {
            return Err(Error::new(format!(
                "{module} {found} of the snapshot does not satisfy `{range}` of the cpanfile; run `dx update --apply cpan:{module}`"
            )));
        }
    }
    Ok(())
}

fn version(text: &str) -> Option<Vec<u64>> {
    if text == "undef" {
        return Some(Vec::new());
    }
    let text = text.replace('_', "");
    let (dotted, body) = text
        .strip_prefix('v')
        .map_or((false, text.as_str()), |body| (true, body));
    let number = |part: &str| part.parse::<u64>().ok();
    let mut parts = if dotted || body.matches('.').count() > 1 {
        body.split('.').map(number).collect::<Option<Vec<_>>>()?
    } else {
        let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
        let mut parts = vec![number(whole)?];
        for group in fraction.as_bytes().chunks(3) {
            let digits = core::str::from_utf8(group).ok()?;
            parts.push(number(&format!("{digits:0<3}"))?);
        }
        parts
    };
    while parts.last() == Some(&0) {
        let _zero = parts.pop();
    }
    Some(parts)
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("cpan", Spec::from, args, |_, _, _| Box::new(Cpan))
}
