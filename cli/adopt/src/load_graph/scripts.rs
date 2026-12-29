use dx_atomic_fs::path_io::read_file_if_exists;
use dx_error::DxError;
use std::path::Path;

use crate::SourceTree;
use crate::error::path_problem;

const SCRIPT_SUFFIXES: [&str; 9] = [
    ".bash",
    ".bat",
    ".bats",
    ".cmd",
    ".mk",
    ".ps1",
    ".sh",
    ".zsh",
    "Dockerfile",
];
const SCRIPT_NAMES: [&str; 4] = ["GNUmakefile", "Makefile", "justfile", "Justfile"];
const CI_DIRECTORIES: [&str; 3] = [".buildkite/", ".circleci/", ".github/"];
const CI_FILES: [&str; 2] = [".gitlab-ci.yml", "azure-pipelines.yml"];

fn may_call_bazel(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let is_yaml = Path::new(name).extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("yml") || extension.eq_ignore_ascii_case("yaml")
    });
    SCRIPT_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
        || SCRIPT_NAMES.contains(&name)
        || CI_FILES.contains(&name)
        || (is_yaml && CI_DIRECTORIES.iter().any(|dir| rel.starts_with(dir)))
}

fn separates(ch: char) -> bool {
    ch.is_whitespace() || "\"'`=()[]{};,|&<>".contains(ch)
}

#[inline]
pub fn script_labels(workspace: &Path) -> Result<Vec<(String, String)>, DxError> {
    let listing = SourceTree::settled(workspace)
        .listing()
        .map_err(|error| path_problem(workspace, &error))?;
    let mut found = Vec::new();
    for rel in &listing.files {
        if !may_call_bazel(rel) || listing.in_nested_module(rel) {
            continue;
        }
        let path = workspace.join(rel);
        let Some(bytes) = read_file_if_exists(&path)
            .map_err(|error| DxError::infra(format!("cannot read {rel}: {error}")))?
        else {
            continue;
        };
        found.extend(
            String::from_utf8_lossy(&bytes)
                .split(separates)
                .filter(|word| word.starts_with('@') || word.starts_with("//"))
                .filter(|word| word.contains("//"))
                .map(|word| (rel.clone(), word.to_owned())),
        );
    }
    Ok(found)
}
