extern crate alloc;

mod modules;
mod refs;
mod settings;

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use core::fmt;
use dx_lock::{Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use serde_json::Value;
use std::fs;
use std::io::{self, Cursor};

const BRANCH_KEY: &str = "fpm_branch";
const FIXED_FORM_EXTENSIONS: &[&str] = &["f", "for", "F", "FOR", "fpp", "FPP"];
const FREE_FORM_EXTENSIONS: &[&str] = &["f90", "f95", "f03", "f08", "F90", "F95", "F03", "F08"];
const GITHUB: &str = "https://github.com/";
const HEAD: &str = "HEAD";
const REFERENCE_KEYS: [&str; 4] = ["git", "tag", "rev", "branch"];
const OTHER_KEYS: [&str; 6] = [
    "path",
    "namespace",
    "v",
    "preprocess",
    "features",
    "profile",
];
const LIBRARY_NAMES: &[&str] = &["blas", "hdf5", "mpi", "netcdf", "openmp"];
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
    repo: String,
    source: Source,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Source {
    Branch(String),
    Fixed(String),
}

#[derive(Default)]
struct Needs {
    dependencies: Vec<Dependency>,
    libraries: BTreeSet<String>,
}

impl Needs {
    fn add(&mut self, raw: Option<&toml::Value>, table: &str) -> Result<(), Error> {
        let Some(found) = raw else {
            return Ok(());
        };
        let entries = found
            .as_table()
            .ok_or_else(|| Error::new(format!("[{table}] is not a table")))?;
        for (name, value) in entries {
            if value.get("path").is_some() {
                continue;
            }
            if value.as_str() == Some("*") && LIBRARY_NAMES.contains(&name.as_str()) {
                let _new: bool = self.libraries.insert(name.clone());
                continue;
            }
            self.dependencies.push(dependency(name, value)?);
        }
        Ok(())
    }
}

struct Chosen {
    by: String,
    dependency: Dependency,
    reference: String,
    url: String,
}

pub struct Fpm<'download> {
    download: &'download dyn Download,
    manifest: String,
}

impl<'download> Fpm<'download> {
    fn describe(
        &self,
        dependency: &Dependency,
        reference: &str,
    ) -> Result<(Package, Vec<Dependency>), Error> {
        let name = &dependency.name;
        let failed = |error: Error| Error::new(format!("dependency {name}: {error}"));
        let url = archive_url(&dependency.repo, reference);
        let bytes = self.download.bytes(&url).map_err(failed)?;
        let contents = read_archive(&bytes, &self.manifest).map_err(failed)?;
        let needs = parse_dependencies(&contents.manifest, false).map_err(failed)?;
        let deps = needs.dependencies;
        let mut settings = settings::read(&contents.manifest).map_err(failed)?;
        settings.libraries.extend(needs.libraries);
        let source_dir = &settings.source_dir;
        let library = format!("{}/{source_dir}/", contents.top_dir);
        let provides: BTreeSet<String> = contents
            .modules
            .into_iter()
            .filter(|(path, _)| path.starts_with(&library))
            .flat_map(|(_, modules)| modules)
            .collect();
        let mut extra = settings.extra();
        if let Source::Branch(branch) = &dependency.source {
            let _previous: Option<Value> =
                extra.insert(BRANCH_KEY.to_owned(), branch.clone().into());
        }
        let package = Package {
            archives: vec![Archive {
                kind: String::new(),
                platform: String::new(),
                sha256: dx_digest::sha256_hex(&bytes),
                sha512: String::new(),
                strip_prefix: contents.top_dir,
                urls: vec![url],
            }],
            deps: deps.iter().map(|dep| dep.name.clone()).collect(),
            dev: false,
            extra,
            name: name.clone(),
            provides: provides.into_iter().collect(),
            version: reference.to_owned(),
        };
        Ok((package, deps))
    }

    fn head(&self, repo: &str, branch: &str) -> Result<String, Error> {
        let url = format!("{GITHUB}{repo}/info/refs?service=git-upload-pack");
        let bytes = self.download.bytes(&url)?;
        let wanted = if branch == HEAD {
            HEAD.to_owned()
        } else {
            format!("refs/heads/{branch}")
        };
        refs::commit(&bytes, &wanted)?
            .ok_or_else(|| Error::new(format!("{GITHUB}{repo} has no branch {branch}")))
    }

    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, download: &'download dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
        }
    }

    fn reference(&self, dependency: &Dependency, old: Option<&Lock>) -> Result<String, Error> {
        let branch = match &dependency.source {
            Source::Branch(branch) => branch,
            Source::Fixed(reference) => return Ok(reference.clone()),
        };
        let locked = old.and_then(|lock| {
            lock.packages
                .iter()
                .find(|package| from_package(package).as_ref() == Some(dependency))
        });
        match locked {
            Some(package) => Ok(package.version.clone()),
            None => self
                .head(&dependency.repo, branch)
                .map_err(|error| Error::new(format!("dependency {}: {error}", dependency.name))),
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
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let text = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let roots = parse_dependencies(&text, true)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?
            .dependencies;
        let mut chosen: BTreeMap<String, Chosen> = BTreeMap::new();
        let mut packages: BTreeMap<String, Package> = BTreeMap::new();
        let mut queue: VecDeque<(Dependency, String)> = roots
            .into_iter()
            .map(|dependency| (dependency, self.manifest.clone()))
            .collect();
        while let Some((dependency, by)) = queue.pop_front() {
            let seen = chosen.get(&dependency.name);
            if seen.is_some_and(|first| first.dependency == dependency) {
                continue;
            }
            let reference = self.reference(&dependency, old)?;
            let url = archive_url(&dependency.repo, &reference);
            if let Some(first) = seen {
                if first.url != url {
                    return Err(Error::new(format!(
                        "{} is wanted at {} by {} and at {reference} by {by}",
                        dependency.name, first.reference, first.by
                    )));
                }
                continue;
            }
            let kept = known
                .and_then(|lock| lock.locked(&dependency.name, &reference, &url))
                .filter(|package| from_package(package).as_ref() == Some(&dependency))
                .and_then(|package| {
                    let deps: Option<Vec<Dependency>> = package
                        .deps
                        .iter()
                        .map(|dep| from_lock(known, dep))
                        .collect();
                    Some((package.clone(), deps?))
                });
            let (package, deps) = match kept {
                Some(kept_package) => kept_package,
                None => self.describe(&dependency, &reference)?,
            };
            for dep in deps {
                queue.push_back((dep, dependency.name.clone()));
            }
            let _replaced: Option<Package> = packages.insert(package.name.clone(), package);
            let _previous: Option<Chosen> = chosen.insert(
                dependency.name.clone(),
                Chosen {
                    by,
                    dependency,
                    reference,
                    url,
                },
            );
        }
        Ok(Resolution {
            packages: packages.into_values().collect(),
        })
    }
}

fn archive_url(repo: &str, reference: &str) -> String {
    format!("{GITHUB}{repo}/archive/{reference}.tar.gz")
}

fn github_repo(git: &str) -> Result<String, Error> {
    git.strip_prefix(GITHUB)
        .map(|rest| rest.trim_end_matches('/').trim_end_matches(".git"))
        .filter(|rest| {
            let parts: Vec<&str> = rest.split('/').collect();
            parts.len() == 2 && parts.iter().all(|part| !part.is_empty())
        })
        .map(str::to_owned)
        .ok_or_else(|| {
            Error::new(format!(
                "{git} is not supported; only https://github.com/<owner>/<repo> git URLs are"
            ))
        })
}

fn built_in(name: &str) -> Option<Dependency> {
    let (repo, source) = match name {
        "minpack" => (
            "fortran-lang/minpack",
            Source::Fixed("v2.0.0-rc.1".to_owned()),
        ),
        "stdlib" => (
            "fortran-lang/stdlib",
            Source::Branch("stdlib-fpm".to_owned()),
        ),
        _ => return None,
    };
    Some(Dependency {
        name: name.to_owned(),
        repo: repo.to_owned(),
        source,
    })
}

fn dependency(name: &str, value: &toml::Value) -> Result<Dependency, Error> {
    if value.as_str() == Some("*")
        && let Some(found) = built_in(name)
    {
        return Ok(found);
    }
    check_keys(name, value)?;
    let field = |key: &str| value.get(key).and_then(toml::Value::as_str);
    let git = field("git").ok_or_else(|| {
        Error::new(format!(
            "{name} has no git URL, and dx does not lock packages of the fpm registry; give it the git URL and tag of its repository"
        ))
    })?;
    let source = field("tag").or_else(|| field("rev")).map_or_else(
        || Source::Branch(field("branch").unwrap_or(HEAD).to_owned()),
        |reference| Source::Fixed(reference.to_owned()),
    );
    Ok(Dependency {
        name: name.to_owned(),
        repo: github_repo(git)?,
        source,
    })
}

fn check_keys(name: &str, value: &toml::Value) -> Result<(), Error> {
    for (key, field) in value.as_table().into_iter().flatten() {
        if REFERENCE_KEYS.contains(&key.as_str()) {
            if !field.is_str() {
                return Err(Error::new(format!(
                    "{name}: {key} is not a string; write it in quotes"
                )));
            }
        } else if !OTHER_KEYS.contains(&key.as_str()) {
            return Err(Error::new(format!(
                "{name} has an unknown key {key}; dx reads {}",
                REFERENCE_KEYS.join(", ")
            )));
        }
    }
    Ok(())
}

fn parse_dependencies(text: &str, of_project: bool) -> Result<Needs, Error> {
    let data: toml::Table = toml::from_str(text).map_err(|error| Error::new(error.to_string()))?;
    let mut needs = Needs::default();
    needs.add(data.get("dependencies"), "dependencies")?;
    if of_project {
        needs.add(data.get("dev-dependencies"), "dev-dependencies")?;
        for kind in ["executable", "example", "test"] {
            let targets = data.get(kind).and_then(toml::Value::as_array);
            for target in targets.into_iter().flatten() {
                needs.add(target.get("dependencies"), &format!("{kind}.dependencies"))?;
            }
        }
    }
    Ok(needs)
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

fn from_lock(known: Option<&Lock>, name: &str) -> Option<Dependency> {
    from_package(
        known?
            .packages
            .iter()
            .find(|package| package.name == name)?,
    )
}

fn from_package(package: &Package) -> Option<Dependency> {
    let (repo, _) = package
        .archives
        .first()?
        .urls
        .first()?
        .strip_prefix(GITHUB)?
        .split_once("/archive/")?;
    let source = package
        .extra
        .get(BRANCH_KEY)
        .and_then(Value::as_str)
        .map_or_else(
            || Source::Fixed(package.version.clone()),
            |branch| Source::Branch(branch.to_owned()),
        );
    Some(Dependency {
        name: package.name.clone(),
        repo: repo.to_owned(),
        source,
    })
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("fpm", Spec::from, args, |_, spec, http| {
        Box::new(Fpm::new(spec, http))
    })
}
