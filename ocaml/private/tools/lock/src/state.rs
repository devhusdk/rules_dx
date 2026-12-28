use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use dx_atomic_fs::write_scratch;
use dx_digest::{Fields, RawDigest};

const VERSION_LEN: usize = 8;

const REPOSITORY_PARTS: [&str; 2] = ["repo", "packages"];

#[inline]
#[must_use]
pub fn shared_state(env_get: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| env_get(name).filter(|value| !value.is_empty());
    let cache = set("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.has_root())
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .or_else(|| set("LOCALAPPDATA").map(PathBuf::from))?;
    Some(cache.join("dx/update/opam/state.cache"))
}

pub(crate) struct State<'shared> {
    is_reused: bool,
    key: RawDigest,
    shared: &'shared Path,
}

impl<'shared> State<'shared> {
    pub(crate) fn restore(
        shared: &'shared Path,
        program: &Path,
        snapshot: &Path,
        repositories: &Path,
    ) -> Option<Self> {
        let key = key(program, snapshot)
            .map_err(|error| warn("cannot check", shared, &error))
            .ok()?;
        let is_reused = reuse(shared, &key, repositories).unwrap_or_else(|error| {
            if error.kind() != ErrorKind::NotFound {
                warn("cannot read", shared, &error);
            }
            false
        });
        Some(Self {
            is_reused,
            key,
            shared,
        })
    }

    pub(crate) fn keep(&self, repositories: &Path) {
        if self.is_reused {
            return;
        }
        dx_atomic_fs::remove_stale_staging(self.shared);
        if let Err(error) = replace(self.shared, &self.key, repositories) {
            warn("cannot keep", self.shared, &error);
        }
    }
}

fn reuse(shared: &Path, key: &RawDigest, repositories: &Path) -> io::Result<bool> {
    let held = fs::read(shared)?;
    let Some((sealed, state)) = held.split_first_chunk() else {
        return Ok(false);
    };
    if *sealed != seal(key, state) {
        return Ok(false);
    }
    let Some(name) = file_name(state) else {
        return Ok(false);
    };
    write_scratch(&repositories.join(name), state)?;
    Ok(true)
}

fn replace(shared: &Path, key: &RawDigest, repositories: &Path) -> io::Result<()> {
    for entry in fs::read_dir(repositories)? {
        let entry = entry?;
        if entry.path().extension().is_none_or(|kind| kind != "cache") {
            continue;
        }
        let state = fs::read(entry.path())?;
        if file_name(&state).is_some_and(|name| entry.file_name() == *name) {
            return write_scratch(shared, &[seal(key, &state).as_slice(), &state].concat());
        }
    }
    Err(io::Error::new(ErrorKind::NotFound, "opam wrote no state"))
}

fn file_name(state: &[u8]) -> Option<String> {
    let version = str::from_utf8(state.get(..VERSION_LEN)?).ok()?;
    version
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then(|| format!("state-{version}.cache"))
}

fn seal(key: &RawDigest, state: &[u8]) -> RawDigest {
    let mut fields = Fields::new();
    fields.field(key);
    fields.field(&dx_digest::blake3(state));
    fields.blake3()
}

fn key(program: &Path, snapshot: &Path) -> io::Result<RawDigest> {
    let mut fields = Fields::new();
    fields.field(&dx_digest::blake3_file(program)?);
    for part in REPOSITORY_PARTS {
        add(&mut fields, snapshot, &snapshot.join(part))?;
    }
    Ok(fields.blake3())
}

fn add(fields: &mut Fields, snapshot: &Path, path: &Path) -> io::Result<()> {
    if path.is_dir() {
        let mut entries = fs::read_dir(path)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<Vec<_>>>()?;
        entries.sort();
        return entries
            .iter()
            .try_for_each(|entry| add(fields, snapshot, entry));
    }
    let name = path.strip_prefix(snapshot).unwrap_or(path);
    fields.field(name.as_os_str().as_encoded_bytes());
    fields.field(&fs::read(path)?);
    Ok(())
}

fn warn(what: &str, shared: &Path, error: &io::Error) {
    drop(writeln!(
        io::stderr(),
        "ocaml_lock: {what} the copy of what opam read from its repository, so opam reads all of it again: {}: {error}",
        shared.display()
    ));
}
