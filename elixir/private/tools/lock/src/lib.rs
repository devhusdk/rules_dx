extern crate alloc;

mod modules;
mod requirements;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use dx_families::Hub;
use dx_lock::{
    Archive, Download, Error, Lock, Package, RESOLVER_TIMEOUT, Resolution, Resolver, Scratch, Spec,
};
use dx_lockfiles::beam_terms::{Term, elixir, option};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::Path;

const HEX_REPO: &str = "https://repo.hex.pm/tarballs/";

const HEX_REPOSITORY: &str = "hexpm";

const COMPLETE: usize = 8;

const GET: &[&str] = &[
    "do",
    "deps.get",
    "+",
    "deps.unlock",
    "--unused",
    "+",
    "dx_lock.deps",
];

const GIT_DEPS: &str = "git_deps.json";

const ASSETS: &str = "assets";

const SPARSE: &str = "sparse";

const C_CODE: &str = "c_code";

const NIFS: &str = include_str!("../../../lock/nifs.json");

const GITHUB: &str = "https://github.com/";

const SETUP: &str = concat!(
    include_str!("../github.ex"),
    "\nMix.SCM.prepend(DxLock.GitHub)\nCode.compile_file(\"mix.exs\")\n"
);

type GitPackages = BTreeMap<String, (bool, Vec<String>)>;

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

    fn unmet(
        &self,
        scratch: &Scratch,
        mix_lock: &str,
        old: Option<&Lock>,
    ) -> Result<Option<String>, Error> {
        let Ok(entries) = mix_entries(mix_lock) else {
            return Ok(None);
        };
        let Ok(mut packages) = mix_packages(&entries) else {
            return Ok(None);
        };
        for package in packages.iter_mut().filter(|package| is_git(package)) {
            if let Some(locked) = locked(package, old) {
                package.deps.clone_from(&locked.deps);
                package.extra.clone_from(&locked.extra);
            }
        }
        let manifest = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        Ok(requirements::unmet(&manifest, &entries, &packages))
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
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let read = |name: &str| fs::read_to_string(scratch.set().join(name)).ok();
        let mix = &self.mix;
        match read(mix).filter(|text| !is_incomplete(text, old)) {
            None => (self.get)(scratch)?,
            Some(kept) => {
                if let Some(problem) = self.unmet(scratch, &kept, old)? {
                    (self.get)(scratch).map_err(|error| {
                        Error::new(format!(
                            "{mix} is not known to meet {}: {problem}. Run `dx update --apply hex`. Mix could not lock it: {error}",
                            self.manifest
                        ))
                    })?;
                }
            }
        }
        let text = read(mix).ok_or_else(|| {
            Error::new(format!(
                "mix deps.get wrote no {mix}; list a package in {} first",
                self.manifest
            ))
        })?;
        let mut packages = mix_entries(&text)
            .and_then(|entries| {
                let mut packages = mix_packages(&entries)?;
                add_locked_optional(&entries, &mut packages);
                Ok(packages)
            })
            .map_err(|error| Error::new(format!("{mix}: {error}")))?;
        let mut git = git_packages(scratch)?;
        for package in &mut packages {
            let found = git.remove(&package.name).filter(|_| is_git(package));
            let locked = locked(package, known).filter(|locked| {
                found
                    .as_ref()
                    .is_none_or(|&(assets, _)| assets == is_assets(locked))
            });
            if let Some(locked) = locked {
                package.provides.clone_from(&locked.provides);
                package.archives.clone_from(&locked.archives);
                package.extra.clone_from(&locked.extra);
                if is_git(package) {
                    package.deps.clone_from(&locked.deps);
                }
                continue;
            }
            if is_git(package) {
                let (assets, deps) = found.ok_or_else(|| {
                    Error::new(format!("mix did not read the git package {}", package.name))
                })?;
                package.deps = deps;
                if assets {
                    let _old: Option<Value> =
                        package.extra.insert(ASSETS.to_owned(), Value::Bool(true));
                }
            }
            fetch(package, self.download)?;
        }
        Ok(Resolution { packages })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }

    #[inline]
    fn warnings(&self, lock: &Lock) -> Vec<String> {
        let built: BTreeMap<String, Value> = serde_json::from_str(NIFS).unwrap_or_default();
        lock.packages
            .iter()
            .filter(|package| {
                package.extra.contains_key(C_CODE) && !built.contains_key(&package.name)
            })
            .map(|package| unbuilt_c_code(&package.name))
            .collect()
    }
}

#[inline]
#[must_use]
pub fn unsupported_mix_entry(mix_lock: &str) -> Option<String> {
    let mut entries = mix_entries(mix_lock).ok()?;
    entries.retain(|(_, entry)| !is_short(entry));
    mix_packages(&entries).err().map(|error| error.to_string())
}

fn unbuilt_c_code(name: &str) -> String {
    format!(
        "the Hex package {name} has C code, which dx does not build, so calls into that code fail \
         when the program runs. To build it, write third_party/{name}.BUILD.bazel with an \
         erlang_nif for the C code and an app that lists it in nifs, next to a BUILD.bazel that \
         may be empty. Then add this to MODULE.bazel: hex.annotation(package = \"{name}\", \
         build_file = \"//third_party:{name}.BUILD.bazel\")"
    )
}

fn is_incomplete(mix_lock: &str, old: Option<&Lock>) -> bool {
    mix_entries(mix_lock).is_ok_and(|entries| {
        entries.iter().any(|(_, entry)| is_short(entry))
            || mix_packages(&entries).is_ok_and(|packages| {
                packages
                    .iter()
                    .any(|package| is_git(package) && locked(package, old).is_none())
            })
    })
}

fn is_git(package: &Package) -> bool {
    package
        .archives
        .iter()
        .any(|archive| !archive.strip_prefix.is_empty())
}

fn is_assets(package: &Package) -> bool {
    package.extra.contains_key(ASSETS)
}

fn git_packages(scratch: &Scratch) -> Result<GitPackages, Error> {
    let failed = |error: &dyn fmt::Display| Error::new(format!("{GIT_DEPS}: {error}"));
    match fs::read_to_string(scratch.tmp().join(GIT_DEPS)) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| failed(&error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(failed(&error)),
    }
}

fn locked<'lock>(package: &Package, old: Option<&'lock Lock>) -> Option<&'lock Package> {
    let [archive] = package.archives.as_slice() else {
        return None;
    };
    old?.locked(&package.name, &package.version, archive.urls.first()?)
        .filter(|locked| {
            if is_git(package) {
                locked.extra.get(SPARSE) == package.extra.get(SPARSE)
            } else {
                locked.archives == package.archives
            }
        })
}

fn is_short(entry: &Term) -> bool {
    let items = entry.items().unwrap_or_default();
    let field = |index: usize| items.get(index).and_then(Term::text);
    items.len() < COMPLETE
        && field(0) == Some("hex")
        && field(6).is_none_or(|repository| repository == HEX_REPOSITORY)
}

fn mix_dependencies(entry: &Term, optional: bool) -> Vec<String> {
    let deps = entry.items().and_then(|items| items.get(5)?.items());
    deps.unwrap_or_default()
        .iter()
        .filter_map(|dep| {
            let items = dep.items()?;
            let options = items.get(2).and_then(Term::items).unwrap_or_default();
            let is_optional = option(options, "optional").and_then(Term::text) == Some("true");
            (is_optional == optional)
                .then(|| option(options, "hex").or_else(|| items.first()))?
                .and_then(Term::text)
                .map(str::to_owned)
        })
        .collect()
}

fn add_locked_optional(entries: &[(Term, Term)], packages: &mut [Package]) {
    let names: BTreeSet<String> = packages
        .iter()
        .map(|package| package.name.clone())
        .collect();
    for ((_, entry), package) in entries.iter().zip(packages) {
        if !is_git(package) {
            let optional = mix_dependencies(entry, true);
            package
                .deps
                .extend(optional.into_iter().filter(|name| names.contains(name)));
        }
    }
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
        if kind == "git" {
            packages.push(git_package(name, items)?);
            continue;
        }
        if kind != "hex" {
            return Err(Error::new(format!(
                "entry {name} is a {kind} dependency; only hex and git entries are supported"
            )));
        }
        let field = |index: usize| items.get(index).and_then(Term::text);
        if items.len() < COMPLETE || field(6) != Some(HEX_REPOSITORY) {
            return Err(Error::new(format!(
                "entry {name} is not from the hexpm repository"
            )));
        }
        packages.push(package(
            field(1).unwrap_or_default(),
            field(2).unwrap_or_default(),
            field(7).unwrap_or_default(),
            mix_dependencies(entry, false),
        )?);
    }
    Ok(packages)
}

fn git_package(name: &str, items: &[Term]) -> Result<Package, Error> {
    let field = |index: usize| items.get(index).and_then(Term::text).unwrap_or_default();
    let (url, commit) = (field(1), field(2));
    let options = items.get(3).and_then(Term::items).unwrap_or_default();
    for unsupported in ["subdir", "submodules"] {
        if option(options, unsupported).is_some() {
            return Err(Error::new(format!(
                "entry {name} sets {unsupported}, which dx can't lock"
            )));
        }
    }
    let location = url.trim_end_matches('/').trim_end_matches(".git");
    let repository = location
        .strip_prefix(GITHUB)
        .and_then(|rest| rest.split_once('/'))
        .map(|(_, repository)| repository)
        .filter(|repository| !repository.is_empty() && !repository.contains('/'))
        .ok_or_else(|| {
            Error::new(format!(
                "entry {name} is not from {GITHUB}, and dx locks git packages only from there"
            ))
        })?;
    let version = ["tag", "ref"]
        .into_iter()
        .find_map(|key| option(options, key)?.text())
        .map(|tag| tag.strip_prefix('v').unwrap_or(tag))
        .filter(|tag| tag.contains('.') && tag.starts_with(|ch: char| ch.is_ascii_digit()))
        .unwrap_or(commit);
    let sparse = option(options, SPARSE).and_then(Term::text);
    let extra = sparse.map(|folder| {
        let folder = folder.trim_matches('/').to_owned();
        (SPARSE.to_owned(), Value::String(folder))
    });
    Ok(Package {
        name: name.to_owned(),
        version: version.to_owned(),
        archives: vec![Archive {
            urls: vec![format!("{location}/archive/{commit}.tar.gz")],
            sha256: String::new(),
            sha512: String::new(),
            strip_prefix: format!("{repository}-{commit}"),
            platform: String::new(),
            kind: String::new(),
        }],
        deps: Vec::new(),
        provides: Vec::new(),
        dev: false,
        extra: extra.into_iter().collect(),
    })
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

fn fetch(package: &mut Package, download: &dyn Download) -> Result<(), Error> {
    let git = is_git(package);
    let assets = is_assets(package);
    let release = format!("{} {}", package.name, package.version);
    let failed = |error: Error| Error::new(format!("{release}: {error}"));
    for archive in &mut package.archives {
        let url = archive.urls.first().map(String::as_str).unwrap_or_default();
        let bytes = download.bytes(url).map_err(failed)?;
        let sha256 = dx_digest::sha256_hex(&bytes);
        let contents = if git {
            archive.sha256 = sha256;
            if assets {
                Ok(modules::Contents::default())
            } else {
                modules::in_repository(&package.name, &bytes)
            }
        } else if archive.sha256 == sha256 {
            modules::in_release(&bytes)
        } else {
            return Err(failed(Error::new(format!(
                "{url} has sha256 {sha256}, which is not the checksum in the lock"
            ))));
        };
        let contents = contents.map_err(failed)?;
        if contents.has_c_code {
            let _old: Option<Value> = package.extra.insert(C_CODE.to_owned(), Value::Bool(true));
        }
        package.provides = contents.provides.into_iter().collect();
    }
    Ok(())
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
    let setup = scratch.tmp().join("setup.exs");
    dx_atomic_fs::write_scratch(&setup, SETUP.as_bytes())
        .map_err(|error| Error::new(format!("{}: {error}", setup.display())))?;
    let mut command = scratch.command(mix);
    let _log = Scratch::run(
        command
            .args(GET)
            .arg(scratch.tmp().join(GIT_DEPS))
            .env("MIX_EXS", setup),
        RESOLVER_TIMEOUT,
    )?;
    Ok(())
}

fn tarball_url(name: &str, version: &str) -> String {
    format!("{HEX_REPO}{name}-{version}.tar")
}
