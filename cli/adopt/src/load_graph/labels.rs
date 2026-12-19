use dx_path::label::Label;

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
