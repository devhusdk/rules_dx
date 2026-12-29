use super::super::ArgsError;
use super::parse;
use dx_testing::cli::strings;

#[test]
fn plan_only_needs_a_scope_and_only_build_test_and_coverage_take_it() {
    for command in ["build", "test", "coverage"] {
        assert_eq!(
            parse(&strings(&[command, "--plan-only"])),
            Err(ArgsError::PlanOnlyNeedsScope)
        );
        for scope in ["cli/path/src/lib.rs", "//cli/path:path_test"] {
            let listed = parse(&strings(&[command, scope, "--plan-only"])).expect("plan-only");
            assert!(listed.plan_only, "{command} {scope}");
            assert_eq!(listed.targets, vec![scope.to_owned()]);
        }
    }
    for command in ["check", "lint", "format", "run"] {
        drop(parse(&strings(&[command, "//a/...", "--plan-only"])).unwrap_err());
    }
}

#[test]
fn check_coverage_takes_only_the_whole_repository_and_never_applies() {
    for words in [
        &["check", "--coverage"][..],
        &["check", "--coverage", "//..."],
        &["check", "--coverage", "..."],
        &["check", "--coverage", "./..."],
        &["check", "--coverage", "--no-coverage-min", "//..."],
    ] {
        assert!(
            parse(&strings(words)).expect("parses").coverage,
            "{words:?}"
        );
    }
    for (words, error) in [
        (
            &["check", "--coverage", "//a/..."][..],
            ArgsError::CoverageNeedsWholeRepo,
        ),
        (
            &["check", "--coverage", "//...", "//a:x"],
            ArgsError::CoverageNeedsWholeRepo,
        ),
        (
            &["check", "--coverage", "--here"],
            ArgsError::CoverageNeedsWholeRepo,
        ),
        (
            &["check", "--coverage", "--apply"],
            ArgsError::CoverageWithApply,
        ),
        (
            &["check", "--no-coverage-min", "//..."],
            ArgsError::NeedsCoverage {
                option: "--no-coverage-min".to_owned(),
            },
        ),
    ] {
        assert_eq!(parse(&strings(words)), Err(error), "{words:?}");
    }
}
