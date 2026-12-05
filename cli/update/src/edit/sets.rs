#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
/// Update set.
pub enum UpdateSet {
    /// Bazel.
    Bazel,
    /// Cabal.
    Cabal,
    /// Cargo.
    Cargo,
    /// Composer.
    Composer,
    /// Containers.
    Containers,
    /// Cpan.
    Cpan,
    /// Github actions.
    GithubActions,
    /// Go.
    Go,
    /// Hex.
    Hex,
    /// Julia.
    Julia,
    /// Maven.
    Maven,
    /// Npm.
    Npm,
    /// Nu get.
    NuGet,
    /// Opam.
    Opam,
    /// Pins.
    Pins,
    /// Pub.
    Pub,
    /// Ruby.
    Ruby,
    /// Swift pm.
    SwiftPm,
}

impl UpdateSet {
    /// All.
    pub const ALL: [Self; 18] = [
        Self::Bazel,
        Self::Cabal,
        Self::Cargo,
        Self::Composer,
        Self::Containers,
        Self::Cpan,
        Self::GithubActions,
        Self::Go,
        Self::Hex,
        Self::Julia,
        Self::Maven,
        Self::Npm,
        Self::NuGet,
        Self::Opam,
        Self::Pins,
        Self::Pub,
        Self::Ruby,
        Self::SwiftPm,
    ];

    /// Builtin.
    pub const BUILTIN: [Self; 4] = [
        Self::Bazel,
        Self::Containers,
        Self::GithubActions,
        Self::Pins,
    ];

    #[must_use]
    /// Builtin names.
    #[inline]
    pub fn builtin_names() -> Vec<&'static str> {
        Self::BUILTIN.iter().map(|set| set.name()).collect()
    }

    #[must_use]
    /// Name.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bazel => "bazel",
            Self::Cabal => "cabal",
            Self::Cargo => "cargo",
            Self::Composer => "composer",
            Self::Containers => "containers",
            Self::Cpan => "cpan",
            Self::GithubActions => "github-actions",
            Self::Go => "go",
            Self::Hex => "hex",
            Self::Julia => "julia",
            Self::Maven => "maven",
            Self::Npm => "npm",
            Self::NuGet => "nuget",
            Self::Opam => "opam",
            Self::Pins => "pins",
            Self::Pub => "pub",
            Self::Ruby => "ruby",
            Self::SwiftPm => "swiftpm",
        }
    }

    #[must_use]
    /// Names.
    #[inline]
    pub fn names() -> Vec<&'static str> {
        Self::ALL.iter().map(|set| set.name()).collect()
    }

    #[must_use]
    /// Needs update refresh.
    #[inline]
    pub const fn needs_update_refresh(self) -> bool {
        !matches!(
            self,
            Self::Bazel | Self::Containers | Self::GithubActions | Self::Pins
        )
    }

    #[must_use]
    /// Parse.
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "bazel" => Some(Self::Bazel),
            "cabal" => Some(Self::Cabal),
            "cargo" => Some(Self::Cargo),
            "composer" => Some(Self::Composer),
            "containers" => Some(Self::Containers),
            "cpan" => Some(Self::Cpan),
            "github-actions" => Some(Self::GithubActions),
            "go" => Some(Self::Go),
            "hex" => Some(Self::Hex),
            "julia" => Some(Self::Julia),
            "maven" => Some(Self::Maven),
            "npm" => Some(Self::Npm),
            "nuget" => Some(Self::NuGet),
            "opam" => Some(Self::Opam),
            "pins" => Some(Self::Pins),
            "pub" => Some(Self::Pub),
            "ruby" => Some(Self::Ruby),
            "swiftpm" => Some(Self::SwiftPm),
            _ => None,
        }
    }

    #[must_use]
    /// Pipe list.
    #[inline]
    pub fn pipe_list() -> String {
        Self::names().join("|")
    }

    #[must_use]
    /// Spans manifests.
    #[inline]
    pub const fn spans_manifests(self) -> bool {
        matches!(self, Self::Cargo | Self::GithubActions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate alloc;
    use alloc::collections::BTreeSet;

    #[test]
    fn all_sets_are_distinct_and_parse_round_trip() {
        let mut seen = BTreeSet::new();
        for set in UpdateSet::ALL {
            assert!(seen.insert(set.name()), "duplicate set name");
            assert_eq!(UpdateSet::parse(set.name()), Some(set));
        }
        assert_eq!(UpdateSet::parse("Cargo"), None);
        assert_eq!(UpdateSet::parse("cargo-lock"), None);
        assert_eq!(UpdateSet::parse("unknown"), None);
        assert_eq!(UpdateSet::parse(""), None);
    }

    #[test]
    fn builtin_sets_are_bazel_containers_github_actions_and_pins() {
        assert_eq!(
            UpdateSet::builtin_names(),
            vec!["bazel", "containers", "github-actions", "pins"]
        );
    }

    #[test]
    fn order_is_alphabetical_and_deterministic() {
        let names: Vec<&str> = UpdateSet::ALL.iter().map(|set| set.name()).collect();
        assert_eq!(
            names,
            vec![
                "bazel",
                "cabal",
                "cargo",
                "composer",
                "containers",
                "cpan",
                "github-actions",
                "go",
                "hex",
                "julia",
                "maven",
                "npm",
                "nuget",
                "opam",
                "pins",
                "pub",
                "ruby",
                "swiftpm"
            ]
        );
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
    }

    #[test]
    fn pipe_list_names_every_set_once() {
        assert_eq!(UpdateSet::names().len(), UpdateSet::ALL.len());
        assert_eq!(UpdateSet::pipe_list(), UpdateSet::names().join("|"));
        let pipe = UpdateSet::pipe_list();
        let listed: Vec<&str> = pipe.split('|').collect();
        for set in UpdateSet::ALL {
            assert_eq!(
                listed.iter().filter(|name| **name == set.name()).count(),
                1,
                "pipe_list names {} more than once",
                set.name()
            );
        }
    }

    #[test]
    fn resolver_sets_need_refresh_while_file_only_do_not() {
        assert!(!UpdateSet::Bazel.needs_update_refresh());
        assert!(!UpdateSet::GithubActions.needs_update_refresh());
        assert!(!UpdateSet::Pins.needs_update_refresh());
        assert!(UpdateSet::Cargo.needs_update_refresh());
        assert!(UpdateSet::Composer.needs_update_refresh());
        assert!(UpdateSet::Npm.needs_update_refresh());
        assert!(UpdateSet::Go.needs_update_refresh());
        assert!(UpdateSet::Maven.needs_update_refresh());
        assert!(UpdateSet::NuGet.needs_update_refresh());
        assert!(UpdateSet::Ruby.needs_update_refresh());
        assert!(UpdateSet::Cpan.needs_update_refresh());
        assert!(UpdateSet::Pub.needs_update_refresh());
        assert!(UpdateSet::Cabal.needs_update_refresh());
        assert!(UpdateSet::Opam.needs_update_refresh());
        assert!(UpdateSet::Hex.needs_update_refresh());
        assert!(UpdateSet::Julia.needs_update_refresh());
    }

    #[test]
    fn only_cargo_and_github_actions_span_manifests() {
        for set in UpdateSet::ALL {
            assert_eq!(
                set.spans_manifests(),
                matches!(set, UpdateSet::Cargo | UpdateSet::GithubActions),
                "{set:?} spans manifests"
            );
        }
    }
}
