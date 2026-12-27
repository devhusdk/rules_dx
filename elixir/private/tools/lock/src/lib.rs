extern crate alloc;

use alloc::collections::BTreeMap;
use dx_families::Hub;
use dx_lock::{
    Archive, Error, Lock, Package, RESOLVER_TIMEOUT, Resolution, Resolver, Scratch, Spec,
};
use dx_lockfiles::beam_terms::{Term, elixir, erlang, option};
use std::fs;
use std::path::Path;

const HEX_REPO: &str = "https://repo.hex.pm/tarballs/";

const REBAR_LOCK: &str = "rebar.lock";

const COMPLETE: usize = 8;

const GET: &[&str] = &["do", "deps.get", "+", "deps.unlock", "--unused"];

#[derive(Debug)]
pub struct Hex<Get> {
    get: Get,
    manifest: String,
    mix: String,
}

impl<Get> Hex<Get>
where
    Get: Fn(&Scratch) -> Result<(), Error>,
{
    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, get: Get) -> Self {
        let first = |names: &[String]| names.first().cloned().unwrap_or_default();
        Self {
            get,
            manifest: first(&spec.manifest),
            mix: first(&spec.state),
        }
    }
}

#[inline]
#[must_use]
pub fn spec(hub: &Hub) -> Spec {
    Spec {
        ecosystem: hub.ecosystem.clone(),
        manifest: vec![hub.manifest.clone(), "rebar.config".to_owned()],
        state: hub
            .state
            .iter()
            .cloned()
            .chain([REBAR_LOCK.to_owned()])
            .collect(),
    }
}

impl<Get> Resolver for Hex<Get>
where
    Get: Fn(&Scratch) -> Result<(), Error>,
{
    #[inline]
    fn resolve(&self, scratch: &Scratch, _old: Option<&Lock>) -> Result<Resolution, Error> {
        let read = |name: &str| fs::read_to_string(scratch.set().join(name)).ok();
        let mix = &self.mix;
        if scratch.set().join(&self.manifest).exists()
            && read(mix).is_none_or(|text| is_incomplete(&text))
        {
            (self.get)(scratch)?;
        }
        let packages = if let Some(text) = read(mix) {
            mix_entries(&text)
                .and_then(|entries| mix_packages(&entries))
                .map_err(|error| Error::new(format!("{mix}: {error}")))?
        } else if let Some(text) = read(REBAR_LOCK) {
            rebar_packages(&text).map_err(|error| Error::new(format!("{REBAR_LOCK}: {error}")))?
        } else {
            return Err(Error::new(format!(
                "the set has no {mix} or {REBAR_LOCK}; run rebar3 lock first"
            )));
        };
        Ok(Resolution { packages })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

#[inline]
#[must_use]
pub fn unsupported_mix_entry(mix_lock: &str) -> Option<String> {
    let mut entries = mix_entries(mix_lock).ok()?;
    entries.retain(|(_, entry)| !is_short(entry));
    mix_packages(&entries).err().map(|error| error.to_string())
}

fn is_incomplete(mix_lock: &str) -> bool {
    mix_entries(mix_lock).is_ok_and(|entries| entries.iter().any(|(_, entry)| is_short(entry)))
}

fn is_short(entry: &Term) -> bool {
    let items = entry.items().unwrap_or_default();
    let field = |index: usize| items.get(index).and_then(Term::text);
    items.len() < COMPLETE
        && field(0) == Some("hex")
        && field(6).is_none_or(|repository| repository == "hexpm")
}

fn mix_dependency(dep: &Term) -> Option<String> {
    let items = dep.items()?;
    let options = items.get(2).and_then(Term::items).unwrap_or_default();
    if option(options, "optional").and_then(Term::text) == Some("true") {
        return None;
    }
    option(options, "hex")
        .or_else(|| items.first())
        .and_then(Term::text)
        .map(str::to_owned)
}

fn mix_entries(text: &str) -> Result<Vec<(Term, Term)>, Error> {
    match elixir(text).map_err(|error| Error::new(error.to_string()))? {
        Term::Map(entries) => Ok(entries),
        Term::Atom(_) | Term::List(_) | Term::Text(_) | Term::Tuple(_) => {
            Err(Error::new("the lock must hold one map"))
        }
    }
}

fn mix_packages(entries: &[(Term, Term)]) -> Result<Vec<Package>, Error> {
    let mut packages = Vec::new();
    for pair in entries {
        let (key, entry) = (&pair.0, &pair.1);
        let name = key.text().unwrap_or_default();
        let items = entry.items().unwrap_or_default();
        let kind = items.first().and_then(Term::text).unwrap_or_default();
        if kind != "hex" {
            return Err(Error::new(format!(
                "entry {name} is a {kind} dependency; only hex entries are supported"
            )));
        }
        let field = |index: usize| items.get(index).and_then(Term::text);
        if items.len() < COMPLETE || field(6) != Some("hexpm") {
            return Err(Error::new(format!(
                "entry {name} is not from the hexpm repository"
            )));
        }
        let deps = items
            .get(5)
            .and_then(|term| term.items())
            .unwrap_or_default()
            .iter()
            .filter_map(mix_dependency)
            .collect();
        packages.push(package(
            field(1).unwrap_or_default(),
            field(2).unwrap_or_default(),
            field(7).unwrap_or_default(),
            deps,
        )?);
    }
    Ok(packages)
}

fn package(name: &str, version: &str, sha256: &str, deps: Vec<String>) -> Result<Package, Error> {
    let lowered = sha256.to_ascii_lowercase();
    if !dx_digest::is_sha256_hex(&lowered) {
        return Err(Error::new(format!(
            "{name} {version} has no sha256 checksum"
        )));
    }
    Ok(Package {
        name: name.to_owned(),
        version: version.to_owned(),
        archives: vec![Archive {
            urls: vec![format!("{HEX_REPO}{name}-{version}.tar")],
            sha256: lowered,
            sha512: String::new(),
            strip_prefix: String::new(),
            platform: String::new(),
            kind: String::new(),
        }],
        deps,
        provides: vec![name.to_owned()],
        dev: false,
        extra: BTreeMap::new(),
    })
}

fn rebar_packages(text: &str) -> Result<Vec<Package>, Error> {
    let terms = erlang(text).map_err(|error| Error::new(error.to_string()))?;
    let shape = || {
        Error::new(
            "rebar.lock must be lock format 1.2.0: a versioned entry list followed by the hash tables",
        )
    };
    let [head, tables] = terms.as_slice() else {
        return Err(shape());
    };
    let Some([version, entries]) = head.items() else {
        return Err(shape());
    };
    if version.text() != Some("1.2.0") {
        return Err(shape());
    }
    let hashes: BTreeMap<&str, &str> = option(tables.items().unwrap_or_default(), "pkg_hash_ext")
        .and_then(Term::items)
        .ok_or_else(|| Error::new("rebar.lock has no pkg_hash_ext table"))?
        .iter()
        .filter_map(|pair| match pair.items() {
            Some([name, hash]) => Some((name.text()?, hash.text()?)),
            _ => None,
        })
        .collect();
    let mut packages = Vec::new();
    for entry in entries.items().unwrap_or_default() {
        let items = entry.items().unwrap_or_default();
        let key = items.first().and_then(Term::text).unwrap_or_default();
        let source = items.get(1).and_then(Term::items).unwrap_or_default();
        let kind = source.first().and_then(Term::text).unwrap_or_default();
        if kind != "pkg" {
            return Err(Error::new(format!(
                "rebar.lock entry {key} is a {kind} dependency; only pkg entries are supported"
            )));
        }
        let hash = hashes
            .get(key)
            .ok_or_else(|| Error::new(format!("rebar.lock has no pkg_hash_ext for {key}")))?;
        let field = |index: usize| source.get(index).and_then(Term::text).unwrap_or_default();
        packages.push(package(field(1), field(2), hash, Vec::new())?);
    }
    Ok(packages)
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("elixir_lock", ["--mix"], args, |[mix], rest| {
        dx_lock::run_hub("hex", spec, rest, |_, spec, _| {
            let program = mix.clone();
            Box::new(Hex::new(spec, move |scratch: &Scratch| {
                get(&program, scratch)
            }))
        })
    })
}

fn get(mix: &Path, scratch: &Scratch) -> Result<(), Error> {
    let _log = Scratch::run(scratch.command(mix).args(GET), RESOLVER_TIMEOUT)?;
    Ok(())
}
