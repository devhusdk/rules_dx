use dx_lock::{Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_lockfiles::zon;
use lzma_rust2::XzReader;
use ruzstd::decoding::StreamingDecoder;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::fs;
use std::io;
use std::io::Cursor;
use std::io::Read;
use std::path::Path;

const GIT_HOSTS: [(&str, &str); 4] = [
    ("github.com", "archive"),
    ("gitlab.com", "-/archive"),
    ("codeberg.org", "archive"),
    ("git.sr.ht", "archive"),
];

const MEMBER_LIMIT: u64 = 8 << 20i32;

const LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 16i32,
    max_entry_bytes: MEMBER_LIMIT,
    max_total_bytes: 64 << 20i32,
};

const XZ_MEMORY_KIB: u32 = 128 << 10i32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    pub hash: String,
    pub name: String,
    pub url: String,
}

pub struct Zig<'a> {
    download: &'a dyn Download,
    manifest: String,
}

impl fmt::Debug for Zig<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Zig")
            .field("manifest", &self.manifest)
            .finish_non_exhaustive()
    }
}

struct Described {
    main: Option<String>,
    nested: Vec<Dependency>,
    sha256: String,
    strip_prefix: String,
}

struct Wanted {
    by: Option<String>,
    dependency: Dependency,
}

struct Selection {
    pending: VecDeque<String>,
    wanted: BTreeMap<String, Wanted>,
}

impl Selection {
    fn add(&mut self, dependency: Dependency, by: &str, manifest: &str) -> Result<(), Error> {
        let name = dependency.name.clone();
        if let Some(first) = self.wanted.get(&name) {
            if first.dependency.hash == dependency.hash {
                return Ok(());
            }
            let owner = first.by.as_ref().map_or_else(
                || format!("the root {manifest}"),
                |found| format!("dependency {found}"),
            );
            return Err(Error::new(format!(
                "dependency {by} needs {name} with hash {:?}, but {owner} has {:?}; one build holds one version of {name}",
                dependency.hash, first.dependency.hash
            )));
        }
        self.pending.push_back(name.clone());
        let _unused7 = self.wanted.insert(
            name,
            Wanted {
                by: Some(by.to_owned()),
                dependency,
            },
        );
        Ok(())
    }

    fn of_root(dependencies: BTreeMap<String, Dependency>) -> Self {
        Self {
            pending: dependencies.keys().cloned().collect(),
            wanted: dependencies
                .into_iter()
                .map(|(name, dependency)| {
                    (
                        name,
                        Wanted {
                            by: None,
                            dependency,
                        },
                    )
                })
                .collect(),
        }
    }
}

impl<'a> Zig<'a> {
    fn describe(&self, dependency: &Dependency) -> Result<Described, Error> {
        let name = &dependency.name;
        let failed = |message: String| Error::new(format!("dependency {name}: {message}"));
        let url = &dependency.url;
        let kind = archive_kind(url).ok_or_else(|| {
            failed(format!(
                "{url} is not supported; supported archives are .tar.gz, .tgz, .tar.xz, .tar.zst and .zip"
            ))
        })?;
        let bytes = self
            .download
            .bytes(url)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let wanted = main_candidates(name)
            .into_iter()
            .chain([self.manifest.clone()])
            .collect::<Vec<_>>();
        let members = read_members(&bytes, kind, &wanted)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let strip_prefix = dx_archive::top_dir(&members.names)
            .unwrap_or_default()
            .to_owned();
        let path = |file: &str| {
            if strip_prefix.is_empty() {
                file.to_owned()
            } else {
                format!("{strip_prefix}/{file}")
            }
        };
        let main = main_candidates(name)
            .into_iter()
            .find(|candidate| members.names.contains(&path(candidate)));
        let nested = match members.files.get(&path(&self.manifest)) {
            Some(zon) if main.is_some() => parse_dependencies(&String::from_utf8_lossy(zon))
                .map_err(|error| failed(format!("{}: {error}", self.manifest)))?
                .into_values()
                .collect(),
            _ => Vec::new(),
        };
        Ok(Described {
            main,
            nested,
            sha256: dx_digest::sha256_hex(&bytes),
            strip_prefix,
        })
    }

    #[must_use]
    #[inline]
    pub fn new(spec: &Spec, download: &'a dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    TarGz,
    TarXz,
    TarZst,
    Zip,
}

struct Members {
    files: BTreeMap<String, Vec<u8>>,
    names: BTreeSet<String>,
}

impl Members {
    fn add(
        &mut self,
        wanted: &[String],
    ) -> impl FnMut(&str, dx_archive::EntryKind, &mut dyn Read) -> io::Result<()> {
        |name, kind, body| {
            if kind != dx_archive::EntryKind::File {
                return Ok(());
            }
            let is_wanted = wanted.iter().any(|file| {
                name == file || name.split_once('/').is_some_and(|(_, rest)| rest == file)
            });
            if is_wanted {
                let mut bytes = Vec::new();
                let _unused2 = body.read_to_end(&mut bytes)?;
                let _unused3 = self.files.insert(name.to_owned(), bytes);
            }
            let _unused4 = self.names.insert(name.to_owned());
            Ok(())
        }
    }
}

impl Resolver for Zig<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let text = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let root = parse_dependencies(&text)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let kept = old.map(|lock| kept(lock, &root)).unwrap_or_default();
        let mut selection = Selection::of_root(root);
        let mut packages = Vec::new();
        let mut sourceless = BTreeSet::new();
        while let Some(name) = selection.pending.pop_front() {
            let Some(wanted) = selection.wanted.get(&name) else {
                continue;
            };
            let dependency = wanted.dependency.clone();
            let of_root = wanted.by.is_none();
            if let Some(package) = kept
                .get(&name)
                .filter(|package| package.version == dependency.hash)
            {
                for nested in package
                    .deps
                    .iter()
                    .filter_map(|dep| locked_dependency(kept.get(dep)?))
                {
                    selection.add(nested, &name, &self.manifest)?;
                }
                packages.push((*package).clone());
                continue;
            }
            let described = self.describe(&dependency)?;
            let Some(main) = described.main else {
                if of_root {
                    return Err(Error::new(format!(
                        "dependency {name}: no root source file; expected one of {}",
                        main_candidates(&name).join(", ")
                    )));
                }
                let _unused8 = sourceless.insert(name);
                continue;
            };
            let deps = described
                .nested
                .iter()
                .map(|nested| nested.name.clone())
                .collect();
            for nested in described.nested {
                selection.add(nested, &name, &self.manifest)?;
            }
            packages.push(Package {
                archives: vec![Archive {
                    kind: String::new(),
                    platform: String::new(),
                    sha256: described.sha256,
                    strip_prefix: described.strip_prefix,
                    urls: vec![dependency.url],
                }],
                deps,
                dev: false,
                extra: BTreeMap::from([("zig_main".to_owned(), json!(main))]),
                provides: vec![name.clone()],
                name,
                version: dependency.hash,
            });
        }
        for package in &mut packages {
            package.deps.retain(|dep| !sourceless.contains(dep));
        }
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages,
        })
    }
}

#[must_use]
#[inline]
pub fn main_candidates(name: &str) -> Vec<String> {
    vec![
        format!("src/{name}.zig"),
        "src/root.zig".to_owned(),
        "src/lib.zig".to_owned(),
        format!("{name}.zig"),
        "src/main.zig".to_owned(),
        "root.zig".to_owned(),
        "lib.zig".to_owned(),
        "main.zig".to_owned(),
    ]
}

#[inline]
pub fn parse_dependencies(text: &str) -> Result<BTreeMap<String, Dependency>, Error> {
    let mut deps = BTreeMap::new();
    for (name, entry) in zon::dependencies(text).map_err(|error| Error::new(error.to_string()))? {
        let url = match (entry.url, entry.path) {
            (Some(url), _) if !url.is_empty() => url,
            (None, Some(_)) => continue,
            _ => return Err(Error::new(format!("dependency {name} has no .url"))),
        };
        let url = archive_url(&url).ok_or_else(|| {
            Error::new(format!(
                "dependency {name} uses {url}; only https archive URLs and git+https URLs with a commit on {} are supported",
                GIT_HOSTS.map(|(host, _)| host).join(", ")
            ))
        })?;
        let hash = entry.hash.unwrap_or_default();
        if hash.is_empty() {
            return Err(Error::new(format!("dependency {name} has no .hash")));
        }
        let _unused1 = deps.insert(name.clone(), Dependency { hash, name, url });
    }
    Ok(deps)
}

fn archive_url(url: &str) -> Option<String> {
    if url.starts_with("https://") {
        return Some(url.to_owned());
    }
    let (repository, commit) = url.strip_prefix("git+https://")?.split_once('#')?;
    if commit.len() != 40 || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let location = repository
        .split_once('?')
        .map_or(repository, |(before, _)| before)
        .trim_end_matches('/');
    let (host, path) = location
        .strip_suffix(".git")
        .unwrap_or(location)
        .split_once('/')?;
    let (_, archive) = GIT_HOSTS.iter().find(|(known, _)| *known == host)?;
    Some(format!("https://{host}/{path}/{archive}/{commit}.tar.gz"))
}

fn has_extension(path: &str, extension: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|found| found == extension)
}

fn archive_kind(url: &str) -> Option<Kind> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    if path.ends_with(".tar.gz") || has_extension(path, "tgz") {
        Some(Kind::TarGz)
    } else if path.ends_with(".tar.xz") {
        Some(Kind::TarXz)
    } else if path.ends_with(".tar.zst") {
        Some(Kind::TarZst)
    } else if has_extension(path, "zip") {
        Some(Kind::Zip)
    } else {
        None
    }
}

fn read_members(bytes: &[u8], kind: Kind, wanted: &[String]) -> Result<Members, String> {
    let mut members = Members {
        files: BTreeMap::new(),
        names: BTreeSet::new(),
    };
    let cursor = Cursor::new(bytes);
    match kind {
        Kind::TarGz => dx_archive::visit(
            cursor,
            dx_archive::Format::TarGz,
            LIMITS,
            members.add(wanted),
        ),
        Kind::Zip => {
            dx_archive::visit(cursor, dx_archive::Format::Zip, LIMITS, members.add(wanted))
        }
        Kind::TarXz => dx_archive::visit_decoded_tar(
            XzReader::new_mem_limit(bytes, true, XZ_MEMORY_KIB),
            LIMITS,
            members.add(wanted),
        ),
        Kind::TarZst => {
            let decoder = StreamingDecoder::new(bytes).map_err(|error| error.to_string())?;
            dx_archive::visit_decoded_tar(decoder, LIMITS, members.add(wanted))
        }
    }
    .map_err(|error| error.to_string())?;
    Ok(members)
}

fn kept<'l>(old: &'l Lock, root: &BTreeMap<String, Dependency>) -> BTreeMap<String, &'l Package> {
    let mut kept: BTreeMap<String, &Package> = old
        .packages
        .iter()
        .filter(|package| package.extra.contains_key("zig_main"))
        .filter(|package| {
            locked_dependency(package).is_some_and(|locked| {
                root.get(&package.name)
                    .is_none_or(|dependency| *dependency == locked)
            })
        })
        .map(|package| (package.name.clone(), package))
        .collect();
    loop {
        let stale: Vec<String> = kept
            .iter()
            .filter(|(_, package)| package.deps.iter().any(|dep| !kept.contains_key(dep)))
            .map(|(name, _)| name.clone())
            .collect();
        if stale.is_empty() {
            return kept;
        }
        for name in stale {
            let _unused5 = kept.remove(&name);
        }
    }
}

fn locked_dependency(package: &Package) -> Option<Dependency> {
    let [archive] = package.archives.as_slice() else {
        return None;
    };
    let [url] = archive.urls.as_slice() else {
        return None;
    };
    Some(Dependency {
        hash: package.version.clone(),
        name: package.name.clone(),
        url: url.clone(),
    })
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("zig", Spec::from, args, |_, spec, http| {
        Box::new(Zig::new(spec, http))
    })
}
