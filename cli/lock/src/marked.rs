use std::path::{Path, PathBuf};

use crate::check::fresh;
use crate::{Args, Error, Outcome, Scratch, missing_hub, tool_paths};
use dx_atomic_fs::path_io::{if_exists, read_reason};
use dx_error::stdio;
use dx_families::Hub;
use std::fs;
use std::io;

pub const INPUTS_MARKER: &str = "# dx inputs sha256: ";

const UPGRADE_ALL: &str = "--upgrade-all";

#[must_use]
#[inline]
pub fn recorded(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|line| line.strip_prefix(INPUTS_MARKER))
}

fn without_marker(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| !line.starts_with(INPUTS_MARKER))
        .collect()
}

fn with_marker(text: &str, digest: &str) -> String {
    let unmarked = without_marker(text);
    let header: usize = unmarked
        .split_inclusive('\n')
        .take_while(|line| line.starts_with('#'))
        .map(str::len)
        .sum();
    let (comments, body) = unmarked.split_at(header);
    [comments, INPUTS_MARKER, digest, "\n", body].concat()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MarkedSet {
    pub check: bool,
    pub dir: PathBuf,
    pub ecosystem: String,
    pub lock: String,
    pub manifest: String,
    pub state: Option<String>,
    pub upgrade: Option<Vec<String>>,
}

impl MarkedSet {
    fn new(hub: &Hub, args: MarkedArgs) -> Self {
        Self {
            check: args.check,
            dir: args.dir,
            ecosystem: hub.ecosystem.clone(),
            lock: hub.lock.clone().unwrap_or_default(),
            manifest: hub.manifest.clone(),
            state: hub.state.clone(),
            upgrade: args.upgrade,
        }
    }

    fn is_fresh(&self) -> Result<bool, Error> {
        let mut inputs = vec![self.dir.join(&self.manifest)];
        if let Some(state) = self.state.as_ref().map(|name| self.dir.join(name))
            && read(&state)?.is_some()
        {
            inputs.push(state);
        }
        let lock = read(&self.dir.join(&self.lock))?;
        fresh(&self.ecosystem, lock.as_deref(), &inputs)
    }

    #[must_use]
    #[inline]
    pub fn marked(&self) -> &str {
        self.state.as_ref().unwrap_or(&self.lock)
    }

    #[inline]
    pub fn refresh<F>(&self, resolve: F) -> Result<Outcome, Error>
    where
        F: FnOnce(&Self, &Scratch) -> Result<(), Error>,
    {
        if self.upgrade.is_none() && self.is_fresh()? {
            return Ok(Outcome::Fresh);
        }
        if self.check {
            return Ok(Outcome::Stale);
        }
        let manifest = required(&self.dir.join(&self.manifest))?;
        let scratch = Scratch::new()?;
        let set = scratch.set();
        write_scratch(&set.join(&self.manifest), &manifest)?;
        let marked = self.dir.join(self.marked());
        if let Some(current) = read(&marked)? {
            let unmarked = without_marker(&text(&marked, current)?);
            write_scratch(&set.join(self.marked()), unmarked.as_bytes())?;
        }
        resolve(self, &scratch)?;
        if self.state.is_some() {
            write(
                &self.dir.join(&self.lock),
                &required(&set.join(&self.lock))?,
            )?;
        }
        let resolved_path = set.join(self.marked());
        let resolved = text(&resolved_path, required(&resolved_path)?)?;
        let digest = dx_digest::sha256_hex(&manifest);
        write(&marked, with_marker(&resolved, &digest).as_bytes())?;
        Ok(Outcome::Written)
    }
}

fn unreadable(path: &Path, error: &io::Error) -> Error {
    Error::new(format!("{}: {}", path.display(), read_reason(path, error)))
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, Error> {
    if_exists(fs::read(path)).map_err(|error| unreadable(path, &error))
}

fn required(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|error| unreadable(path, &error))
}

fn text(path: &Path, bytes: Vec<u8>) -> Result<String, Error> {
    String::from_utf8(bytes)
        .map_err(|_bytes| Error::new(format!("{} is not UTF-8", path.display())))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    dx_atomic_fs::write_atomic(path, bytes)
        .map_err(|error| Error::new(format!("{}: {error}", path.display())))
}

fn write_scratch(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    dx_atomic_fs::write_scratch(path, bytes)
        .map_err(|error| Error::new(format!("{}: {error}", path.display())))
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MarkedArgs {
    check: bool,
    dir: PathBuf,
    upgrade: Option<Vec<String>>,
}

impl MarkedArgs {
    fn parse(args: Vec<String>) -> Result<Self, Error> {
        let all = args.iter().any(|arg| arg == UPGRADE_ALL);
        let Args {
            check,
            dir,
            upgrade: names,
        } = Args::parse(args.into_iter().filter(|arg| arg != UPGRADE_ALL))?;
        let upgrade = match (all, names.is_empty()) {
            (true, false) => {
                return Err(Error::new("--upgrade-all and --upgrade cannot be combined"));
            }
            (false, true) => None,
            (true, true) | (false, false) => Some(names),
        };
        if check && upgrade.is_some() {
            return Err(Error::new("--check and --upgrade cannot be combined"));
        }
        Ok(Self {
            check,
            dir,
            upgrade,
        })
    }
}

#[inline]
pub fn run_marked<const N: usize, F>(
    name: &str,
    ecosystem: &str,
    flags: [&str; N],
    argv: &[String],
    resolve: F,
) -> i32
where
    F: FnOnce(&[PathBuf; N], &MarkedSet, &Scratch) -> Result<(), Error>,
{
    let split = tool_paths(argv, flags)
        .and_then(|(tools, rest)| MarkedArgs::parse(rest).map(|wanted| (tools, wanted)));
    let (tools, wanted) = match split {
        Ok(pair) => pair,
        Err(error) => {
            stdio::eprint_line(format_args!("{name}: {error}"));
            return 2;
        }
    };
    let Some(hub) = dx_families::hub(ecosystem) else {
        return missing_hub(ecosystem);
    };
    let set = MarkedSet::new(hub, wanted);
    match set.refresh(|request, scratch| resolve(&tools, request, scratch)) {
        Ok(Outcome::Fresh | Outcome::Written) => 0,
        Ok(Outcome::Stale) => {
            stdio::eprint_line(format_args!(
                "{} is stale; run dx generate --apply",
                set.lock
            ));
            1
        }
        Err(error) => {
            stdio::eprint_line(format_args!("{}: {error}", set.lock));
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::cli::strings;

    #[test]
    fn the_marker_follows_the_header_and_is_never_repeated() {
        for (text, want) in [
            (
                "# a\n# b\n\nx\n",
                "# a\n# b\n# dx inputs sha256: new\n\nx\n",
            ),
            ("x\n", "# dx inputs sha256: new\nx\n"),
            ("# a\n", "# a\n# dx inputs sha256: new\n"),
            (
                "# a\n# dx inputs sha256: old\nx\n",
                "# a\n# dx inputs sha256: new\nx\n",
            ),
        ] {
            let marked = with_marker(text, "new");
            assert_eq!(marked, want);
            assert_eq!(recorded(&marked), Some("new"));
        }
        assert_eq!(recorded("x\n"), None);
    }

    #[test]
    fn upgrades_name_packages_or_all_and_never_mix_with_a_check() {
        let dir = if cfg!(windows) {
            "--dir=C:\\set"
        } else {
            "--dir=/set"
        };
        let parse = |tail: &[&str]| {
            let mut args = strings(&[dir]);
            args.extend(strings(tail));
            MarkedArgs::parse(args).map_err(|error| error.to_string())
        };
        for (tail, want) in [
            (&[][..], Ok(None)),
            (&["--upgrade-all"], Ok(Some(Vec::new()))),
            (
                &["--upgrade", "http", "--upgrade=path"],
                Ok(Some(strings(&["http", "path"]))),
            ),
            (
                &["--upgrade-all", "--upgrade", "http"],
                Err("--upgrade-all and --upgrade cannot be combined".to_owned()),
            ),
            (
                &["--check", "--upgrade", "http"],
                Err("--check and --upgrade cannot be combined".to_owned()),
            ),
            (
                &["--check", "--upgrade-all"],
                Err("--check and --upgrade cannot be combined".to_owned()),
            ),
        ] {
            assert_eq!(parse(tail).map(|args| args.upgrade), want, "{tail:?}");
        }
    }
}
