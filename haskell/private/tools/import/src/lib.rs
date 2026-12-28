extern crate alloc;

mod folders;
mod layers;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::{self, Debug, Display, Formatter, Write as _};
use std::ffi::OsStr;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use dx_archive::{Format, Limits};
use dx_import::{Imported, Request, Unmoved};
use dx_lock::{Error, HttpFetch};
use dx_lockfiles::cabal;
use dx_lockfiles::stack::Origin;
use dx_version_order::Numbers;
use folders::{Folders, folder, is_within, joined, outside};
use layers::{Flags, Project, Source};

const FREEZE: &str = "cabal.project.freeze";
const STACK: &str = "stack.yaml";

pub type Download<'run> = &'run dyn Fn(&str) -> Result<Vec<u8>, Error>;

pub struct Tools<'run> {
    pub download: Download<'run>,
    pub ghc: &'run str,
    pub index_state: &'run str,
    pub stack: &'run Path,
}

impl Debug for Tools<'_> {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tools").finish_non_exhaustive()
    }
}

fn named<T, E: Display>(file: &str, result: Result<T, E>) -> Result<T, Error> {
    result.map_err(|error| Error::new(format!("{file}: {error}")))
}

#[derive(Default)]
struct Packages {
    folders: BTreeSet<String>,
    names: BTreeSet<String>,
    unmoved: Vec<Unmoved>,
    urls: BTreeSet<String>,
}

fn github(url: &str) -> Option<&str> {
    let repository = [
        "https://github.com/",
        "http://github.com/",
        "git://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
    ]
    .iter()
    .find_map(|start| url.strip_prefix(start))?;
    let trimmed = repository.trim_end_matches('/');
    Some(trimmed.strip_suffix(".git").unwrap_or(trimmed))
}

fn tarball(source: &Source) -> Option<String> {
    if source.subdirs {
        return None;
    }
    match &source.found.origin {
        Origin::Git(url) => {
            let commit = source.found.revision.as_deref()?;
            let repository = github(url)?;
            Some(format!(
                "https://github.com/{repository}/archive/{commit}.tar.gz"
            ))
        }
        Origin::Url(url) => {
            let packed = [".tar.gz", ".tgz"].iter().any(|end| url.ends_with(end));
            (packed && url.starts_with("https://")).then(|| url.clone())
        }
        Origin::File(_) => None,
    }
}

fn packed_name(url: &str, bytes: Vec<u8>) -> Result<Option<String>, Error> {
    let mut found = None;
    let visited = dx_archive::visit(
        Cursor::new(bytes),
        Format::TarGz,
        Limits::default(),
        |path, _, body| {
            if Path::new(path).extension() == Some(OsStr::new("cabal"))
                && path.split('/').count() == 2
            {
                let mut text = Vec::new();
                let _read = body.read_to_end(&mut text)?;
                found = Some(String::from_utf8_lossy(&text).into_owned());
            }
            Ok(())
        },
    );
    named(url, visited)?;
    found
        .map(|text| named(url, cabal::package(&text)).map(|package| package.name))
        .transpose()
}

impl Packages {
    fn project(&mut self, project: &Project) {
        for path in &project.folders {
            let dir = joined(&project.file, path);
            if dir.starts_with("..") || Path::new(path).is_absolute() {
                self.unmoved.push(outside(&project.file, path));
            } else {
                let _new = self.folders.insert(dir);
            }
        }
    }

    fn source(&mut self, root: &Path, source: &Source, tools: &Tools<'_>) -> Result<(), Error> {
        let written = source.found.origin.text();
        if matches!(source.found.origin, Origin::File(_)) {
            let dir = joined(&source.file, written);
            if dir.starts_with("..") || Path::new(written).is_absolute() {
                self.unmoved.push(Unmoved {
                    line: source.line,
                    ..outside(&source.file, written)
                });
                return Ok(());
            }
            if root.join(&dir).is_dir() {
                let _new = self.folders.insert(dir);
                return Ok(());
            }
        }
        if let Some(url) = tarball(source) {
            if self.urls.contains(&url) {
                return Ok(());
            }
            let bytes = named(&url, (tools.download)(&url))?;
            if let Some(name) = packed_name(&url, bytes)? {
                let _new = self.names.insert(name);
                let _added = self.urls.insert(url);
                return Ok(());
            }
        }
        self.unmoved.push(Unmoved {
            file: source.file.clone(),
            line: source.line,
            next: "add a release from Hackage, or the https address of a .tar.gz file with a .cabal file, to cabal.project"
                .to_owned(),
            what: format!("the package from {written}"),
        });
        Ok(())
    }

    fn stray(&mut self, file: &str, projects: &[Project]) {
        let dir = folder(file);
        if self.folders.contains(dir) {
            return;
        }
        let above = projects
            .iter()
            .find(|project| is_within(dir, folder(&project.file)));
        if let Some(project) = above {
            self.unmoved.push(Unmoved {
                file: file.to_owned(),
                line: None,
                next: "add its folder to packages in cabal.project if you build it".to_owned(),
                what: format!("the package, which {} does not list", project.file),
            });
        } else {
            let _new = self.folders.insert(dir.to_owned());
        }
    }
}

fn is_newer(version: &str, than: &str) -> bool {
    Numbers::parse(version, &['.']) > Numbers::parse(than, &['.'])
}

fn newest(projects: &[Project]) -> BTreeMap<String, String> {
    let mut pins: BTreeMap<String, String> = BTreeMap::new();
    for (name, version) in projects.iter().flat_map(|project| &project.pins) {
        if pins.get(name).is_none_or(|held| is_newer(version, held)) {
            drop(pins.insert(name.clone(), version.clone()));
        }
    }
    pins
}

fn older(project: &Project, pins: &BTreeMap<String, String>) -> Option<Unmoved> {
    let mut own = Vec::new();
    let mut others = 0usize;
    for (name, version) in &project.pins {
        if pins.get(name).is_none_or(|held| held == version) {
            continue;
        }
        if project.own.contains(name) {
            own.push(format!("{name} {version}"));
        } else {
            others = others.saturating_add(1);
        }
    }
    if others > 0 {
        own.push(format!("{others} versions of its snapshot"));
    }
    (!own.is_empty()).then(|| Unmoved {
        file: project.file.clone(),
        line: None,
        next: format!("check that this project works with the newer versions in {FREEZE}"),
        what: format!("{}, because another project has newer ones", own.join(", ")),
    })
}

fn merged_flags(projects: &[Project], unmoved: &mut Vec<Unmoved>) -> Flags {
    let mut merged = Flags::new();
    for project in projects {
        for (package, flags) in &project.flags {
            for (flag, on) in flags {
                let held = merged
                    .entry(package.clone())
                    .or_default()
                    .entry(flag.clone())
                    .or_insert(*on);
                if held != on {
                    unmoved.push(Unmoved {
                        file: project.file.clone(),
                        line: None,
                        next: "choose one value in cabal.project".to_owned(),
                        what: format!(
                            "the flag {flag} of {package}, which another project sets the other way"
                        ),
                    });
                }
            }
        }
    }
    merged
}

fn series(compiler: &str) -> Option<&str> {
    compiler.rsplit_once('.').map(|(series, _)| series)
}

fn flag_text(flags: &BTreeMap<String, bool>) -> String {
    let words: Vec<String> = flags
        .iter()
        .map(|(flag, on)| format!("{}{flag}", if *on { '+' } else { '-' }))
        .collect();
    words.join(" ")
}

fn freeze(
    projects: &[Project],
    pins: &BTreeMap<String, String>,
    local: &BTreeSet<String>,
    chosen: &Flags,
    keeps: bool,
) -> Option<String> {
    let mut wished = String::new();
    let mut lines = Vec::new();
    for (name, version) in pins.iter().filter(|(name, _)| !local.contains(*name)) {
        if keeps {
            lines.push(format!("any.{name} =={version}"));
        } else {
            let _wish = writeln!(wished, "preferences: {name} =={version}");
        }
        let from = projects
            .iter()
            .find(|project| project.pins.get(name) == Some(version));
        let mut flags = from
            .and_then(|project| project.snapshot_flags.get(name))
            .cloned()
            .unwrap_or_default();
        if let Some(own) = chosen.get(name) {
            flags.retain(|flag, _| !own.contains_key(flag));
        }
        if !flags.is_empty() {
            lines.push(format!("{name} {}", flag_text(&flags)));
        }
    }
    if !lines.is_empty() {
        let _held = writeln!(wished, "constraints: {}", lines.join(",\n             "));
    }
    (!wished.is_empty()).then_some(wished)
}

fn manifest(
    packages: &Packages,
    projects: &[Project],
    flags: &Flags,
    dev: bool,
    index_state: &str,
) -> Result<String, Error> {
    let mut text = "packages:\n".to_owned();
    for place in packages.folders.iter().chain(&packages.urls) {
        if place.contains(char::is_whitespace) {
            return Err(Error::new(format!(
                "{place}: cabal.project cannot name a folder with a space"
            )));
        }
        let _written = writeln!(text, "  {place}");
    }
    let _state = writeln!(text, "index-state: {index_state}");
    if dev {
        text.push_str("tests: True\nbenchmarks: True\n");
    }
    let free: BTreeSet<&str> = projects
        .iter()
        .flat_map(|project| &project.allow_newer)
        .map(String::as_str)
        .collect();
    if !free.is_empty() {
        let value = if free.contains("*") {
            "all".to_owned()
        } else {
            let each: Vec<String> = free.iter().map(|name| format!("{name}:*")).collect();
            each.join(", ")
        };
        let _bounds = writeln!(text, "allow-newer: {value}\nallow-older: {value}");
    }
    for (name, set) in flags {
        let _package = write!(text, "\npackage {name}\n  flags: {}\n", flag_text(set));
    }
    Ok(text)
}

#[inline]
pub fn import(tools: &Tools<'_>, request: &Request) -> Result<Imported, Error> {
    let root = request.root.as_path();
    let is_stack = |file: &&String| joined(file, STACK) == **file;
    let mut projects = Vec::new();
    for file in request.files.iter().filter(is_stack) {
        projects.push(layers::project(root, file, tools.download)?);
    }
    let mut packages = Packages::default();
    for project in &projects {
        packages.project(project);
        for source in &project.sources {
            packages.source(root, source, tools)?;
        }
    }
    for file in request.files.iter().filter(|file| !is_stack(file)) {
        packages.stray(file, &projects);
    }
    let folders = Folders::read(root, tools.stack, tools.ghc, &packages.folders)?;
    packages.names.extend(folders.names.iter().cloned());
    let mut unmoved = core::mem::take(&mut packages.unmoved);
    let pins = newest(&projects);
    let flags = merged_flags(&projects, &mut unmoved);
    let wanted = format!("ghc-{}", tools.ghc);
    let mut keeps = true;
    for project in &projects {
        unmoved.extend(older(project, &pins));
        unmoved.extend(project.unmoved.iter().cloned());
        if series(&project.compiler) != series(&wanted) {
            keeps = false;
            unmoved.push(Unmoved {
                file: project.file.clone(),
                line: project.compiler_line,
                next: "when a package does not compile, run `dx update --apply hackage`: it moves every package to its newest version".to_owned(),
                what: format!("the compiler {}, because rules_dx builds with {wanted}", project.compiler),
            });
        }
    }
    let mut extra = folders.written;
    if let Some(text) = freeze(&projects, &pins, &packages.names, &flags, keeps) {
        drop(extra.insert(FREEZE.to_owned(), text));
    }
    Ok(Imported {
        extra,
        manifest: manifest(&packages, &projects, &flags, folders.dev, tools.index_state)?,
        unmoved,
        ..Imported::default()
    })
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "haskell_import",
        ["--ghc-version", "--stack"],
        args,
        |[ghc_version, stack], rest| {
            dx_import::run_process("haskell_import", rest, |request| {
                let text = named("--ghc-version", fs::read_to_string(&ghc_version))?;
                let ghc = haskell_lock::locked_ghc(&text)
                    .ok_or_else(|| Error::new("the file of --ghc-version is malformed"))?;
                let http = HttpFetch::new();
                import(
                    &Tools {
                        download: &|url| dx_lock::Download::bytes(&http, url),
                        ghc: &ghc.version,
                        index_state: &chrono::Utc::now().format("%Y-%m-%dT00:00:00Z").to_string(),
                        stack: &stack,
                    },
                    request,
                )
            })
        },
    )
}
