use std::env;
use std::fs;
use std::io::Error;
use std::io::ErrorKind;
use std::io::Result as IoResult;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn existing(resolver: &dx_path_resolve::Resolver, key: &str) -> Option<PathBuf> {
    resolver.lookup(key).ok().filter(|path| path.exists())
}

fn opened_runfiles() -> &'static Result<dx_path_resolve::Resolver, String> {
    static OPENED: OnceLock<Result<dx_path_resolve::Resolver, String>> = OnceLock::new();
    OPENED
        .get_or_init(|| dx_path_resolve::Resolver::for_process().map_err(|error| error.to_string()))
}

#[inline]
pub fn rlocation(key: &str) -> IoResult<PathBuf> {
    let opened = opened_runfiles();
    if let Some(found) = opened
        .as_ref()
        .ok()
        .and_then(|resolver| existing(resolver, key))
    {
        return Ok(found);
    }
    if let Some(tree) = runfiles_tree() {
        let directory = dx_path_resolve::Resolver::for_tree(&tree);
        if let Some(found) = directory.ok().and_then(|resolver| existing(&resolver, key)) {
            return Ok(found);
        }
    }
    let detail = match opened.as_ref() {
        Ok(_) => format!("{key} is not in {}", runfiles_source()),
        Err(error) => format!("cannot open {} for {key}: {error}", runfiles_source()),
    };
    Err(Error::new(ErrorKind::NotFound, detail))
}

fn in_runfiles_tree<Found>(
    key: &str,
    read: impl FnOnce(&Path) -> IoResult<Found>,
) -> IoResult<Found> {
    let tree = runfiles_tree()
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "the test has no runfiles tree"))?;
    let path = tree.join(key);
    read(&path).map_err(|error| Error::new(error.kind(), format!("{}: {error}", path.display())))
}

#[inline]
pub fn runfile_is_link(key: &str) -> IoResult<bool> {
    in_runfiles_tree(key, |path| {
        fs::symlink_metadata(path).map(|metadata| metadata.is_symlink())
    })
}

#[inline]
pub fn runfile_link_target(key: &str) -> IoResult<PathBuf> {
    in_runfiles_tree(key, |path| fs::read_link(path))
}

#[inline]
pub fn runfile_in_tree(key: &str) -> IoResult<PathBuf> {
    in_runfiles_tree(key, |path| {
        fs::metadata(path).map(|_metadata| path.to_path_buf())
    })
}

#[must_use]
#[inline]
pub fn rlocation_key(rel: &str) -> String {
    let rel = rel.strip_prefix("./").unwrap_or(rel);
    if let Some(external) = rel.strip_prefix("../") {
        return external.to_owned();
    }
    let workspace = workspace();
    if rel
        .strip_prefix(workspace.as_str())
        .is_some_and(|rest| rest.starts_with('/'))
    {
        return rel.to_owned();
    }
    format!("{workspace}/{rel}")
}

#[inline]
pub fn runfiles_manifest_path() -> Result<&'static Path, &'static str> {
    opened_runfiles()
        .as_ref()
        .map(dx_path_resolve::Resolver::source)
        .map_err(String::as_str)
}

fn runfiles_source() -> String {
    for name in ["RUNFILES_MANIFEST_FILE", "RUNFILES_DIR", "TEST_SRCDIR"] {
        if let Some(value) = env::var_os(name).filter(|value| !value.is_empty()) {
            return format!("{name}={}", Path::new(&value).display());
        }
    }
    "the runfiles beside argv[0]".to_owned()
}

fn runfiles_tree() -> Option<PathBuf> {
    ["RUNFILES_DIR", "TEST_SRCDIR"]
        .into_iter()
        .filter_map(env::var_os)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .find(|dir| dir.is_dir())
}

fn workspace() -> String {
    env::var("TEST_WORKSPACE")
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "_main".to_owned())
}
