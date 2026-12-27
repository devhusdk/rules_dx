extern crate alloc;

mod modules;

use alloc::collections::BTreeMap;
use core::fmt;
use dx_families::Hub;
use dx_lock::{
    Archive, Download, Error, Lock, Package, RESOLVER_TIMEOUT, Resolution, Resolver, Scratch, Spec,
};
use dx_lockfiles::beam_terms::{Term, elixir, option};
use dx_lockfiles::package_resolved::url_name;
use std::fs;
use std::path::Path;

const HEX_REPO: &str = "https://repo.hex.pm/tarballs/";

const COMPLETE: usize = 8;

const GET: &[&str] = &["do", "deps.get", "+", "deps.unlock", "--unused"];

pub struct Hex<'download, Get> {
    download: &'download dyn Download,
    get: Get,
    manifest: String,
    mix: String,
}

impl<Get> fmt::Debug for Hex<'_, Get> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hex").finish_non_exhaustive()
    }
}

impl<'download, Get> Hex<'download, Get>
where
    Get: Fn(&Scratch) -> Result<(), Error>,
{
    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, download: &'download dyn Download, get: Get) -> Self {
        let first = |names: &[String]| names.first().cloned().unwrap_or_default();
        Self {
            download,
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
        manifest: vec![hub.manifest.clone()],
        state: hub.state.iter().cloned().collect(),
    }
}

impl<Get> Resolver for Hex<'_, Get>
where
    Get: Fn(&Scratch) -> Result<(), Error>,
{
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let read = |name: &str| fs::read_to_string(scratch.set().join(name)).ok();
        let mix = &self.mix;
        if read(mix).is_none_or(|text| is_incomplete(&text)) {
            (self.get)(scratch)?;
        }
        let text = read(mix).ok_or_else(|| {
            Error::new(format!(
                "mix deps.get wrote no {mix}; list a package in {} first",
                self.manifest
            ))
        })?;
        let mut packages = mix_entries(&text)
            .and_then(|entries| mix_packages(&entries))
            .map_err(|error| Error::new(format!("{mix}: {error}")))?;
        for package in &mut packages {
            package.provides = provides(package, old, self.download)?;
        }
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
            urls: vec![tarball_url(name, version)],
            sha256: lowered,
            sha512: String::new(),
            strip_prefix: String::new(),
            platform: String::new(),
            kind: String::new(),
        }],
        deps,
        provides: Vec::new(),
        dev: false,
        extra: BTreeMap::new(),
    })
}

fn provides(
    package: &Package,
    old: Option<&Lock>,
    download: &dyn Download,
) -> Result<Vec<String>, Error> {
    let (name, version) = (&package.name, &package.version);
    let url = tarball_url(name, version);
    if let Some(locked) = old
        .and_then(|lock| lock.locked(name, version, &url))
        .filter(|locked| locked.archives == package.archives)
    {
        return Ok(locked.provides.clone());
    }
    let failed = |error: Error| Error::new(format!("{name} {version}: {error}"));
    let bytes = download.bytes(&url).map_err(failed)?;
    let sha256 = dx_digest::sha256_hex(&bytes);
    if package
        .archives
        .iter()
        .any(|archive| archive.sha256 != sha256)
    {
        return Err(failed(Error::new(format!(
            "{url} has sha256 {sha256}, which is not the checksum in the lock"
        ))));
    }
    let names = modules::provided(&bytes).map_err(failed)?;
    Ok(names.into_iter().collect())
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("elixir_lock", ["--mix"], args, |[mix], rest| {
        dx_lock::run_hub("hex", spec, rest, |_, spec, http| {
            let program = mix.clone();
            Box::new(Hex::new(spec, http, move |scratch: &Scratch| {
                get(&program, scratch)
            }))
        })
    })
}

fn get(mix: &Path, scratch: &Scratch) -> Result<(), Error> {
    let _log = Scratch::run(scratch.command(mix).args(GET), RESOLVER_TIMEOUT)?;
    Ok(())
}

#[inline]
pub fn is_release_of(
    name: &str,
    version: &str,
    repository: &str,
    download: &dyn Download,
) -> Result<bool, Error> {
    let url = tarball_url(name, version);
    let links = match download.bytes(&url) {
        Ok(bytes) => modules::links(&bytes),
        Err(error) if error.is_missing() => return Ok(false),
        Err(error) => Err(error),
    }
    .map_err(|error| Error::new(format!("{url}: {error}")))?;
    let own = url_name(repository).to_lowercase();
    Ok(links
        .iter()
        .any(|link| url_name(link).to_lowercase() == own))
}

fn tarball_url(name: &str, version: &str) -> String {
    format!("{HEX_REPO}{name}-{version}.tar")
}
