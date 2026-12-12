#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_scopes_follow_bazel_canonical_names() {
        let go_deps = Scope::extension("gazelle+", "go_deps");
        for repo in [
            "gazelle++go_deps+com_github_x",
            "gazelle++go_deps2+com_github_x",
        ] {
            assert!(go_deps.matches(repo), "{repo}");
        }
        for repo in [
            "gazelle+",
            "gazelle++go_deps_x+y",
            "rules_go++go_deps+y",
            "+go_deps+y",
        ] {
            assert!(!go_deps.matches(repo), "{repo}");
        }
        let root = Scope::extension(ROOT, "pub");
        assert!(root.matches("+pub+dx_flutter_deps"));
        assert!(root.matches("+pub2+dart_pub__args"));
        assert!(!root.matches("rules_dart++pub+x"));
        let tools = Scope::extension(BUILTIN_TOOLS, "winsdk_configure");
        assert!(tools.matches("bazel_tools+winsdk_configure+local_config_winsdk"));
        assert_eq!(go_deps.display(), "@@gazelle++go_deps+*");
    }

    #[test]
    fn lock_keys_name_their_extension() {
        assert_eq!(
            from_lock_key("@@gazelle+//:extensions.bzl%go_deps"),
            Some(Scope::extension("gazelle+", "go_deps"))
        );
        assert_eq!(
            from_lock_key("@@bazel_tools//tools/osx:xcode_configure.bzl%xcode"),
            Some(Scope::extension("bazel_tools", "xcode"))
        );
        assert_eq!(
            from_lock_key("//rust:extensions.bzl%cargo"),
            Some(Scope::extension(ROOT, "cargo"))
        );
        for key in [
            "@@tool~//:f.bzl%f",
            "@@+//:f.bzl%f",
            "@tool//:f.bzl%f",
            "//:e.bzl",
            "//:e.bzl%e%x",
        ] {
            assert_eq!(from_lock_key(key), None, "{key}");
        }
    }

    #[test]
    fn seeds_keep_labels_of_matching_repos() {
        let labels = [
            "@@gazelle++go_deps+a//:x",
            "@@gazelle++go_deps+b//pkg:y",
            "@@rules_go+//:z",
            "//main:w",
        ];
        let scopes = BTreeSet::from([Scope::extension("gazelle+", "go_deps")]);
        assert_eq!(
            seeds(labels.into_iter(), &scopes),
            ["@@gazelle++go_deps+a//:x", "@@gazelle++go_deps+b//pkg:y"]
        );
    }
}
extern crate alloc;

use alloc::collections::BTreeSet;

use dx_path::label::{Label, Repo};

use super::module_inputs::BUILTIN_TOOLS;

pub(crate) const ROOT: &str = "";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Scope {
    Extension { base: String, name: String },
}

impl Scope {
    pub(crate) fn display(&self) -> String {
        match *self {
            Self::Extension { ref base, ref name } => format!("@@{base}+{name}+*"),
        }
    }
    pub(crate) fn extension(base: &str, name: &str) -> Self {
        Self::Extension {
            base: base.to_owned(),
            name: name.to_owned(),
        }
    }

    pub(crate) fn matches(&self, repo: &str) -> bool {
        match *self {
            Self::Extension { ref base, ref name } => after_extension(repo, base, name).is_some(),
        }
    }
}

fn after_extension<'src>(repo: &'src str, base: &str, name: &str) -> Option<&'src str> {
    let tail = repo
        .strip_prefix(base)?
        .strip_prefix('+')?
        .strip_prefix(name)?;
    tail.trim_start_matches(|ch: char| ch.is_ascii_digit())
        .strip_prefix('+')
}

pub(crate) fn from_lock_key(key: &str) -> Option<Scope> {
    let (bzl, name) = key.split_once('%')?;
    if name.is_empty() || name.contains('%') {
        return None;
    }
    let base = match Label::parse(bzl)?.repo {
        Repo::Local => ROOT,
        Repo::Canonical(BUILTIN_TOOLS) => BUILTIN_TOOLS,
        Repo::Canonical(repo) if repo.ends_with('+') && repo.len() > 1 => repo,
        Repo::Canonical(_) | Repo::Apparent(_) => return None,
    };
    Some(Scope::extension(base, name))
}

fn canonical_repo(label: &str) -> Option<&str> {
    label
        .strip_prefix("@@")
        .and_then(|rest| rest.split_once("//"))
        .map(|(repo, _)| repo)
}

pub(crate) fn seeds<'src>(
    labels: impl Iterator<Item = &'src str>,
    scopes: &BTreeSet<Scope>,
) -> Vec<String> {
    let mut seeds: Vec<String> = labels
        .filter(|label| {
            canonical_repo(label).is_some_and(|repo| scopes.iter().any(|scope| scope.matches(repo)))
        })
        .map(str::to_owned)
        .collect();
    seeds.sort();
    seeds.dedup();
    seeds
}
