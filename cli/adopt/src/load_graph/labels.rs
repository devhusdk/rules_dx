use alloc::collections::BTreeSet;
use dx_path::label::{Label, repo_of};

pub(super) fn label_path(label: &str, package: &str, names: &[String]) -> Option<(String, String)> {
    let (package, target) = match Label::parse(label) {
        Some(parsed) if parsed.relative => (package, parsed.name),
        Some(parsed) => {
            if parsed
                .repo_name()
                .is_some_and(|repo| !main_repo(repo, names))
            {
                return None;
            }
            (parsed.package, parsed.name)
        }
        None if label.starts_with('@') || label.starts_with("//") => return None,
        None => (package, label.strip_prefix(':').unwrap_or(label)),
    };
    if target.is_empty()
        || format!("{package}/{target}")
            .split('/')
            .any(|part| part == "..")
    {
        return None;
    }
    let path = if package.is_empty() {
        target.to_owned()
    } else {
        format!("{package}/{target}")
    };
    Some((path, package.to_owned()))
}

pub(super) fn main_repo(repo: &str, names: &[String]) -> bool {
    repo.is_empty() || names.iter().any(|name| name == repo)
}

pub(super) fn main_repo_label(label: &str, names: &[String]) -> Option<String> {
    let parsed = Label::parse(label)?;
    if parsed.relative
        || parsed
            .repo_name()
            .is_some_and(|repo| !main_repo(repo, names))
    {
        return None;
    }
    Some(format!("//{}:{}", parsed.package, parsed.name))
}

pub(super) fn is_main_label(text: &str, names: &[String]) -> bool {
    if text.starts_with("//") || text.starts_with(':') {
        return true;
    }
    Label::parse(text)
        .and_then(|label| label.repo_name())
        .is_some_and(|repo| main_repo(repo, names))
}

pub(super) fn is_starlark_file(label: &str) -> bool {
    matches!(label.rsplit_once('.'), Some((_, "bzl" | "scl")))
}

pub(super) fn repo_matches(name: &str, repo: &str) -> bool {
    name == repo || (repo.ends_with('+') && name.starts_with(repo))
}

pub(super) fn repo_literals(
    source: &str,
    names: &[String],
) -> Result<BTreeSet<String>, dx_module_bazel::ModuleError> {
    Ok(dx_module_bazel::string_literals(source)?
        .iter()
        .filter(|literal| literal.starts_with('@') && !is_starlark_file(literal))
        .filter_map(|literal| repo_of(literal))
        .filter(|repo| !main_repo(repo, names))
        .map(str::to_owned)
        .collect())
}

pub(super) fn build_setting(flag: &str, names: &[String]) -> Option<String> {
    if !flag.starts_with("//") && !flag.starts_with('@') {
        return None;
    }
    let _label = Label::parse(flag)?;
    Some(main_repo_label(flag, names).unwrap_or_else(|| flag.to_owned()))
}

pub(super) fn names_repo(literals: &BTreeSet<String>, repo: &str) -> bool {
    let label = format!("@{repo}//");
    literals
        .iter()
        .any(|literal| literal.contains(&label) || literal.strip_prefix('@') == Some(repo))
}
