mod build_script;
mod manifest;
mod package_hash;

use dx_archive::{Entry, EntryKind, Format, Limits};
use dx_lock::{Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_lockfiles::zon;
use dx_portable_name::member_name_error;
use lzma_rust2::XzReader;
use manifest::Manifest;
use package_hash::{Contents, PackageHash, Root};
use ruzstd::decoding::StreamingDecoder;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::fs;
use std::io;
use std::io::Cursor;
use std::io::{Read, Write as _};
use std::path::Path;

const GIT_HOSTS: [(&str, &str); 4] = [
    ("github.com", "archive"),
    ("gitlab.com", "-/archive"),
    ("codeberg.org", "archive"),
    ("git.sr.ht", "archive"),
];

const IMPORT: &str = "zig_import";
const BUILD_OPTIONS: &str = "zig_build_options";
const BUILD_SCRIPT: &str = "build.zig";

const MEMBER_LIMIT: u64 = 8 << 20i32;

const LIMITS: Limits = Limits {
    max_entries: 1 << 16i32,
    max_entry_bytes: MEMBER_LIMIT,
    max_total_bytes: 64 << 20i32,
};

const XZ_MEMORY_KIB: u32 = 128 << 10i32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    pub git: bool,
    pub hash: String,
    pub name: String,
    pub url: String,
}

impl Dependency {
    fn key(&self) -> Key {
        (self.name.clone(), self.hash.clone())
    }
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
    build_options: BTreeMap<String, Vec<String>>,
    main: Option<String>,
    nested: Vec<Dependency>,
    sha256: String,
    strip_prefix: String,
}

type Key = (String, String);

impl<'a> Zig<'a> {
    fn check_hash(
        &self,
        dependency: &Dependency,
        bytes: &[u8],
        kind: Kind,
        members: &Members,
    ) -> Result<(), String> {
        let declared = &dependency.hash;
        let root = members.root.dir();
        let zon = members.files.get(&below(root, &self.manifest));
        let manifest = zon.map_or_else(
            || Ok(Manifest::naked()),
            |zon| {
                Manifest::parse(&String::from_utf8_lossy(zon))
                    .map_err(|error| format!("{}: {error}", self.manifest))
            },
        )?;
        let found = package_hash(bytes, kind, root, &manifest)?;
        if *declared == found.text {
            return Ok(());
        }
        if declared.is_empty() {
            let doubt = if dependency.git {
                "; this is the hash of the archive, and `zig fetch` prints the one of the Git checkout if they differ"
            } else {
                ""
            };
            return Err(format!(
                "no .hash; expected .hash = \"{}\",{doubt}",
                found.text
            ));
        }
        let naked = Manifest::naked();
        if !root.is_empty()
            && declared.starts_with(&naked.prefix())
            && *declared == package_hash(bytes, kind, "", &naked)?.text
        {
            return Ok(());
        }
        if dependency.git && (zon.is_none() || declared.starts_with(&found.identity)) {
            writeln!(
                io::stderr().lock(),
                "dependency {}: {} declares {declared} but the archive has {}; a repository can leave files out of its archives, so run `zig fetch` to check the hash",
                dependency.name,
                self.manifest,
                found.text
            )
            .unwrap_or_default();
            return Ok(());
        }
        Err(format!(
            "hash mismatch: {} declares {declared} but the fetched package has {}",
            self.manifest, found.text
        ))
    }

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
            .chain([self.manifest.clone(), BUILD_SCRIPT.to_owned()])
            .collect::<Vec<_>>();
        let members = read_members(&bytes, kind, &wanted)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        self.check_hash(dependency, &bytes, kind, &members)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let strip_prefix = dx_archive::top_dir(&members.names)
            .unwrap_or_default()
            .to_owned();
        let path = |file: &str| below(&strip_prefix, file);
        let main = main_candidates(name)
            .into_iter()
            .find(|candidate| members.names.contains(&path(candidate)));
        let options = main
            .as_ref()
            .zip(members.files.get(&path(BUILD_SCRIPT)))
            .map(|(main, script)| build_script::read(&String::from_utf8_lossy(script), main))
            .unwrap_or_default();
        for option in &options.unread {
            writeln!(
                io::stderr().lock(),
                "dependency {name}: {BUILD_SCRIPT} gives option {option} no constant value, so the package is built without it"
            )
            .unwrap_or_default();
        }
        let nested = match members.files.get(&path(&self.manifest)) {
            Some(zon) if main.is_some() => parse_dependencies(&String::from_utf8_lossy(zon))
                .map_err(|error| failed(format!("{}: {error}", self.manifest)))?
                .into_values()
                .collect(),
            _ => Vec::new(),
        };
        Ok(Described {
            build_options: options.declarations,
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

#[derive(Default)]
struct Members {
    files: BTreeMap<String, Vec<u8>>,
    names: BTreeSet<String>,
    root: Root,
}

impl Members {
    fn add(&mut self, wanted: &[String], entry: &Entry<'_>, body: &mut dyn Read) -> io::Result<()> {
        self.root.add(entry);
        if entry.kind != EntryKind::File {
            return Ok(());
        }
        let name = entry.name;
        let is_wanted = wanted
            .iter()
            .any(|file| name == file || name.split_once('/').is_some_and(|(_, rest)| rest == file));
        if is_wanted {
            let mut bytes = Vec::new();
            let _unused2 = body.read_to_end(&mut bytes)?;
            let _unused3 = self.files.insert(name.to_owned(), bytes);
        }
        let _unused4 = self.names.insert(name.to_owned());
        Ok(())
    }
}

impl Resolver for Zig<'_> {
    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        _known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let text = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let root = parse_dependencies(&text)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let kept = old.map(|lock| kept(lock, &root)).unwrap_or_default();
        let mut pending: VecDeque<(Dependency, bool)> = root
            .into_values()
            .map(|dependency| (dependency, true))
            .collect();
        let mut seen = BTreeSet::new();
        let mut imports = BTreeSet::new();
        let mut names: BTreeMap<Key, String> = BTreeMap::new();
        let mut found: Vec<(Package, Vec<Key>)> = Vec::new();
        while let Some((dependency, of_root)) = pending.pop_front() {
            let key = dependency.key();
            if !seen.insert(key.clone()) {
                continue;
            }
            let locked = kept.values().find(|package| {
                import_name(package) == dependency.name && package.version == dependency.hash
            });
            let (mut package, nested) = if let Some(package) = locked {
                let mut nested: Vec<Dependency> = package
                    .deps
                    .iter()
                    .filter_map(|dep| locked_dependency(kept.get(dep)?))
                    .collect();
                nested.sort_by(|left, right| left.name.cmp(&right.name));
                ((*package).clone(), nested)
            } else {
                let described = self.describe(&dependency)?;
                let Some(main) = described.main else {
                    if of_root {
                        return Err(Error::new(format!(
                            "dependency {}: no root source file; expected one of {}",
                            dependency.name,
                            main_candidates(&dependency.name).join(", ")
                        )));
                    }
                    continue;
                };
                let mut package = Package {
                    archives: vec![Archive {
                        kind: String::new(),
                        platform: String::new(),
                        sha256: described.sha256,
                        sha512: String::new(),
                        strip_prefix: described.strip_prefix,
                        urls: vec![dependency.url.clone()],
                    }],
                    extra: BTreeMap::from([("zig_main".to_owned(), json!(main))]),
                    version: dependency.hash.clone(),
                    ..Package::default()
                };
                if !described.build_options.is_empty() {
                    let _unused6 = package
                        .extra
                        .insert(BUILD_OPTIONS.to_owned(), json!(described.build_options));
                }
                (package, described.nested)
            };
            let first = imports.insert(dependency.name.clone());
            package.name = lock_name(&dependency.name, &dependency.hash, first);
            if first {
                package.provides = vec![dependency.name];
                let _unused7 = package.extra.remove(IMPORT);
            } else {
                package.provides = Vec::new();
                let _unused8 = package
                    .extra
                    .insert(IMPORT.to_owned(), json!(dependency.name));
            }
            let _unused9 = names.insert(key, package.name.clone());
            found.push((package, nested.iter().map(Dependency::key).collect()));
            pending.extend(nested.into_iter().map(|child| (child, false)));
        }
        let packages = found
            .into_iter()
            .map(|(package, deps)| Package {
                deps: deps
                    .iter()
                    .filter_map(|dep| names.get(dep).cloned())
                    .collect(),
                ..package
            })
            .collect();
        Ok(Resolution { packages })
    }
}

fn lock_name(import: &str, hash: &str, first: bool) -> String {
    if first {
        return import.to_owned();
    }
    let digest = dx_digest::sha256_hex(hash.as_bytes());
    format!("{import}_{}", digest.get(..8).unwrap_or(&digest))
}

fn import_name(package: &Package) -> &str {
    package
        .extra
        .get(IMPORT)
        .and_then(Value::as_str)
        .unwrap_or(&package.name)
}

#[must_use]
#[inline]
pub fn main_candidates(name: &str) -> Vec<String> {
    let mut candidates = vec![
        format!("src/{name}.zig"),
        "src/root.zig".to_owned(),
        "src/lib.zig".to_owned(),
        format!("{name}.zig"),
        "src/main.zig".to_owned(),
        "root.zig".to_owned(),
        "lib.zig".to_owned(),
        "main.zig".to_owned(),
    ];
    if name.contains('_') {
        let dashed = name.replace('_', "-");
        candidates.extend([format!("src/{dashed}.zig"), format!("{dashed}.zig")]);
    }
    candidates
}

#[inline]
pub fn parse_dependencies(text: &str) -> Result<BTreeMap<String, Dependency>, Error> {
    let mut deps = BTreeMap::new();
    for (name, entry) in zon::dependencies(text).map_err(|error| Error::new(error.to_string()))? {
        let declared = match (entry.url, entry.path) {
            (Some(url), _) if !url.is_empty() => url,
            (None, Some(_)) => continue,
            _ => return Err(Error::new(format!("dependency {name} has no .url"))),
        };
        let url = archive_url(&declared).ok_or_else(|| {
            Error::new(format!(
                "dependency {name} uses {declared}; only https archive URLs and git+https URLs with a commit on {} are supported",
                GIT_HOSTS.map(|(host, _)| host).join(", ")
            ))
        })?;
        let dependency = Dependency {
            git: declared.starts_with("git+"),
            hash: entry.hash.unwrap_or_default(),
            name: name.clone(),
            url,
        };
        let _unused1 = deps.insert(name, dependency);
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

fn below(dir: &str, file: &str) -> String {
    if dir.is_empty() {
        file.to_owned()
    } else {
        format!("{dir}/{file}")
    }
}

fn read_members(bytes: &[u8], kind: Kind, wanted: &[String]) -> Result<Members, String> {
    let mut members = Members::default();
    visit(bytes, kind, LIMITS, |entry, body| {
        members.add(wanted, entry, body)
    })?;
    Ok(members)
}

fn package_hash(
    bytes: &[u8],
    kind: Kind,
    root: &str,
    manifest: &Manifest,
) -> Result<PackageHash, String> {
    let limits = Limits {
        max_entries: LIMITS.max_entries,
        ..Limits::default()
    };
    let mut contents = Contents::new(root, &manifest.paths);
    visit(bytes, kind, limits, |entry, body| contents.add(entry, body))?;
    contents.hash(manifest).map_err(|error| error.to_string())
}

fn visit(
    bytes: &[u8],
    kind: Kind,
    limits: Limits,
    mut callback: impl FnMut(&Entry<'_>, &mut dyn Read) -> io::Result<()>,
) -> Result<(), String> {
    let cursor = Cursor::new(bytes);
    let portable = |entry: &Entry<'_>, body: &mut dyn Read| match member_name_error(entry.name) {
        Some(reason) => Err(io::Error::new(io::ErrorKind::InvalidData, reason)),
        None => callback(entry, body),
    };
    match kind {
        Kind::TarGz => dx_archive::visit_entries(cursor, Format::TarGz, limits, callback),
        Kind::Zip => dx_archive::visit_entries(cursor, Format::Zip, limits, callback),
        Kind::TarXz => dx_archive::visit_decoded_layer(
            XzReader::new_mem_limit(bytes, true, XZ_MEMORY_KIB),
            limits,
            portable,
        ),
        Kind::TarZst => {
            let decoder = StreamingDecoder::new(bytes).map_err(|error| error.to_string())?;
            dx_archive::visit_decoded_layer(decoder, limits, portable)
        }
    }
    .map_err(|error| error.to_string())
}

fn kept<'l>(old: &'l Lock, root: &BTreeMap<String, Dependency>) -> BTreeMap<String, &'l Package> {
    let mut kept: BTreeMap<String, &Package> = old
        .packages
        .iter()
        .filter(|package| package.extra.contains_key("zig_main"))
        .filter(|package| {
            locked_dependency(package).is_some_and(|locked| {
                root.get(&locked.name).is_none_or(|dependency| {
                    dependency.hash != locked.hash || dependency.url == locked.url
                })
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
        git: false,
        hash: package.version.clone(),
        name: import_name(package).to_owned(),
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
