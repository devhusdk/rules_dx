extern crate alloc;

mod modules;

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use core::fmt;
use dx_lock::{Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use std::fs;
use std::io::{self, Cursor};

const FIXED_FORM_EXTENSIONS: &[&str] = &["f", "F"];
const FREE_FORM_EXTENSIONS: &[&str] = &["f90", "f95", "f03", "f08", "F90", "F95", "F03", "F08"];
const MEMBER_LIMIT: u64 = 8 << 20i32;

#[derive(Debug)]
pub struct Contents {
    manifest: String,
    modules: BTreeMap<String, BTreeSet<String>>,
    top_dir: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Dependency {
    name: String,
    reference: String,
    url: String,
}

pub struct Fpm<'download> {
    download: &'download dyn Download,
    manifest: String,
}

impl<'download> Fpm<'download> {
    fn describe(&self, dependency: &Dependency) -> Result<(Package, Vec<Dependency>), Error> {
        let name = &dependency.name;
        let failed = |error: Error| Error::new(format!("dependency {name}: {error}"));
        let bytes = self.download.bytes(&dependency.url).map_err(failed)?;
        let contents = read_archive(&bytes, &self.manifest).map_err(failed)?;
        let deps = parse_dependencies(&contents.manifest, false).map_err(failed)?;
        let source_dir = library_source_dir(&contents.manifest).map_err(failed)?;
        let library = format!("{}/{source_dir}/", contents.top_dir);
        let provides: BTreeSet<String> = contents
            .modules
            .into_iter()
            .filter(|(path, _)| path.starts_with(&library))
            .flat_map(|(_, modules)| modules)
            .collect();
        let package = Package {
            archives: vec![Archive {
                kind: String::new(),
                platform: String::new(),
                sha256: dx_digest::sha256_hex(&bytes),
                sha512: String::new(),
                strip_prefix: contents.top_dir,
                urls: vec![dependency.url.clone()],
            }],
            deps: deps.iter().map(|dep| dep.name.clone()).collect(),
            dev: false,
            extra: BTreeMap::from([("fpm_source_dir".to_owned(), source_dir.into())]),
            name: name.clone(),
            provides: provides.into_iter().collect(),
            version: dependency.reference.clone(),
        };
        Ok((package, deps))
    }

    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, download: &'download dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
        }
    }
}

impl fmt::Debug for Fpm<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fpm")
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
            let (package, deps) = match old.and_then(|lock| {
                lock.locked(&dependency.name, &dependency.reference, &dependency.url)
            }) {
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
            packages: packages.into_values().collect(),
        })
    }
}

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

fn library_source_dir(text: &str) -> Result<String, Error> {
    let data: toml::Table = toml::from_str(text).map_err(|error| Error::new(error.to_string()))?;
    let Some(value) = data
        .get("library")
        .and_then(|library| library.get("source-dir"))
    else {
        return Ok("src".to_owned());
    };
    let raw = value
        .as_str()
        .ok_or_else(|| Error::new("source-dir of [library] is not a string"))?;
    let parts: Vec<&str> = raw
        .split('/')
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    if parts.is_empty()
        || parts.contains(&"..")
        || raw.starts_with('/')
        || raw.contains(['\\', ':'])
    {
        return Err(Error::new(format!(
            "source-dir {raw:?} of [library] is not a directory below the package"
        )));
    }
    Ok(parts.join("/"))
}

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

#[inline]
pub fn read_archive(bytes: &[u8], manifest_name: &str) -> Result<Contents, Error> {
    let limits = dx_archive::Limits {
        max_entries: 1 << 16i32,
        max_entry_bytes: MEMBER_LIMIT,
        max_total_bytes: 64 << 20i32,
    };
    let mut top: Option<String> = None;
    let mut manifest = None;
    let mut modules = BTreeMap::new();
    dx_archive::visit(
        Cursor::new(bytes),
        dx_archive::Format::TarGz,
        limits,
        |path, kind, body| {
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
            } else if kind == dx_archive::EntryKind::File
                && let Some(fixed) = source_form(path)
            {
                let mut source = Vec::new();
                let _read: usize = body.read_to_end(&mut source)?;
                let declared = modules::declared(&String::from_utf8_lossy(&source), fixed);
                let _previous: Option<BTreeSet<String>> = modules.insert(path.to_owned(), declared);
            }
            Ok(())
        },
    )
    .map_err(|error| Error::new(error.to_string()))?;
    let top_dir = top.ok_or_else(|| Error::new("the archive is empty"))?;
    let manifest_text =
        manifest.ok_or_else(|| Error::new(format!("the archive has no {manifest_name}")))?;
    Ok(Contents {
        manifest: manifest_text,
        modules,
        top_dir,
    })
}

fn source_form(path: &str) -> Option<bool> {
    let (_, extension) = path.rsplit_once('.')?;
    if FIXED_FORM_EXTENSIONS.contains(&extension) {
        Some(true)
    } else {
        FREE_FORM_EXTENSIONS.contains(&extension).then_some(false)
    }
}

fn from_lock(old: Option<&Lock>, name: &str) -> Option<Dependency> {
    let package = old?.packages.iter().find(|package| package.name == name)?;
    Some(Dependency {
        name: package.name.clone(),
        reference: package.version.clone(),
        url: package.archives.first()?.urls.first()?.clone(),
    })
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("fpm", Spec::from, args, |_, spec, http| {
        Box::new(Fpm::new(spec, http))
    })
}
