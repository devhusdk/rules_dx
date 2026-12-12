use crate::files::read;
use crate::runfiles::{resolve_runfiles, rlocation};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[must_use]
#[inline]
pub fn env_file(var: &str) -> PathBuf {
    resolve_runfiles(&env_text(var))
}

#[must_use]
#[track_caller]
#[inline]
pub fn fake_tool() -> String {
    env_file("FAKE_TOOL").to_string_lossy().into_owned()
}

#[must_use]
#[track_caller]
#[inline]
pub fn env_file_ending(var: &str, suffix: &str) -> PathBuf {
    env_text(var)
        .split_whitespace()
        .find(|rel| rel.ends_with(suffix))
        .map_or_else(
            || panic!("{var} lists no file ending in {suffix}"),
            resolve_runfiles,
        )
}

#[inline]
pub fn env_files(var: &str) -> Vec<PathBuf> {
    env_text(var)
        .split_whitespace()
        .map(resolve_runfiles)
        .collect()
}

#[must_use]
#[track_caller]
#[inline]
pub fn env_rlocation(var: &str) -> PathBuf {
    rlocation(&env_text(var)).unwrap_or_else(|error| panic!("{var}: {error}"))
}

#[must_use]
#[track_caller]
#[inline]
pub fn env_text(var: &str) -> String {
    env::var(var).unwrap_or_else(|_| panic!("{var} is set"))
}

#[must_use]
#[inline]
pub fn process_probe() -> PathBuf {
    env_file("DX_PROCESS_PROBE")
}

#[must_use]
#[track_caller]
#[inline]
pub fn scratch_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env_text("TEST_TMPDIR")).join(name);
    fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("create {}: {err}", dir.display()));
    dir
}

#[must_use]
#[track_caller]
#[inline]
pub fn source_paths() -> Vec<String> {
    let key = env_text("DX_PATHS_JSON");
    let path = rlocation(key.trim()).unwrap_or_else(|error| panic!("DX_PATHS_JSON: {error}"));
    serde_json::from_str(&read(&path)).unwrap_or_else(|error| panic!("DX_PATHS_JSON: {error}"))
}

#[must_use]
#[track_caller]
#[inline]
pub fn workflow_files() -> Vec<String> {
    let list = env::var("DX_WORKFLOWS").unwrap_or_else(|_| {
        panic!(
            "DX_WORKFLOWS is unset; add `env = {{\"DX_WORKFLOWS\": \"$(rootpaths //.github:workflows)\"}}` and `//.github:workflows` to this test's data"
        )
    });
    workflow_paths(&list, "DX_WORKFLOWS")
}

#[inline]
pub fn workflow_paths(list: &str, source: &str) -> Vec<String> {
    let mut paths: Vec<String> = list.split_whitespace().map(str::to_owned).collect();
    paths.sort();
    paths.dedup();
    assert!(!paths.is_empty(), "{source} names no workflow");
    for path in &paths {
        assert!(
            path.starts_with(".github/workflows/")
                && (Path::new(path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("yml"))
                    || Path::new(path)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml"))),
            "{source} entry {path} is not a .github/workflows/*.yml or *.yaml file"
        );
    }
    paths
}
