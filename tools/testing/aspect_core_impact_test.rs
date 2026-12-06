//! Aspect core impact test.
#[cfg(test)]
mod tests {

    use dx_adopt::BzlImpact;
    use dx_plan::args::Command;
    use dx_plan::plan::registry;

    fn aspects_of(path: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
        let root = dx_testing::rules_dx_source().unwrap();
        let labels = registry::all_aspect_labels();
        let found = dx_adopt::bzl_impact(&root, &[path.to_owned()], &labels)
            .unwrap_or_else(|error| panic!("bzl_impact {path}: {error}"))
            .remove(path)
            .unwrap_or_else(|| panic!("no impact for {path}"));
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
    fn bundle_wiring_widens_lint_format_and_check_to_everything() {
        for path in ["core/quality/bundles.bzl", "core/quality/bundle_repo.bzl"] {
            let (aspects, _, _) = aspects_of(path);
            for command in [Command::Lint, Command::Format, Command::Check] {
                let applied = registry::command_aspect_labels(command);
                assert!(
                    aspects.iter().any(|aspect| applied.contains(aspect)
                        && registry::aspect_marks(aspect).is_none()),
                    "{path} must widen {command:?} to //...: {aspects:?}"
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
}
