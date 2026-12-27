extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use dx_atomic_fs::write_scratch;
use dx_lock::{
    Archive, Error, Lock, Package, RESOLVER_TIMEOUT, Resolution, Resolver, Scratch, Spec,
};
use dx_lockfiles::opam::{self, Checksum, LOCKED_SUFFIX, Source};
use dx_os_sys_core::fs::link_dir;
use dx_path::without_verbatim;

const CACHE: &str = "https://opam.ocaml.org/cache";

const ROOT_CONFIG: &str = r#"opam-version: "2.0"
opam-root-version: "2.6"
repositories: "default"
"#;

const ROOT_REPOSITORIES: &str = r#"opam-version: "2.0"
repositories: "default" {"https://opam.ocaml.org"}
"#;

const MANIFEST_SUFFIX: &str = ".opam";

const SWITCH: &str = "dx";

pub const UNPINNED: &str = "opam_unpinned";

#[derive(Debug)]
#[non_exhaustive]
pub struct Opam {
    pub compiler: String,
    pub opam: PathBuf,
    pub repository: PathBuf,
}

struct Entry {
    deps: BTreeSet<String>,
    source: Option<Source>,
}

#[derive(Default)]
struct Links {
    pinned: BTreeSet<String>,
    seen: BTreeSet<String>,
    unpinned: BTreeSet<String>,
}

impl Links {
    fn follow(&mut self, entry: &Entry, entries: &BTreeMap<String, Entry>) {
        for dep in &entry.deps {
            if !self.seen.insert(dep.clone()) {
                continue;
            }
            match entries.get(dep) {
                None => drop(self.unpinned.insert(dep.clone())),
                Some(found) if found.source.is_some() => drop(self.pinned.insert(dep.clone())),
                Some(found) => self.follow(found, entries),
            }
        }
    }
}

impl Opam {
    #[inline]
    #[must_use]
    pub const fn new(opam: PathBuf, repository: PathBuf, compiler: String) -> Self {
        Self {
            compiler,
            opam,
            repository,
        }
    }

    fn snapshot(&self) -> Result<PathBuf, Error> {
        let failed =
            |error: io::Error| Error::new(format!("{}: {error}", self.repository.display()));
        let real = without_verbatim(&self.repository.canonicalize().map_err(failed)?);
        real.parent()
            .map(PathBuf::from)
            .ok_or_else(|| Error::new("the opam repository has no directory"))
    }

    fn write_root(&self, root: &Path) -> Result<(), Error> {
        let failed = |error: io::Error| Error::new(format!("{}: {error}", root.display()));
        let repositories = root.join("repo");
        fs::create_dir_all(&repositories).map_err(failed)?;
        write_scratch(&root.join("config"), ROOT_CONFIG.as_bytes()).map_err(failed)?;
        write_scratch(
            &repositories.join("repos-config"),
            ROOT_REPOSITORIES.as_bytes(),
        )
        .map_err(failed)?;
        link_dir(&self.snapshot()?, &repositories.join("default")).map_err(failed)
    }

    fn solve(&self, scratch: &Scratch, manifests: &[String]) -> Result<(), Error> {
        let root = scratch.home().join("opam");
        self.write_root(&root)?;
        let run = |args: &[&str], files: &[String]| {
            let mut command = scratch.command(&self.opam);
            let _configured = command
                .env("OPAMNODEPEXTS", "1")
                .env("OPAMROOT", &root)
                .env("OPAMROOTISOK", "1")
                .env("OPAMSWITCH", SWITCH)
                .env("OPAMVAR_arch", "x86_64")
                .env("OPAMVAR_os", "linux")
                .env("OPAMVAR_os_distribution", "debian")
                .env("OPAMVAR_os_family", "debian")
                .env("OPAMYES", "1")
                .args(args)
                .args(files);
            Scratch::run(&mut command, RESOLVER_TIMEOUT).map(drop)
        };
        let compiler = format!("ocaml-base-compiler.{}", self.compiler);
        run(
            &[
                "switch",
                "create",
                SWITCH,
                "--fake",
                "--packages",
                &compiler,
            ],
            &[],
        )?;
        let files: Vec<String> = manifests.iter().map(|name| format!("./{name}")).collect();
        run(&["install", "--deps-only", "--fake", "--with-test"], &files)?;
        run(&["lock"], &files)
    }

    fn entry(snapshot: &Path, name: &str, version: &str) -> Result<Entry, Error> {
        let path = snapshot
            .join("packages")
            .join(name)
            .join(format!("{name}.{version}"))
            .join("opam");
        let text = fs::read_to_string(&path).map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                Error::new(format!(
                    "the pinned opam repository has no {name} {version}"
                ))
            } else {
                Error::new(format!("{}: {error}", path.display()))
            }
        })?;
        let failed = |error: dx_lockfiles::Error| Error::new(format!("{name} {version} {error}"));
        Ok(Entry {
            deps: opam::dependencies(&text, "depends")
                .map_err(failed)?
                .into_iter()
                .filter(|dep| !dep.dev && !opam::is_toolchain(&dep.name) && dep.name != name)
                .map(|dep| dep.name)
                .collect(),
            source: opam::source(&text).map_err(failed)?,
        })
    }

    #[inline]
    pub fn packages(&self, pins: &BTreeMap<String, String>) -> Result<Vec<Package>, Error> {
        let snapshot = self.snapshot()?;
        let mut entries = BTreeMap::new();
        for (name, version) in pins {
            if !opam::is_toolchain(name) {
                let _new = entries.insert(name.clone(), Self::entry(&snapshot, name, version)?);
            }
        }
        let mut out = Vec::new();
        for (name, version) in pins {
            let Some((entry, source)) = entries
                .get(name)
                .and_then(|entry| Some((entry, entry.source.as_ref()?)))
            else {
                continue;
            };
            let mut links = Links::default();
            links.follow(entry, &entries);
            let _itself = links.pinned.remove(name);
            let mut extra = BTreeMap::new();
            if !links.unpinned.is_empty() {
                let _previous =
                    extra.insert(UNPINNED.to_owned(), serde_json::json!(links.unpinned));
            }
            out.push(Package {
                archives: vec![archive(source)],
                deps: links.pinned.into_iter().collect(),
                extra,
                name: name.clone(),
                provides: vec![main_module(name)],
                version: version.clone(),
                ..Package::default()
            });
        }
        Ok(out)
    }
}

impl Resolver for Opam {
    #[inline]
    fn resolve(&self, scratch: &Scratch, _old: Option<&Lock>) -> Result<Resolution, Error> {
        let manifests = names(scratch, MANIFEST_SUFFIX)?;
        let mut locked = names(scratch, LOCKED_SUFFIX)?;
        if locked.is_empty() {
            self.solve(scratch, &manifests)?;
            locked = names(scratch, LOCKED_SUFFIX)?;
        }
        let own: BTreeSet<&str> = manifests
            .iter()
            .filter_map(|name| name.strip_suffix(MANIFEST_SUFFIX))
            .collect();
        let mut pins = BTreeMap::new();
        for name in &locked {
            let text = fs::read_to_string(scratch.set().join(name))
                .map_err(|error| Error::new(format!("{name}: {error}")))?;
            for (package, pin) in
                opam::pins(&text).map_err(|error| Error::new(format!("{name} {error}")))?
            {
                if pin.tooling || own.contains(package.as_str()) {
                    continue;
                }
                if let Some(origin) = pin.origin {
                    return Err(Error::new(format!(
                        "{name} pins {package} to {origin}; the lock holds only packages of the opam repository"
                    )));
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
            packages: self.packages(&pins)?,
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

fn names(scratch: &Scratch, suffix: &str) -> Result<Vec<String>, Error> {
    let failed = |error: io::Error| Error::new(error.to_string());
    let mut out = Vec::new();
    for entry in fs::read_dir(scratch.set()).map_err(failed)? {
        let name = entry.map_err(failed)?.file_name();
        out.extend(
            name.to_str()
                .filter(|name| name.ends_with(suffix))
                .map(str::to_owned),
        );
    }
    out.sort();
    Ok(out)
}

fn archive(source: &Source) -> Archive {
    let urls = |kind: &str, digest: &str| {
        let folder: String = digest.chars().take(2).collect();
        vec![
            source.src.clone(),
            format!("{CACHE}/{kind}/{folder}/{digest}"),
        ]
    };
    match &source.checksum {
        Checksum::Sha256(digest) => Archive {
            sha256: digest.clone(),
            urls: urls("sha256", digest),
            ..Archive::default()
        },
        Checksum::Sha512(digest) => Archive {
            sha512: digest.clone(),
            urls: urls("sha512", digest),
            ..Archive::default()
        },
    }
}

fn main_module(package: &str) -> String {
    let mut module = package.replace(['-', '.'], "_");
    if let Some(first) = module.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    module
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "ocaml_lock",
        ["--opam", "--repository"],
        args,
        |[opam, repository], rest| {
            dx_lock::run_hub("opam", Spec::from, rest, |_, _, _| {
                Box::new(Opam::new(
                    opam,
                    repository,
                    env!("OCAML_VERSION").to_owned(),
                ))
            })
        },
    )
}
