use crate::files::read;
use dx_path::host::{EXECUTABLE_SUFFIXES, Os};
use dx_path::without_verbatim;
use std::env;
use std::fs;
use std::io::Error;
use std::io::ErrorKind;
use std::io::Result as IoResult;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const POWERSHELL_SUFFIXES: [&str; 1] = [".ps1"];

fn existing(resolver: &dx_path_resolve::Resolver, key: &str) -> Option<PathBuf> {
    resolver.lookup(key).ok().filter(|path| path.exists())
}

fn find_runfile(rel: &str) -> IoResult<PathBuf> {
    let direct = Path::new(rel);
    if direct.is_absolute() {
        return Ok(direct.to_path_buf());
    }
    let key = rlocation_key(rel);
    let error = match rlocation(&key) {
        Ok(found) => return Ok(found),
        Err(error) => error,
    };
    suffixed(&key, Os::host())
        .iter()
        .find_map(|candidate| rlocation(candidate).ok())
        .ok_or(error)
}

fn module_runfile() -> Result<PathBuf, String> {
    find_runfile("MODULE.bazel").map_err(|error| {
        format!("runfile MODULE.bazel: {error}; add //:module_srcs to the test's data")
    })
}

fn opened_runfiles() -> &'static Result<dx_path_resolve::Resolver, String> {
    static OPENED: OnceLock<Result<dx_path_resolve::Resolver, String>> = OnceLock::new();
    OPENED
        .get_or_init(|| dx_path_resolve::Resolver::for_process().map_err(|error| error.to_string()))
}

#[must_use]
#[track_caller]
#[inline]
pub fn read_runfile(rel: &str) -> Vec<u8> {
    let resolved = resolve_runfiles(rel);
    fs::read(&resolved).unwrap_or_else(|err| panic!("read {}: {err}", resolved.display()))
}

#[must_use]
#[track_caller]
#[inline]
pub fn read_runfiles(rel: &str) -> String {
    let path = resolve_runfiles(rel);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

#[must_use]
#[track_caller]
#[inline]
pub fn dx_binary() -> PathBuf {
    resolve_runfiles("cli/cli/dx")
}

#[must_use]
#[track_caller]
#[inline]
pub fn resolve_runfiles(rel: &str) -> PathBuf {
    find_runfile(rel).unwrap_or_else(|error| panic!("runfile {rel}: {error}"))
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
pub fn rules_dx_runfiles() -> Result<PathBuf, String> {
    let module = module_runfile()?;
    let root = module
        .parent()
        .ok_or_else(|| format!("no runfiles root above {}", module.display()))?;
    Ok(without_verbatim(root))
}

#[inline]
pub fn rules_dx_source() -> Result<PathBuf, String> {
    let module = module_runfile()?;
    let real =
        fs::canonicalize(&module).map_err(|error| format!("{}: {error}", module.display()))?;
    let checkout = real
        .parent()
        .ok_or_else(|| format!("no checkout above {}", real.display()))?;
    Ok(without_verbatim(checkout))
}

#[inline]
pub fn rules_dx_version(source: &Path) -> Result<String, String> {
    let path = source.join("MODULE.bazel");
    let text = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    text.lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("version = \"")?
                .strip_suffix("\",")
        })
        .map(str::to_owned)
        .ok_or_else(|| format!("{} declares no module version", path.display()))
}

#[must_use]
#[track_caller]
#[inline]
pub fn runfiles_root() -> PathBuf {
    let root = env::var("TEST_SRCDIR").unwrap_or_else(|_| panic!("TEST_SRCDIR is set under Bazel"));
    let workspace =
        env::var("TEST_WORKSPACE").unwrap_or_else(|_| panic!("TEST_WORKSPACE is set under Bazel"));
    Path::new(&root).join(workspace)
}

#[must_use]
#[track_caller]
#[inline]
pub fn runfiles_manifest() -> String {
    match opened_runfiles() {
        Ok(resolver) => read(resolver.source()),
        Err(error) => panic!("the runfiles manifest: {error}"),
    }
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

fn suffixed(key: &str, os: Os) -> Vec<String> {
    if Path::new(key).extension().is_some() {
        return Vec::new();
    }
    EXECUTABLE_SUFFIXES
        .iter()
        .copied()
        .chain(suffixes(os).iter().copied())
        .map(|suffix| format!("{key}{suffix}"))
        .collect()
}

const fn suffixes(os: Os) -> &'static [&'static str] {
    if matches!(os, Os::Windows) {
        &POWERSHELL_SUFFIXES
    } else {
        &[]
    }
}

fn workspace() -> String {
    env::var("TEST_WORKSPACE")
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "_main".to_owned())
}

#[cfg(test)]
mod tests {
    use super::suffixed;
    use dx_path::host::Os;

    #[test]
    fn runfile_candidates_add_powershell_only_on_windows() {
        let native = ["tool.exe", "tool.bat", "tool.cmd", "tool.com"];
        for (os, extra) in [
            (Os::Linux, None),
            (Os::Macos, None),
            (Os::Windows, Some("tool.ps1")),
        ] {
            let mut expected: Vec<String> = native.iter().map(|name| (*name).to_owned()).collect();
            expected.extend(extra.map(str::to_owned));
            assert_eq!(suffixed("tool", os), expected, "{os:?}");
        }
        assert_eq!(suffixed("tool.sh", Os::Windows), Vec::<String>::new());
    }
}
