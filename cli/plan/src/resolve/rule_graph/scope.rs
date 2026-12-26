use dx_path::label::Label;

#[must_use]
#[inline]
pub fn is_pattern(scope: &str) -> bool {
    scope.ends_with("/...") || scope.ends_with(":all") || scope.ends_with(":*")
}

pub(super) fn matches_scope(scope: &str, label: &str) -> bool {
    if scope == label {
        return true;
    }
    let (Some(pattern), Some(rule)) = (Label::parse(scope), Label::parse(label)) else {
        return false;
    };
    if pattern.relative || rule.relative || pattern.repo != rule.repo {
        return false;
    }
    if pattern.package == "..." && pattern.name == "..." {
        return true;
    }
    if let Some(root) = pattern.package.strip_suffix("/...")
        && pattern.name == "..."
    {
        return rule.package == root
            || rule
                .package
                .strip_prefix(root)
                .is_some_and(|tail| tail.starts_with('/'));
    }
    matches!(pattern.name, "all" | "*") && pattern.package == rule.package
}

pub(crate) fn apparent_repo_matches(repo: &str, name: &str) -> bool {
    repo == name || repo.strip_suffix('+') == Some(name) || repo.ends_with(&format!("+{name}"))
}
