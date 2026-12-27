extern crate alloc;

use alloc::collections::BTreeMap;
use dx_families::Hub;
use dx_lock::{Archive, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_lockfiles::beam_terms::{Term, elixir, erlang, option};
use std::fs;

const HEX_REPO: &str = "https://repo.hex.pm/tarballs/";

const REBAR_LOCK: &str = "rebar.lock";

#[derive(Debug)]
pub struct Hex {
    mix: String,
}

impl Hex {
    #[inline]
    #[must_use]
    pub fn new(spec: &Spec) -> Self {
        Self {
            mix: spec.state.first().cloned().unwrap_or_default(),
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
}

impl Resolver for Hex {
    #[inline]
    fn resolve(&self, scratch: &Scratch, _old: Option<&Lock>) -> Result<Resolution, Error> {
        let read = |name: &str| fs::read_to_string(scratch.set().join(name)).ok();
        let mix = &self.mix;
        let packages = if let Some(text) = read(mix) {
            mix_entries(&text)
                .and_then(|entries| mix_packages(&entries))
                .map_err(|error| Error::new(format!("{mix}: {error}")))?
        } else if let Some(text) = read(REBAR_LOCK) {
            rebar_packages(&text).map_err(|error| Error::new(format!("{REBAR_LOCK}: {error}")))?
        } else {
            return Err(Error::new(format!(
                "the set has no {mix} or {REBAR_LOCK}; run mix deps.get or rebar3 lock first"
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
    let entries = mix_entries(mix_lock).ok()?;
    mix_packages(&entries).err().map(|error| error.to_string())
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
        if items.len() < 8 || field(6) != Some("hexpm") {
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
    dx_lock::run_hub("hex", Hex::spec, args, |_, spec, _| {
        Box::new(Hex::new(spec))
    })
}
