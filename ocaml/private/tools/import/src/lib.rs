extern crate alloc;

mod csexp;

use alloc::collections::BTreeMap;
use core::fmt::Display;
use std::fs;
use std::path::Path;

use dx_import::{Imported, Request, Unmoved};
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};

// Why: without a version dune format-dune-file starts its build scheduler, which can hang on Windows.
const SYNTAX: &str = "--dune-version=3.0";
const GENERATE: &str = "(generate_opam_files)";
const LOCK: &str = "dune.lock";
const PROJECT: &str = "dune-project";
const TEMPLATE_SUFFIX: &str = ".opam.template";

struct Project<'run> {
    dune: &'run Path,
    file: &'run str,
    folder: &'run str,
    root: &'run Path,
}

fn is_ignored(file: &str) -> bool {
    file.split('/').any(|part| part.starts_with('_'))
}

fn one_line(stanza: &str) -> String {
    stanza.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn stanzas<'text>(text: &'text str, name: &str) -> Vec<&'text str> {
    text.split("\n\n")
        .map(str::trim)
        .filter(|stanza| {
            stanza
                .strip_prefix('(')
                .and_then(|rest| rest.strip_prefix(name))
                .is_some_and(|rest| {
                    rest.starts_with(|next: char| next == ')' || next.is_whitespace())
                })
        })
        .collect()
}

impl Project<'_> {
    fn failed<E: Display>(&self, error: E) -> Error {
        Error::new(format!("{}: {error}", self.file))
    }

    fn dune(&self, scratch: &Scratch, args: &[&str]) -> Result<String, Error> {
        let stdout = Scratch::run(scratch.command(self.dune).args(args), RESOLVER_TIMEOUT)
            .map_err(|error| self.failed(error))?;
        String::from_utf8(stdout)
            .map(|text| text.replace("\r\n", "\n"))
            .map_err(|error| self.failed(error))
    }

    fn templates(&self, scratch: &Scratch) -> Result<(), Error> {
        let folder = self.root.join(self.folder);
        for listed in fs::read_dir(&folder).map_err(|error| self.failed(error))? {
            let name = listed.map_err(|error| self.failed(error))?.file_name();
            if name.to_string_lossy().ends_with(TEMPLATE_SUFFIX) {
                let _size = fs::copy(folder.join(&name), scratch.set().join(&name))
                    .map_err(|error| self.failed(error))?;
            }
        }
        Ok(())
    }

    fn note(&self, what: String, next: &str) -> Unmoved {
        Unmoved {
            file: self.file.to_owned(),
            line: None,
            next: next.to_owned(),
            what,
        }
    }

    fn import(&self, imported: &mut Imported) -> Result<(), Error> {
        let scratch = Scratch::new()?;
        let project = scratch.set().join(PROJECT);
        let _size =
            fs::copy(self.root.join(self.file), &project).map_err(|error| self.failed(error))?;
        let text = self.dune(&scratch, &["format-dune-file", SYNTAX, PROJECT])?;
        if stanzas(&text, "package").is_empty() {
            return Ok(());
        }
        self.templates(&scratch)?;
        let mut generating = text.clone();
        let generates = match stanzas(&text, "generate_opam_files").first() {
            Some(stanza) if stanza.contains("false") => {
                generating = text.replacen(stanza, GENERATE, 1);
                false
            }
            Some(_) => true,
            None => {
                generating.push('\n');
                generating.push_str(GENERATE);
                generating.push('\n');
                false
            }
        };
        dx_atomic_fs::write_scratch(&project, generating.as_bytes())
            .map_err(|error| self.failed(error))?;
        let described = self.dune(
            &scratch,
            &["describe", "opam-files", "--format=csexp", "--root", "."],
        )?;
        let files = csexp::pairs(&described)
            .ok_or_else(|| self.failed("dune printed a list of opam files that dx cannot read"))?;
        let written: BTreeMap<String, String> = files
            .into_iter()
            .map(|(name, content)| (format!("{}{name}", self.folder), content.to_owned()))
            .filter(|(path, _)| !self.root.join(path).exists())
            .collect();
        if written.is_empty() {
            return Ok(());
        }
        for pin in stanzas(&text, "pin") {
            imported.unmoved.push(self.note(
                one_line(pin),
                "the lock takes this package from the opam repository; ask for a released version in depends",
            ));
        }
        if self.root.join(self.folder).join(LOCK).exists() {
            imported.unmoved.push(self.note(
                format!("the versions in {}{LOCK}", self.folder),
                "dx picks new versions; put the ones you need in depends",
            ));
        }
        if !generates {
            imported.unmoved.push(self.note(
                "the packages stay listed here too".to_owned(),
                "add (generate_opam_files) so that dune keeps the .opam files up to date",
            ));
        }
        if !self.folder.is_empty() {
            imported.unmoved.push(self.note(
                format!("the lock for {}", written.keys().cloned().collect::<Vec<_>>().join(", ")),
                "declare it with opam.lock in MODULE.bazel; dx generate --apply writes only the first lock at the root",
            ));
        }
        imported.extra.extend(written);
        Ok(())
    }
}

#[inline]
pub fn import(dune: &Path, request: &Request) -> Result<Imported, Error> {
    let mut imported = Imported::default();
    for file in request.files.iter().filter(|file| !is_ignored(file)) {
        Project {
            dune,
            file,
            folder: file.strip_suffix(PROJECT).unwrap_or_default(),
            root: &request.root,
        }
        .import(&mut imported)?;
    }
    Ok(imported)
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("ocaml_import", ["--dune"], args, |[dune], rest| {
        dx_import::run_process("ocaml_import", rest, |request| import(&dune, request))
    })
}
