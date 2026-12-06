//! Resolves fpm git dependencies into a lock.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, VecDeque};
use core::fmt;
use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use std::fs;
use std::io::{self, Cursor};

const MEMBER_LIMIT: u64 = 8 << 20i32;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Dependency {
    name: String,
    reference: String,
    url: String,
}

/// Resolver for fpm manifests with git dependencies.
pub struct Fpm<'download> {
    download: &'download dyn Download,
    manifest: String,
}

impl<'download> Fpm<'download> {
    fn describe(&self, dependency: &Dependency) -> Result<(Package, Vec<Dependency>), Error> {
        let name = &dependency.name;
        let failed = |error: Error| Error::new(format!("dependency {name}: {error}"));
        let bytes = self.download.bytes(&dependency.url).map_err(failed)?;
        let (strip_prefix, manifest) = read_archive(&bytes, &self.manifest).map_err(failed)?;
        let deps = parse_dependencies(&manifest, false).map_err(failed)?;
        let package = Package {
            archives: vec![Archive {
                kind: String::new(),
                platform: String::new(),
                sha256: dx_digest::sha256_hex(&bytes),
                strip_prefix,
                urls: vec![dependency.url.clone()],
            }],
            deps: deps.iter().map(|dep| dep.name.clone()).collect(),
            dev: false,
            extra: BTreeMap::new(),
            name: name.clone(),
            provides: vec![name.clone()],
            version: dependency.reference.clone(),
        };
        Ok((package, deps))
    }

    /// Builds a resolver from the spec's manifest name and an archive downloader.
    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, download: &'download dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
        }
    }

    /// Builds the lock spec from the fpm hub entry.
    #[inline]
    #[must_use]
    pub fn spec(hub: &dx_families::Hub) -> Spec {
        Spec {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone()],
            state: hub.state.iter().cloned().collect(),
        }
    }
}

impl fmt::Debug for Fpm<'_> {
    #[inline]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Fpm")
            .field("manifest", &self.manifest)
            .finish_non_exhaustive()
    }
}

impl Resolver for Fpm<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let text = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let roots = parse_dependencies(&text, true)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let mut chosen: BTreeMap<String, (Dependency, String)> = BTreeMap::new();
        let mut packages: BTreeMap<String, Package> = BTreeMap::new();
        let mut queue: VecDeque<(Dependency, String)> = roots
            .into_iter()
            .map(|dependency| (dependency, self.manifest.clone()))
            .collect();
        while let Some((dependency, by)) = queue.pop_front() {
            if let Some(entry) = chosen.get(&dependency.name) {
                let (seen, first) = (&entry.0, &entry.1);
                if seen.url != dependency.url {
                    return Err(Error::new(format!(
                        "{} is wanted at {} by {first} and at {} by {by}",
                        dependency.name, seen.reference, dependency.reference
                    )));
                }
                continue;
            }
            let _previous: Option<(Dependency, String)> =
                chosen.insert(dependency.name.clone(), (dependency.clone(), by));
            let (package, deps) = match kept(old, &dependency) {
                Some(package) => {
                    let locked: Option<Vec<Dependency>> =
                        package.deps.iter().map(|dep| from_lock(old, dep)).collect();
                    match locked {
                        Some(deps) => (package.clone(), deps),
                        None => self.describe(&dependency)?,
                    }
                }
                None => self.describe(&dependency)?,
            };
            for dep in deps {
                queue.push_back((dep, dependency.name.clone()));
            }
            let _replaced: Option<Package> = packages.insert(package.name.clone(), package);
        }
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages: packages.into_values().collect(),
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

/// # Errors
/// Fails when `git` is not an `https://github.com/<owner>/<repo>` URL.
fn archive_url(git: &str, reference: &str) -> Result<String, Error> {
    let repo = git
        .strip_prefix("https://github.com/")
        .map(|rest| rest.trim_end_matches('/').trim_end_matches(".git"))
        .filter(|rest| {
            let parts: Vec<&str> = rest.split('/').collect();
            parts.len() == 2 && parts.iter().all(|part| !part.is_empty())
        })
        .ok_or_else(|| {
            Error::new(format!(
                "{git} is not supported; only https://github.com/<owner>/<repo> git URLs are"
            ))
        })?;
    Ok(format!(
        "https://github.com/{repo}/archive/{reference}.tar.gz"
    ))
}

/// # Errors
/// Fails when the text is not TOML or a dependency is not a GitHub git URL pinned to a tag or rev.
fn parse_dependencies(text: &str, with_dev: bool) -> Result<Vec<Dependency>, Error> {
    let data: toml::Table = toml::from_str(text).map_err(|error| Error::new(error.to_string()))?;
    let tables: &[&str] = if with_dev {
        &["dependencies", "dev-dependencies"]
    } else {
        &["dependencies"]
    };
    let mut out: Vec<Dependency> = Vec::new();
    for table in tables {
        let Some(raw) = data.get(*table) else {
            continue;
        };
        let entries = raw
            .as_table()
            .ok_or_else(|| Error::new(format!("[{table}] is not a table")))?;
        for (name, value) in entries {
            let field = |key: &str| value.get(key).and_then(toml::Value::as_str);
            if field("path").is_some() {
                continue;
            }
            let git = field("git").ok_or_else(|| {
                Error::new(format!(
                    "{name} is not supported; only git dependencies are"
                ))
            })?;
            let reference = field("tag").or_else(|| field("rev")).ok_or_else(|| {
                Error::new(format!("{name} must pin its git source with tag or rev"))
            })?;
            if out.iter().any(|seen| &seen.name == name) {
                return Err(Error::new(format!("{name} is listed twice")));
            }
            out.push(Dependency {
                name: name.clone(),
                reference: reference.to_owned(),
                url: archive_url(git, reference)?,
            });
        }
    }
    Ok(out)
}

/// # Errors
/// Fails when the archive is unreadable, has no single top directory, or has no `manifest`.
#[inline]
pub fn read_archive(bytes: &[u8], manifest_name: &str) -> Result<(String, String), Error> {
    let limits = dx_archive::Limits {
        max_entries: 1 << 16i32,
        max_entry_bytes: MEMBER_LIMIT,
        max_total_bytes: 64 << 20i32,
    };
    let mut top: Option<String> = None;
    let mut manifest = None;
    dx_archive::visit(
        Cursor::new(bytes),
        dx_archive::Format::TarGz,
        limits,
        |path, _, body| {
            let first = path.split('/').next().unwrap_or_default();
            match top.as_deref() {
                Some(seen) if seen != first => {
                    return Err(io::Error::other(
                        "the archive has more than one top directory",
                    ));
                }
                Some(_) => {}
                None => top = Some(first.to_owned()),
            }
            if path == format!("{first}/{manifest_name}") {
                let mut text = String::new();
                let _read: usize = body.read_to_string(&mut text)?;
                manifest = Some(text);
            }
            Ok(())
        },
    )
    .map_err(|error| Error::new(error.to_string()))?;
    let top_dir = top.ok_or_else(|| Error::new("the archive is empty"))?;
    let manifest_text =
        manifest.ok_or_else(|| Error::new(format!("the archive has no {manifest_name}")))?;
    Ok((top_dir, manifest_text))
}

fn kept<'lock>(old: Option<&'lock Lock>, dependency: &Dependency) -> Option<&'lock Package> {
    old?.packages.iter().find(|package| {
        (&package.name, &package.version) == (&dependency.name, &dependency.reference)
            && matches!(
                package.archives.as_slice(),
                [archive] if archive.urls == [dependency.url.clone()] && !archive.sha256.is_empty()
            )
    })
}

fn from_lock(old: Option<&Lock>, name: &str) -> Option<Dependency> {
    let package = old?.packages.iter().find(|package| package.name == name)?;
    Some(Dependency {
        name: package.name.clone(),
        reference: package.version.clone(),
        url: package.archives.first()?.urls.first()?.clone(),
    })
}

/// Runs the fortran lock for a command line and returns the process exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("fpm") else {
        return dx_lock::missing_hub("fpm");
    };
    let spec = Fpm::spec(hub);
    let github = HttpFetch::new();
    dx_lock::run_process(&spec, &Fpm::new(&spec, &github), args)
}
