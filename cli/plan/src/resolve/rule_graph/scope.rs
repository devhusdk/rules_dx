use alloc::collections::BTreeSet;
use dx_path::label::{Label, Repo};

static NO_EXACT: BTreeSet<String> = BTreeSet::new();

#[derive(Debug, Clone, Copy)]
pub struct Scopes<'a> {
    exact: &'a BTreeSet<String>,
    targets: &'a [String],
}

impl<'a> Scopes<'a> {
    #[must_use]
    #[inline]
    pub const fn new(targets: &'a [String], exact: &'a BTreeSet<String>) -> Self {
        Self { exact, targets }
    }

    pub(super) const fn targets(self) -> &'a [String] {
        self.targets
    }

    pub(super) fn patterns(self) -> impl Iterator<Item = &'a str> {
        self.targets
            .iter()
            .map(String::as_str)
            .filter(move |scope| is_pattern(scope) && !self.exact.contains(*scope))
    }

    pub(super) fn contains(self, rule: &str) -> bool {
        self.targets.iter().any(|scope| scope == rule)
            || self.patterns().any(|scope| matches_scope(scope, rule))
    }
}

impl Default for Scopes<'_> {
    #[inline]
    fn default() -> Self {
        Self::new(&[], &NO_EXACT)
    }
}

impl<'a> From<&'a [String]> for Scopes<'a> {
    #[inline]
    fn from(targets: &'a [String]) -> Self {
        Self::new(targets, &NO_EXACT)
    }
}

impl<'a> From<&'a Vec<String>> for Scopes<'a> {
    #[inline]
    fn from(targets: &'a Vec<String>) -> Self {
        Self::new(targets, &NO_EXACT)
    }
}

impl<'a, const N: usize> From<&'a [String; N]> for Scopes<'a> {
    #[inline]
    fn from(targets: &'a [String; N]) -> Self {
        Self::new(targets, &NO_EXACT)
    }
}

pub(crate) fn is_pattern(scope: &str) -> bool {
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

pub(super) fn local_label(label: &str) -> Option<Label<'_>> {
    Label::parse(label).filter(|label| label.repo == Repo::Local && !label.relative)
}

pub(crate) fn apparent_repo_matches(repo: &str, name: &str) -> bool {
    repo == name || repo.strip_suffix('+') == Some(name) || repo.ends_with(&format!("+{name}"))
}
