//! Aspect core impact test.
#[cfg(test)]
mod tests {

    use dx_adopt::BzlImpact;
    use dx_plan::args::Command;
    use dx_plan::plan::registry;
    use std::sync::LazyLock;

    const PATHS: [&str; 8] = [
        "core/quality/real_core.bzl",
        "core/resources.bzl",
        "core/quality/bundles.bzl",
        "core/quality/bundle_repo.bzl",
        "core/modules/quality_members.bzl",
        "core/extensions.bzl",
        "rust/private/quality/rust_clippy.bzl",
        "core/quality/coverage_sources.bzl",
    ];

    static IMPACTS: LazyLock<Vec<(String, BzlImpact)>> = LazyLock::new(|| {
        let root = dx_testing::rules_dx_source().unwrap();
        let labels = registry::all_aspect_labels();
        let paths = PATHS.map(str::to_owned);
        dx_adopt::bzl_impact(&root, &paths, &labels)
            .unwrap_or_else(|error| panic!("bzl_impact {PATHS:?}: {error}"))
            .into_iter()
            .collect()
    });

    fn impact_of(path: &str) -> BzlImpact {
        let Some(entry) = IMPACTS.iter().find(|entry| entry.0 == path) else {
            panic!("no impact for {path}");
        };
        entry.1.clone()
    }

    fn aspects_of(path: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
        let found = impact_of(path);
        let BzlImpact::Aspect {
            aspects,
            names,
            packages,
            reason,
        } = found.clone()
        else {
            panic!("{path} must widen its aspects, got {found:?}");
        };
        assert!(!reason.is_empty(), "{path}");
        (
            aspects.into_iter().collect(),
            names.into_iter().collect(),
            packages.into_iter().collect(),
        )
    }

    #[test]
    fn shared_quality_core_widens_every_family_that_loads_it() {
        let lint = registry::command_aspect_labels(Command::Lint);
        for path in ["core/quality/real_core.bzl", "core/resources.bzl"] {
            let (aspects, _, packages) = aspects_of(path);
            assert!(
                packages
                    .iter()
                    .any(|package| package == "//core/quality:all"),
                "{path}: {packages:?}"
            );
            for label in [
                "@rules_dx//core/quality:families/core.bzl%real_lint_aspect",
                "@rules_dx//rust/private/quality:rust.bzl%real_rust_lint_aspect",
            ] {
                assert!(lint.contains(label), "{label} is not a lint aspect");
                assert!(
                    aspects.iter().any(|aspect| aspect == label),
                    "{path} misses {label}"
                );
            }
        }
    }

    #[test]
    fn bundle_wiring_widens_every_quality_command_to_everything() {
        for path in [
            "core/quality/bundles.bzl",
            "core/quality/bundle_repo.bzl",
            "core/modules/quality_members.bzl",
            "core/extensions.bzl",
        ] {
            let found = impact_of(path);
            if matches!(found, BzlImpact::Global(_)) {
                continue;
            }
            let (aspects, _, _) = aspects_of(path);
            for command in [
                Command::Lint,
                Command::Format,
                Command::Typecheck,
                Command::Check,
            ] {
                let applied = registry::command_aspect_labels(command);
                assert!(
                    aspects.iter().any(|aspect| applied.contains(aspect)
                        && registry::aspect_marks(aspect).is_none()),
                    "{path} must widen {command:?} to //...: {found:?}"
                );
            }
        }
    }

    #[test]
    fn one_family_file_widens_only_that_family() {
        let (aspects, _, _) = aspects_of("rust/private/quality/rust_clippy.bzl");
        assert!(
            aspects
                .iter()
                .any(|aspect| aspect
                    == "@rules_dx//rust/private/quality:rust.bzl%real_rust_lint_aspect"),
            "{aspects:?}"
        );
        assert!(
            aspects
                .iter()
                .all(|label| label.starts_with("@rules_dx//rust/private/quality:")),
            "{aspects:?}"
        );
    }

    #[test]
    fn coverage_sources_aspect_edit_widens_coverage_to_everything() {
        let applied = registry::command_aspect_labels(Command::Coverage);
        assert!(
            !applied.is_empty(),
            "coverage must apply its sources aspect"
        );
        let path = "core/quality/coverage_sources.bzl";
        let found = impact_of(path);
        if matches!(found, BzlImpact::Global(_)) {
            return;
        }
        let (aspects, _, _) = aspects_of(path);
        assert!(
            aspects
                .iter()
                .any(|aspect| applied.contains(aspect) && registry::aspect_marks(aspect).is_none()),
            "{path} must widen Coverage to //...: {found:?}"
        );
    }
}
