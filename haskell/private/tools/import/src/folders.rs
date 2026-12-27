use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use std::fs;
use std::path::Path;

use dx_atomic_fs::write_scratch;
use dx_import::Unmoved;
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
use dx_lockfiles::cabal;

use crate::named;

const HPACK: &str = "package.yaml";
const SKIPPED: &[&str] = &[".stack-work", "dist-newstyle", "node_modules"];

#[derive(Default)]
pub(crate) struct Folders {
    pub dev: bool,
    pub names: BTreeSet<String>,
    pub written: BTreeMap<String, String>,
}

pub(crate) fn folder(file: &str) -> &str {
    file.rsplit_once('/').map_or(".", |(dir, _)| dir)
}

pub(crate) fn joined(from: &str, path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in folder(from).split('/').chain(path.split(['/', '\\'])) {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => drop(parts.pop()),
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return ".".to_owned();
    }
    parts.join("/")
}

pub(crate) fn is_within(path: &str, dir: &str) -> bool {
    dir == "."
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn cabal_file(dir: &Path) -> Result<Option<String>, Error> {
    let label = dir.display().to_string();
    let mut names = Vec::new();
    for entry in named(&label, fs::read_dir(dir))? {
        let name = named(&label, entry)?.file_name();
        names.extend(
            name.to_str()
                .filter(|name| {
                    name.strip_suffix(".cabal")
                        .is_some_and(|stem| !stem.is_empty())
                })
                .map(str::to_owned),
        );
    }
    names.sort();
    Ok(names.into_iter().next())
}

fn generate(root: &Path, stack: &Path, ghc: &str, dirs: &[&str]) -> Result<Scratch, Error> {
    let scratch = Scratch::new()?;
    let set = scratch.set();
    let paths = dx_tree_digest::walk(root, false, SKIPPED)
        .map_err(|error| Error::new(error.to_string()))?;
    for path in paths {
        let is_yaml = Path::new(&path)
            .extension()
            .is_some_and(|kind| kind == "yaml" || kind == "yml");
        if !is_yaml && !dirs.iter().any(|dir| is_within(&path, dir)) {
            continue;
        }
        let to = set.join(&path);
        named(&path, to.parent().map_or(Ok(()), fs::create_dir_all))?;
        let _size = named(&path, fs::copy(root.join(&path), &to))?;
    }
    let config = scratch.tmp().join("stack.yaml");
    let project = set.join("stack.yaml");
    let mut text = format!("snapshot: ghc-{ghc}\npackages:\n");
    for dir in dirs {
        let _listed = writeln!(text, "- {dir:?}");
    }
    named("stack.yaml", write_scratch(&project, text.as_bytes()))?;
    named("config.yaml", write_scratch(&config, b"{}\n"))?;
    let mut command = scratch.command(stack);
    let _configured = command
        .env("STACK_ROOT", scratch.home().join("stack"))
        .env("STACK_CONFIG", &config)
        .args(["--no-install-ghc", "ide", "packages", "--stack-yaml"])
        .arg(&project);
    drop(Scratch::run(&mut command, RESOLVER_TIMEOUT)?);
    Ok(scratch)
}

fn without_header(text: &str) -> String {
    let unix = text.replace("\r\n", "\n");
    let parts: Vec<&str> = unix
        .split("\n\n")
        .filter(|part| !part.starts_with("--"))
        .collect();
    parts.join("\n\n")
}

impl Folders {
    fn add(&mut self, file: &str, text: &str) -> Result<(), Error> {
        let package = named(file, cabal::package(text))?;
        if package.name.is_empty() {
            return Err(Error::new(format!("{file}: it has no name")));
        }
        self.dev |= package.depends.iter().any(|depend| depend.dev);
        let _new = self.names.insert(package.name);
        Ok(())
    }

    pub(crate) fn read(
        root: &Path,
        stack: &Path,
        ghc: &str,
        dirs: &BTreeSet<String>,
    ) -> Result<Self, Error> {
        let mut folders = Self::default();
        let mut missing = Vec::new();
        for dir in dirs {
            if let Some(name) = cabal_file(&root.join(dir))? {
                let file = joined(&format!("{dir}/{name}"), &name);
                let text = named(&file, fs::read_to_string(root.join(&file)))?;
                folders.add(&file, &text)?;
            } else if root.join(dir).join(HPACK).is_file() {
                missing.push(dir.as_str());
            } else {
                return Err(Error::new(format!(
                    "{dir}: it has no .cabal or {HPACK} file"
                )));
            }
        }
        if missing.is_empty() {
            return Ok(folders);
        }
        let scratch = generate(root, stack, ghc, &missing)?;
        for dir in missing {
            let made = scratch.set().join(dir);
            let name = cabal_file(&made)?
                .ok_or_else(|| Error::new(format!("{dir}: Stack wrote no .cabal file")))?;
            let file = joined(&format!("{dir}/{name}"), &name);
            let text = without_header(&named(&file, fs::read_to_string(made.join(&name)))?);
            folders.add(&file, &text)?;
            drop(folders.written.insert(file, text));
        }
        Ok(folders)
    }
}

pub(crate) fn outside(file: &str, what: &str) -> Unmoved {
    Unmoved {
        file: file.to_owned(),
        line: None,
        next: "move it into the repository, then add its folder to packages in cabal.project"
            .to_owned(),
        what: format!("the package in {what}, which is outside the repository"),
    }
}
