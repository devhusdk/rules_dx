extern crate alloc;

mod libraries;
mod meta;
mod sexp;
mod state;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use std::env;
use std::fs;
use std::io::{self, Cursor, ErrorKind};
use std::path::{Path, PathBuf};

use bzip2::read::MultiBzDecoder;
use dx_archive::{EntryKind, Format, Limits};
use dx_atomic_fs::write_scratch;
use dx_lock::{
    Archive, Download, Error, Lock, Package, RESOLVER_TIMEOUT, Resolution, Resolver, Scratch, Spec,
    Upgrade,
};
use dx_lockfiles::opam::{self, Checksum, Dependency, LOCKED_SUFFIX, Source};
use dx_os_sys_core::fs::link_dir;
use dx_path::without_verbatim;
use libraries::{Contents, Files};
use state::State;
pub use state::shared_state;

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

const PLATFORM_VARIABLES: [&str; 5] = ["arch", "os", "os-distribution", "os-family", "os-version"];

const DUNE: &str = "opam_dune";

const LIBRARIES: &str = "opam_libraries";

const MANUAL: &str = "opam_manual";

const STUBS: &str = "opam_stubs";

const TOOLCHAIN: &str = "opam_toolchain";

pub struct Opam<'download> {
    compiler: String,
    download: &'download dyn Download,
    program: PathBuf,
    repository: PathBuf,
    state: Option<PathBuf>,
}

impl fmt::Debug for Opam<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opam")
            .field("compiler", &self.compiler)
            .field("program", &self.program)
            .field("repository", &self.repository)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

struct Entry {
    deps: BTreeSet<String>,
    optional: BTreeSet<String>,
    platform_deps: BTreeSet<String>,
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
            let is_other_platform = entry.platform_deps.contains(dep) && !entries.contains_key(dep);
            if is_other_platform || !self.seen.insert(dep.clone()) {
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

impl<'download> Opam<'download> {
    #[inline]
    #[must_use]
    pub const fn new(
        program: PathBuf,
        repository: PathBuf,
        compiler: String,
        download: &'download dyn Download,
    ) -> Self {
        Self {
            compiler,
            download,
            program,
            repository,
            state: None,
        }
    }

    #[inline]
    #[must_use]
    pub fn with_state(self, state: Option<PathBuf>) -> Self {
        Self { state, ..self }
    }

    fn snapshot(&self) -> Result<PathBuf, Error> {
        let failed =
            |error: io::Error| Error::new(format!("{}: {error}", self.repository.display()));
        let real = without_verbatim(&self.repository.canonicalize().map_err(failed)?);
        real.parent()
            .map(PathBuf::from)
            .ok_or_else(|| Error::new("the opam repository has no directory"))
    }

    fn write_root(snapshot: &Path, repositories: &Path, root: &Path) -> Result<(), Error> {
        let failed = |error: io::Error| Error::new(format!("{}: {error}", root.display()));
        fs::create_dir_all(repositories).map_err(failed)?;
        write_scratch(&root.join("config"), ROOT_CONFIG.as_bytes()).map_err(failed)?;
        write_scratch(
            &repositories.join("repos-config"),
            ROOT_REPOSITORIES.as_bytes(),
        )
        .map_err(failed)?;
        link_dir(snapshot, &repositories.join("default")).map_err(failed)
    }

    fn solve(
        &self,
        scratch: &Scratch,
        manifests: &[String],
        kept: &BTreeMap<String, String>,
    ) -> Result<(), Error> {
        let snapshot = self.snapshot()?;
        let mut versions = Vec::new();
        for (name, version) in kept {
            if !opam::is_toolchain(name) {
                let _known = Self::entry(&snapshot, name, version)?;
                versions.push(format!("{name}.{version}"));
            }
        }
        let root = scratch.home().join("opam");
        let repositories = root.join("repo");
        Self::write_root(&snapshot, &repositories, &root)?;
        let state = self
            .state
            .as_deref()
            .and_then(|shared| State::restore(shared, &self.program, &snapshot, &repositories));
        let run = |args: &[&str], files: &[String]| {
            let mut command = scratch.command(&self.program);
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
        if let Some(state) = state {
            state.keep(&repositories);
        }
        if !versions.is_empty() {
            run(&["install", "--fake"], &versions)?;
        }
        share_version(scratch, manifests)?;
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
        let named = |field: &str| -> Result<Vec<Dependency>, Error> {
            Ok(opam::dependencies(&text, field)
                .map_err(failed)?
                .into_iter()
                .filter(|dep| !dep.dev && !opam::is_toolchain(&dep.name) && dep.name != name)
                .collect())
        };
        let deps = named("depends")?;
        Ok(Entry {
            platform_deps: deps
                .iter()
                .filter(|dep| {
                    dep.filter
                        .split(' ')
                        .any(|word| PLATFORM_VARIABLES.contains(&word))
                })
                .map(|dep| dep.name.clone())
                .collect(),
            deps: deps.into_iter().map(|dep| dep.name).collect(),
            optional: named("depopts")?.into_iter().map(|dep| dep.name).collect(),
            source: opam::source(&text).map_err(failed)?,
        })
    }

    fn unsolved(
        &self,
        scratch: &Scratch,
        manifests: &[String],
        pins: &BTreeMap<String, String>,
    ) -> Result<Option<BTreeMap<String, String>>, Error> {
        if names(scratch, LOCKED_SUFFIX)?.is_empty() {
            return Ok(Some(BTreeMap::new()));
        }
        let own = own(manifests);
        let mut kept = pins.clone();
        let mut roots = BTreeSet::new();
        let mut is_missing = false;
        for name in manifests {
            let text = read(scratch, name)?;
            let failed = |error: dx_lockfiles::Error| Error::new(format!("{name} {error}"));
            for field in ["depends", "depopts"] {
                for dep in opam::dependencies(&text, field).map_err(failed)? {
                    if dep.tooling || own.contains(dep.name.as_str()) {
                        continue;
                    }
                    let condition = dep.condition.and_then(|range| text.get(range));
                    if let Some(version) = pins.get(&dep.name) {
                        if !opam::allows(condition.unwrap_or_default(), version).map_err(failed)? {
                            let _excluded = kept.remove(&dep.name);
                        }
                    } else if field == "depends" && !opam::is_toolchain(&dep.name) {
                        is_missing = true;
                    }
                    let _new = roots.insert(dep.name);
                }
            }
        }
        if !is_missing {
            for name in self.unneeded(roots, pins)? {
                let _unneeded = kept.remove(&name);
            }
        }
        Ok((is_missing || kept.len() < pins.len()).then_some(kept))
    }

    fn unneeded(
        &self,
        roots: BTreeSet<String>,
        pins: &BTreeMap<String, String>,
    ) -> Result<Vec<String>, Error> {
        let snapshot = self.snapshot()?;
        let mut open: Vec<String> = roots.into_iter().collect();
        let mut reached = BTreeSet::new();
        while let Some(name) = open.pop() {
            if let Some(version) = pins.get(&name)
                && !opam::is_toolchain(&name)
                && !reached.contains(&name)
            {
                let entry = Self::entry(&snapshot, &name, version)?;
                open.extend(entry.deps.into_iter().chain(entry.optional));
                let _new = reached.insert(name);
            }
        }
        let mut unneeded = Vec::new();
        for (name, version) in pins {
            if !opam::is_toolchain(name)
                && !reached.contains(name)
                && Self::entry(&snapshot, name, version)?.source.is_some()
            {
                unneeded.push(name.clone());
            }
        }
        Ok(unneeded)
    }

    fn read(&self, name: &str, version: &str, archive: &Archive) -> Result<Vec<u8>, Error> {
        let mut problems = Vec::new();
        for url in &archive.urls {
            match self.download.bytes(url) {
                Ok(bytes) if has_checksum(&bytes, archive) => return Ok(bytes),
                Ok(_) => problems.push(format!(
                    "\n{url}: the download does not have the checksum that the package names"
                )),
                Err(error) => problems.push(format!("\n{url}: {error}")),
            }
        }
        Err(Error::new(format!(
            "package {name} {version} has no archive to read:{}",
            problems.concat()
        )))
    }

    fn package(
        &self,
        name: &str,
        version: &str,
        source: &Source,
        old: Option<&Lock>,
    ) -> Result<Package, Error> {
        let mut archive = archive(source);
        let known = old
            .into_iter()
            .flat_map(|lock| &lock.packages)
            .find(|package| {
                package.name == name
                    && package.version == version
                    && package.archives.iter().any(|known| {
                        known.urls == archive.urls
                            && (archive.sha256.is_empty() || known.sha256 == archive.sha256)
                    })
            });
        if let Some(known) = known {
            let mut package = known.clone();
            let _unpinned = package.extra.remove(UNPINNED);
            return Ok(package);
        }
        let bytes = self.read(name, version, &archive)?;
        let contents = match Format::from_magic(&bytes) {
            Some(format) => {
                let files = files(&bytes, format)
                    .map_err(|error| Error::new(format!("package {name} {version}: {error}")))?;
                libraries::contents(name, &files)
            }
            None => libraries::default_contents(name),
        };
        archive.sha256 = dx_digest::sha256_hex(&bytes);
        archive.sha512 = String::new();
        Ok(Package {
            archives: vec![archive],
            extra: extra(name, &contents),
            name: name.to_owned(),
            provides: contents.modules.into_iter().collect(),
            version: version.to_owned(),
            ..Package::default()
        })
    }

    #[inline]
    pub fn packages(
        &self,
        pins: &BTreeMap<String, String>,
        old: Option<&Lock>,
    ) -> Result<Vec<Package>, Error> {
        let snapshot = self.snapshot()?;
        let mut entries = BTreeMap::new();
        let mut out = Vec::new();
        for (name, version) in pins {
            if opam::is_toolchain(name) {
                continue;
            }
            let mut entry = Self::entry(&snapshot, name, version)?;
            if let Some(source) = &entry.source {
                let package = self.package(name, version, source, old)?;
                if let Some(dune) = package.extra.get(DUNE).and_then(|text| text.as_str()) {
                    let (deps, optional) = libraries::required(dune)
                        .into_iter()
                        .partition(|dep| entry.deps.contains(dep));
                    entry.deps = deps;
                    entry.optional = optional;
                }
                out.push(package);
            }
            let _new = entries.insert(name.clone(), entry);
        }
        link_optional(&mut entries);
        for package in &mut out {
            let mut links = Links::default();
            if let Some(entry) = entries.get(&package.name) {
                links.follow(entry, &entries);
            }
            let _itself = links.pinned.remove(&package.name);
            package.deps = links.pinned.into_iter().collect();
            if !links.unpinned.is_empty() {
                let _previous = package
                    .extra
                    .insert(UNPINNED.to_owned(), serde_json::json!(links.unpinned));
            }
        }
        Ok(out)
    }
}

impl Resolver for Opam<'_> {
    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        _old: Option<&Lock>,
        known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let manifests = names(scratch, MANIFEST_SUFFIX)?;
        let mut pins = locked_pins(scratch, &manifests)?;
        if let Some(kept) = self.unsolved(scratch, &manifests, &pins)? {
            self.solve(scratch, &manifests, &kept)?;
            pins = locked_pins(scratch, &manifests)?;
        }
        Ok(Resolution {
            packages: self.packages(&pins, known)?,
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }

    #[inline]
    fn upgrade(&self, scratch: &Scratch, upgrade: &Upgrade<'_>) -> Result<(), Error> {
        let manifests = names(scratch, MANIFEST_SUFFIX)?;
        let mut kept = locked_pins(scratch, &manifests)?;
        kept.retain(|name, _| !upgrade.includes(name));
        self.solve(scratch, &manifests, &kept)
    }
}

fn read(scratch: &Scratch, name: &str) -> Result<String, Error> {
    fs::read_to_string(scratch.set().join(name))
        .map_err(|error| Error::new(format!("{name}: {error}")))
}

fn share_version(scratch: &Scratch, manifests: &[String]) -> Result<(), Error> {
    if manifests.len() < 2 {
        return Ok(());
    }
    let mut declared = None;
    let mut unversioned = Vec::new();
    for name in manifests {
        let text = read(scratch, name)?;
        let range = opam::field_range(&text, "version")
            .map_err(|error| Error::new(format!("{name} {error}")))?;
        match range.and_then(|found| text.get(found)) {
            Some(version) => {
                let _first = declared.get_or_insert_with(|| version.to_owned());
            }
            None => unversioned.push((name, text)),
        }
    }
    let version = declared.unwrap_or_else(|| "\"dev\"".to_owned());
    for (name, text) in unversioned {
        let versioned = format!("{text}\nversion: {version}\n");
        write_scratch(&scratch.set().join(name), versioned.as_bytes())
            .map_err(|error| Error::new(format!("{name}: {error}")))?;
    }
    Ok(())
}

fn own(manifests: &[String]) -> BTreeSet<&str> {
    manifests
        .iter()
        .filter_map(|name| name.strip_suffix(MANIFEST_SUFFIX))
        .collect()
}

fn locked_pins(scratch: &Scratch, manifests: &[String]) -> Result<BTreeMap<String, String>, Error> {
    let own = own(manifests);
    let mut pins = BTreeMap::new();
    for name in names(scratch, LOCKED_SUFFIX)? {
        let text = read(scratch, &name)?;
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
    Ok(pins)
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

fn has_checksum(bytes: &[u8], archive: &Archive) -> bool {
    if archive.sha256.is_empty() {
        dx_digest::sha512_hex(bytes) == archive.sha512
    } else {
        dx_digest::sha256_hex(bytes) == archive.sha256
    }
}

fn files(bytes: &[u8], format: Format) -> io::Result<Files> {
    let mut found = Files::new();
    let limits = Limits {
        max_entries: 1 << 16_i32,
        ..Limits::default()
    };
    let add = |entry: &dx_archive::Entry<'_>, body: &mut dyn io::Read| {
        let Some((_, name)) = entry.name.trim_start_matches("./").split_once('/') else {
            return Ok(());
        };
        if entry.kind != EntryKind::File {
            return Ok(());
        }
        let text = if libraries::is_wanted(name) {
            let mut text = Vec::new();
            let _read = body.read_to_end(&mut text)?;
            Some(String::from_utf8_lossy(&text).into_owned())
        } else {
            None
        };
        let _new = found.insert(name.to_owned(), text);
        Ok(())
    };
    match format {
        Format::Tar => dx_archive::visit_decoded_layer(bytes, limits, add),
        Format::TarBz2 => dx_archive::visit_decoded_layer(MultiBzDecoder::new(bytes), limits, add),
        Format::TarGz => dx_archive::visit_decoded_layer(
            dx_archive::gunzip(bytes, limits.max_total_bytes)?.as_slice(),
            limits,
            add,
        ),
        Format::Zip => dx_archive::visit_entries(Cursor::new(bytes), format, limits, add),
    }?;
    Ok(found)
}

fn extra(package: &str, contents: &Contents) -> BTreeMap<String, serde_json::Value> {
    let mut extra = BTreeMap::new();
    let mut add = |key: &str, is_default: bool, value: serde_json::Value| {
        if !is_default {
            let _new = extra.insert(key.to_owned(), value);
        }
    };
    add(MANUAL, !contents.is_unbuildable, serde_json::json!(true));
    add(
        LIBRARIES,
        contents.is_unbuildable || contents.libraries == [libraries::default_library(package)],
        serde_json::json!(contents.libraries),
    );
    add(
        STUBS,
        contents.stubs.is_empty(),
        serde_json::json!(contents.stubs),
    );
    add(
        TOOLCHAIN,
        contents.toolchain.is_empty(),
        serde_json::json!(contents.toolchain),
    );
    add(
        DUNE,
        contents.dune.is_none(),
        serde_json::json!(contents.dune),
    );
    extra
}

fn link_optional(entries: &mut BTreeMap<String, Entry>) {
    let wanted: Vec<(String, String)> = entries
        .iter()
        .flat_map(|(name, entry)| entry.optional.iter().map(|dep| (name.clone(), dep.clone())))
        .filter(|(_, dep)| entries.contains_key(dep))
        .collect();
    for (name, dep) in wanted {
        let mut reached = BTreeSet::new();
        let mut open = vec![dep.clone()];
        while let Some(next) = open.pop() {
            if let Some(entry) = entries.get(&next)
                && reached.insert(next)
            {
                open.extend(entry.deps.iter().cloned());
            }
        }
        if !reached.contains(&name)
            && let Some(entry) = entries.get_mut(&name)
        {
            let _new = entry.deps.insert(dep);
        }
    }
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "ocaml_lock",
        ["--opam", "--repository"],
        args,
        |[opam, repository], rest| {
            dx_lock::run_hub("opam", Spec::from, rest, |_, _, http| {
                Box::new(
                    Opam::new(opam, repository, env!("OCAML_VERSION").to_owned(), http)
                        .with_state(shared_state(&|name| env::var_os(name))),
                )
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use bzip2::Compression;
    use bzip2::write::BzEncoder;
    use dx_archive_testing::RawTar;
    use std::io::Write as _;

    use super::*;

    #[test]
    fn an_archive_with_a_file_name_that_windows_refuses_is_read() {
        let mut writer = RawTar::new();
        for name in ["top/fuzz/id:000000,src:000001", "top/aux.ml"] {
            writer.add_file(name, b"").expect("append");
        }
        let tar = writer.finish().expect("tar");
        let mut encoder = BzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&tar).expect("compress");
        for (format, bytes) in [
            (Format::TarBz2, encoder.finish().expect("tar.bz2")),
            (Format::TarGz, dx_archive::gzip(&tar).expect("tar.gz")),
            (Format::Tar, tar),
        ] {
            let found = files(&bytes, format).expect("files");
            assert_eq!(
                found.keys().collect::<Vec<_>>(),
                ["aux.ml", "fuzz/id:000000,src:000001"],
                "{format:?}"
            );
        }
    }
}
