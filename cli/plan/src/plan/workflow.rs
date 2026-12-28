use dx_error::DxError;
use dx_process::{ProtectedFlag, describe_scope};

use super::{
    BuildPlan, SKIP_INCOMPATIBLE_FLAG, bazel_argv, bep_guards, bep_options, build_mode_options,
    report_download_guards, report_download_options, workflow_bazel_labels,
};
use crate::resolve::ResolvedScope;

use crate::args;
use crate::args::BuildMode;
pub use crate::args::WorkflowVerb;

pub const COVERAGE_SOURCES_GROUP_FLAG: &str = "--output_groups=+dx_coverage_sources";
pub(crate) const COVERAGE_BUILT_GROUP_FLAG: &str = "--output_groups=+dx_built";

pub const COVERAGE_ALL_TARGETS_FLAG: &str = "--build_tests_only=false";

pub const TEST_TARGETS_ONLY_FLAG: &str = "--build_tests_only";

pub const BENCH_FLAGS: [&str; 5] = [
    "--runs_per_test=1",
    "--local_test_jobs=1",
    "--test_output=errors",
    "--test_env=DX_BENCH=1",
    "--test_timeout=900,-1,-1,-1",
];

#[must_use]
#[inline]
pub fn bench_host_flag() -> String {
    format!("--test_env=DX_BENCH_HOST={}", crate::platform::bench_host())
}

#[must_use]
#[inline]
pub fn coverage_sources_aspect_flag() -> String {
    format!(
        "--aspects={}",
        super::rules_dx_label(dx_lcov::SOURCES_ASPECT)
    )
}

const fn workflow_defaults(verb: WorkflowVerb) -> &'static [&'static str] {
    match verb {
        WorkflowVerb::Test => &[SKIP_INCOMPATIBLE_FLAG, TEST_TARGETS_ONLY_FLAG],
        WorkflowVerb::Build
        | WorkflowVerb::Coverage
        | WorkflowVerb::Bench
        | WorkflowVerb::Fetch
        | WorkflowVerb::Vendor => &[SKIP_INCOMPATIBLE_FLAG],
        WorkflowVerb::Run => &[],
    }
}

pub(crate) fn coverage_options() -> [String; 3] {
    [
        COVERAGE_ALL_TARGETS_FLAG.to_owned(),
        coverage_sources_aspect_flag(),
        COVERAGE_SOURCES_GROUP_FLAG.to_owned(),
    ]
}

pub(crate) fn coverage_guard() -> ProtectedFlag {
    ProtectedFlag::new(
        vec![
            "--build_tests_only=false".to_owned(),
            "--build_tests_only=0".to_owned(),
            "--build_tests_only=no".to_owned(),
        ],
        "build_tests_only".to_owned(),
        None,
    )
}

#[inline]
pub fn workflow_options(
    verb: WorkflowVerb,
    bazel_options: &[String],
    bep_path: Option<&str>,
) -> Vec<String> {
    let mut required = Vec::new();
    if verb == WorkflowVerb::Coverage {
        required.extend(coverage_options());
    }
    if verb == WorkflowVerb::Bench {
        required.extend(BENCH_FLAGS.map(ToOwned::to_owned));
        required.push(bench_host_flag());
    }
    if verb.collects_reports() {
        required.extend(report_download_options(bazel_options));
    }
    if let Some(path) = bep_path {
        required.extend(bep_options(path));
    }
    required
}

#[must_use]
#[inline]
pub fn workflow_protected(verb: WorkflowVerb) -> Vec<ProtectedFlag> {
    let mut protected = Vec::new();
    if verb == WorkflowVerb::Coverage {
        protected.push(coverage_guard());
    }
    if verb == WorkflowVerb::Bench {
        for (name, required) in [
            ("runs_per_test", Some("--runs_per_test=1")),
            ("nocache_test_results", None),
            ("cache_test_results", None),
            ("local_test_jobs", Some("--local_test_jobs=1")),
        ] {
            protected.push(ProtectedFlag::new(
                Vec::new(),
                name.to_owned(),
                required.map(ToOwned::to_owned),
            ));
        }
    }
    if verb.collects_reports() {
        protected.extend(report_download_guards());
    }
    protected.extend(bep_guards());
    protected
}

#[inline]
pub fn plan_workflow(
    verb: WorkflowVerb,
    resolved: &ResolvedScope,
    bazel_options: &[String],
    bep_path: Option<&str>,
    build_mode: Option<BuildMode>,
    startup_options: &[String],
) -> Result<BuildPlan, DxError> {
    let required = workflow_options(verb, bazel_options, bep_path);
    let protected = workflow_protected(verb);
    let mut options: Vec<String> = workflow_defaults(verb)
        .iter()
        .map(ToString::to_string)
        .collect();
    options.extend(args::filter_build_mode_configs(bazel_options, build_mode)?);
    let bazel_options_second = build_mode_options(build_mode, &options);
    let (scope, labels) = workflow_bazel_labels(resolved);
    let argv = bazel_argv(
        verb.bazel_command(),
        &bazel_options_second,
        &required,
        &protected,
        &labels,
        startup_options,
    )?;
    let summary = format!("Running {} for {}", verb.name(), describe_scope(&scope));
    Ok(BuildPlan { argv, summary })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::CLIPPY_DIAGNOSTICS_FLAG;
    use crate::plan::DOWNLOAD_ALL_FLAG;
    use crate::plan::DOWNLOAD_MINIMAL_FLAG;
    use crate::plan::DOWNLOAD_TOPLEVEL_FLAG;
    use crate::plan::REPORT_DOWNLOAD_REGEX_FLAGS;
    use crate::plan::RUSTC_DIAGNOSTICS_FLAG;
    use crate::plan::resolved;
    use dx_error::ErrorKind;
    use dx_testing::cli::strings;

    #[test]
    fn workflow_plan_defaults_to_fail_fast_without_forced_keep_going() {
        for (verb, build_mode) in [
            (WorkflowVerb::Build, Some(BuildMode::Dev)),
            (WorkflowVerb::Test, Some(BuildMode::Dev)),
            (WorkflowVerb::Coverage, None),
        ] {
            let plan =
                plan_workflow(verb, &resolved(&[]), &[], None, build_mode, &[]).expect("plan");
            assert!(
                !plan.argv.iter().any(|arg| arg == "--keep_going"),
                "{verb:?} must not force keep_going: {plan:?}"
            );
        }
        let plan = plan_workflow(
            WorkflowVerb::Test,
            &resolved(&[]),
            &[],
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("plan");
        let argv: Vec<&str> = plan.argv.iter().map(String::as_str).collect();
        assert_eq!(
            argv,
            [
                "bazel",
                "--nohome_rc",
                "--nosystem_rc",
                "test",
                "--config=dx_build_dev",
                SKIP_INCOMPATIBLE_FLAG,
                TEST_TARGETS_ONLY_FLAG,
                "--@rules_dx//config:clippy_output_diagnostics=true",
                "--@rules_dx//config:rustc_output_diagnostics=true",
                "--remote_download_outputs=minimal",
                r"--remote_download_regex=.*/testlogs/.*/(coverage\.dat|test\.[^/]*(/.*)?|test_attempts/.*)",
                "--remote_download_regex=.*\\.dx_coverage_sources\\.txt",
                "//...",
            ]
        );
    }

    #[test]
    fn test_reports_are_downloaded_without_the_raw_coverage_profiles() {
        let patterns = REPORT_DOWNLOAD_REGEX_FLAGS.map(|flag| {
            let pattern = flag
                .strip_prefix("--remote_download_regex=")
                .expect("download flag");
            regex::Regex::new(&format!("^(?:{pattern})$")).expect("pattern")
        });
        for (file, downloaded) in [
            ("test.log", true),
            ("test.xml", true),
            ("coverage.dat", true),
            ("shard_1_of_2/coverage.dat", true),
            ("test.outputs/outputs.zip", true),
            ("test.outputs/shots/one.png", true),
            ("test.outputs_manifest/MANIFEST", true),
            ("test_attempts/attempt_1.xml", true),
            ("_coverage/1-2.profraw", false),
            ("shard_1_of_2/_coverage/runtime_objects_list.txt", false),
        ] {
            let path = format!("bazel-out/k8-fastbuild/testlogs/a/x/{file}");
            assert_eq!(
                patterns.iter().any(|pattern| pattern.is_match(&path)),
                downloaded,
                "{path}"
            );
        }
    }

    #[test]
    fn workflow_plan_skips_incompatible_targets_except_for_run() {
        for verb in [
            WorkflowVerb::Build,
            WorkflowVerb::Test,
            WorkflowVerb::Coverage,
        ] {
            let plan =
                plan_workflow(verb, &resolved(&["//a:x"]), &[], None, None, &[]).expect("plan");
            assert!(
                plan.argv
                    .iter()
                    .any(|arg| arg == "--skip_incompatible_explicit_targets"),
                "{verb:?} skips incompatible targets: {plan:?}"
            );
        }
        let plan = plan_workflow(
            WorkflowVerb::Run,
            &resolved(&["//a:x"]),
            &[],
            None,
            None,
            &[],
        )
        .expect("plan");
        assert!(
            !plan
                .argv
                .iter()
                .any(|arg| arg.contains("skip_incompatible_explicit_targets")),
            "run keeps strict compatibility: {plan:?}"
        );
    }

    #[test]
    fn workflow_plan_guards_the_shared_settings() {
        for conflicting in [
            "--@rules_rust//rust/settings:rustc_output_diagnostics=false",
            "--@rules_dx//config:clippy_output_diagnostics=false",
        ] {
            let err = plan_workflow(
                WorkflowVerb::Build,
                &resolved(&[]),
                &strings(&[conflicting]),
                None,
                Some(BuildMode::Dev),
                &[],
            )
            .expect_err("conflicting setting must fail");
            assert!(
                err.kind() == ErrorKind::Usage,
                "{conflicting} produced {err:?}"
            );
        }
        let same = "--@rules_rust//rust/settings:rustc_output_diagnostics=true";
        let plan = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &strings(&[same, CLIPPY_DIAGNOSTICS_FLAG]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("matching values pass");
        assert!(plan.argv.iter().any(|arg| arg == same), "{plan:?}");
    }

    #[test]
    fn workflow_plan_keeps_build_event_paths_local() {
        for conflicting in [
            "--build_event_binary_file_path_conversion",
            "--build_event_binary_file_path_conversion=true",
        ] {
            let err = plan_workflow(
                WorkflowVerb::Build,
                &resolved(&[]),
                &strings(&[conflicting]),
                Some("/tmp/bep.json"),
                Some(BuildMode::Dev),
                &[],
            )
            .expect_err("path conversion must fail");
            assert!(
                err.kind() == ErrorKind::Usage,
                "{conflicting} produced {err:?}"
            );
        }
        let plan = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &strings(&["--nobuild_event_binary_file_path_conversion"]),
            Some("/tmp/bep.json"),
            Some(BuildMode::Dev),
            &[],
        )
        .expect("local paths pass");
        assert!(
            plan.argv
                .iter()
                .any(|arg| arg == "--build_event_binary_file_path_conversion=false")
        );
        let plan_second = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &[],
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("plan");
        assert!(
            !plan_second
                .argv
                .iter()
                .any(|arg| arg.starts_with("--build_event_binary_file")),
            "{plan_second:?}"
        );
    }

    #[test]
    fn workflow_plan_forwards_explicit_keep_going() {
        let plan = plan_workflow(
            WorkflowVerb::Test,
            &resolved(&[]),
            &strings(&["--keep_going"]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("plan");
        assert!(plan.argv.iter().any(|arg| arg == "--keep_going"));
    }

    #[test]
    fn workflow_plan_forwards_test_binary_args_on_test_verbs() {
        for verb in [WorkflowVerb::Test, WorkflowVerb::Coverage] {
            let plan = plan_workflow(
                verb,
                &resolved(&[]),
                &strings(&[
                    "--test_arg=--exact",
                    "--test_arg",
                    "case with spaces h\u{e9}llo",
                    "--test_filter=unit",
                ]),
                None,
                if verb == WorkflowVerb::Coverage {
                    None
                } else {
                    Some(BuildMode::Dev)
                },
                &[],
            )
            .expect("test args forward");
            let argv: Vec<&str> = plan.argv.iter().map(String::as_str).collect();
            let position = argv
                .iter()
                .position(|arg| *arg == "--test_arg=--exact")
                .expect("test_arg is planned");
            assert_eq!(
                &argv[position..position + 4],
                &[
                    "--test_arg=--exact",
                    "--test_arg",
                    "case with spaces h\u{e9}llo",
                    "--test_filter=unit",
                ],
                "{verb:?}: {plan:?}"
            );
        }
        let err = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &strings(&["--test_arg=--exact"]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect_err("build still rejects test args");
        assert!(err.kind() == ErrorKind::Usage, "got {err:?}");
    }

    #[test]
    fn workflow_plan_forwards_consumer_configs_after_build_mode() {
        for verb in [WorkflowVerb::Build, WorkflowVerb::Test] {
            let plan = plan_workflow(
                verb,
                &resolved(&[]),
                &strings(&[
                    "--keep_going",
                    "--config=mine",
                    "--config=ci-pr",
                    "--config=sanitizer",
                ]),
                None,
                Some(BuildMode::Dev),
                &[],
            )
            .expect("consumer configs pass");
            let argv: Vec<&str> = plan.argv.iter().map(String::as_str).collect();
            let dev = argv
                .iter()
                .position(|arg| *arg == "--config=dx_build_dev")
                .expect("build_mode is planned");
            let keep_going = argv
                .iter()
                .position(|arg| *arg == "--keep_going")
                .expect("keep_going is planned");
            let ci = argv
                .iter()
                .position(|arg| *arg == "--config=mine")
                .expect("ci is planned");
            let ci_pr = argv
                .iter()
                .position(|arg| *arg == "--config=ci-pr")
                .expect("ci-pr is planned");
            let sanitizer = argv
                .iter()
                .position(|arg| *arg == "--config=sanitizer")
                .expect("sanitizer is planned");
            assert!(dev < keep_going, "{verb:?}: {plan:?}");
            assert!(
                keep_going < ci && ci < ci_pr && ci_pr < sanitizer,
                "{verb:?}: {plan:?}"
            );
        }
    }

    #[test]
    fn workflow_plan_rejects_only_conflicting_dx_build_mode() {
        for options in [
            vec!["--config=dx_build_release"],
            vec!["--config", "dx_build_release"],
            vec!["--config=sanitizer", "--config=dx_build_debug"],
        ] {
            let err = plan_workflow(
                WorkflowVerb::Build,
                &resolved(&[]),
                &strings(&options),
                None,
                Some(BuildMode::Dev),
                &[],
            )
            .expect_err("conflicting dx build_mode must fail");
            assert!(err.kind() == ErrorKind::Usage, "got {err:?}");
        }
        let err = plan_workflow(
            WorkflowVerb::Test,
            &resolved(&[]),
            &strings(&["--config=dx_build_release"]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect_err("test keeps the build_mode conflict");
        assert_eq!(err.kind(), ErrorKind::Usage);
    }

    #[test]
    fn workflow_plan_dedupes_repeated_build_mode_config() {
        let plan = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &strings(&["--config=dx_build_dev", "--config=sanitizer"]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("repeated build_mode config is accepted");
        assert_eq!(
            plan.argv
                .iter()
                .filter(|arg| *arg == "--config=dx_build_dev")
                .count(),
            1,
            "{plan:?}"
        );
        let plan_second = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &strings(&["--config", "dx_build_dev", "--config", "sanitizer"]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("bare repeated build_mode config is accepted");
        assert_eq!(
            plan_second
                .argv
                .iter()
                .filter(|arg| *arg == "--config=dx_build_dev")
                .count(),
            1,
            "{plan_second:?}"
        );
        let argv: Vec<&str> = plan_second.argv.iter().map(String::as_str).collect();
        let bare = argv.iter().position(|arg| *arg == "--config");
        assert_eq!(
            argv[bare.expect("bare consumer config is planned") + 1],
            "sanitizer",
            "{plan_second:?}"
        );
    }

    #[test]
    fn workflow_plan_forwards_any_config_without_build_mode() {
        for options in [
            vec!["--config=sanitizer"],
            vec!["--config=dx_build_release"],
        ] {
            let plan = plan_workflow(
                WorkflowVerb::Coverage,
                &resolved(&[]),
                &strings(&options),
                None,
                None,
                &[],
            )
            .expect("coverage has no build_mode pin to conflict with");
            assert!(plan.argv.iter().any(|arg| arg == options[0]), "{plan:?}");
        }
    }

    #[test]
    fn coverage_leaves_the_combined_report_to_the_user() {
        let user = strings(&["--combined_report=none"]);
        let plan = plan_workflow(
            WorkflowVerb::Coverage,
            &resolved(&[]),
            &user,
            None,
            None,
            &[],
        )
        .expect("plan");
        let chosen: Vec<&String> = plan
            .argv
            .iter()
            .filter(|arg| arg.starts_with("--combined_report"))
            .collect();
        assert_eq!(chosen, [&user[0]]);
    }

    #[test]
    fn a_workflow_refuses_another_event_file() {
        let error = plan_workflow(
            WorkflowVerb::Test,
            &resolved(&[]),
            &strings(&["--build_event_binary_file=/tmp/other.json"]),
            Some("/tmp/bep.json"),
            Some(BuildMode::Dev),
            &[],
        )
        .expect_err("BEP override must fail");
        assert!(error.kind() == ErrorKind::Usage, "got {error:?}");
    }

    #[test]
    fn coverage_plan_requests_the_source_manifests() {
        let aspect = coverage_sources_aspect_flag();
        assert_eq!(
            aspect,
            "--aspects=@rules_dx//core/quality:coverage_sources.bzl%dx_coverage_sources_aspect"
        );
        let user = strings(&[
            "--aspects=//tools:mine.bzl%mine",
            "--output_groups=default",
            "--nobuild_tests_only",
            "--build_tests_only=false",
        ]);
        let plan = plan_workflow(
            WorkflowVerb::Coverage,
            &resolved(&[]),
            &user,
            None,
            None,
            &[],
        )
        .expect("plan");
        let position = |flag: &str| {
            plan.argv
                .iter()
                .position(|arg| arg == flag)
                .unwrap_or_else(|| panic!("{flag} is planned: {plan:?}"))
        };
        assert!(position(&aspect) > position("--aspects=//tools:mine.bzl%mine"));
        assert!(position(COVERAGE_SOURCES_GROUP_FLAG) > position("--output_groups=default"));
        let forced_last = plan
            .argv
            .iter()
            .rposition(|arg| arg == COVERAGE_ALL_TARGETS_FLAG)
            .expect("build_tests_only forced off");
        assert!(forced_last > position("--build_tests_only=false"));
        let bare = plan_workflow(
            WorkflowVerb::Coverage,
            &resolved(&[]),
            &strings(&["--config=mine"]),
            None,
            None,
            &[],
        )
        .expect("plan");
        let forced = bare
            .argv
            .iter()
            .position(|arg| arg == COVERAGE_ALL_TARGETS_FLAG)
            .unwrap_or_else(|| panic!("rc build_tests_only is overridden: {bare:?}"));
        let config = bare
            .argv
            .iter()
            .position(|arg| arg == "--config=mine")
            .expect("user config kept");
        assert!(forced > config, "forced after rc expansion: {bare:?}");
        for verb in [WorkflowVerb::Build, WorkflowVerb::Test] {
            let plan_second =
                plan_workflow(verb, &resolved(&[]), &[], None, None, &[]).expect("plan");
            assert!(
                !plan_second
                    .argv
                    .iter()
                    .any(|arg| arg == &aspect || arg == COVERAGE_SOURCES_GROUP_FLAG),
                "{verb:?} writes no source manifests: {plan_second:?}"
            );
        }
    }

    #[test]
    fn a_test_plan_builds_only_tests_unless_the_user_says_otherwise() {
        let position = |plan: &BuildPlan, flag: &str| plan.argv.iter().rposition(|arg| arg == flag);
        let test = plan_workflow(
            WorkflowVerb::Test,
            &resolved(&["//app/..."]),
            &[],
            None,
            None,
            &[],
        )
        .expect("plan");
        assert!(
            position(&test, TEST_TARGETS_ONLY_FLAG).is_some(),
            "{test:?}"
        );
        let overridden = plan_workflow(
            WorkflowVerb::Test,
            &resolved(&["//app/..."]),
            &strings(&["--nobuild_tests_only"]),
            None,
            None,
            &[],
        )
        .expect("plan");
        assert!(
            position(&overridden, "--nobuild_tests_only")
                > position(&overridden, TEST_TARGETS_ONLY_FLAG),
            "{overridden:?}"
        );
        for verb in [WorkflowVerb::Build, WorkflowVerb::Coverage] {
            let plan =
                plan_workflow(verb, &resolved(&["//app/..."]), &[], None, None, &[]).expect("plan");
            assert_eq!(
                position(&plan, TEST_TARGETS_ONLY_FLAG),
                None,
                "{verb:?}: {plan:?}"
            );
        }
    }

    #[test]
    fn coverage_plan_refuses_build_tests_only() {
        for flag in ["--build_tests_only", "--build_tests_only=true"] {
            let err = plan_workflow(
                WorkflowVerb::Coverage,
                &resolved(&[]),
                &strings(&[flag]),
                None,
                None,
                &[],
            )
            .expect_err("build_tests_only hides sources");
            assert!(
                err.message() == dx_process::conflicting_option("build_tests_only").message(),
                "{flag}: {err:?}"
            );
        }
        drop(
            plan_workflow(
                WorkflowVerb::Test,
                &resolved(&[]),
                &strings(&["--build_tests_only"]),
                None,
                Some(BuildMode::Dev),
                &[],
            )
            .expect("test keeps build_tests_only"),
        );
    }

    #[test]
    fn workflow_required_flags_follow_user_config() {
        let plan = plan_workflow(
            WorkflowVerb::Coverage,
            &resolved(&[]),
            &strings(&["--config=remote", "--jobs=4"]),
            Some("/tmp/bep.json"),
            None,
            &[],
        )
        .expect("plan");
        let position = |flag: &str| {
            plan.argv
                .iter()
                .position(|arg| arg == flag)
                .unwrap_or_else(|| panic!("{flag} is planned: {plan:?}"))
        };
        let remote = position("--config=remote");
        for flag in [
            COVERAGE_ALL_TARGETS_FLAG,
            DOWNLOAD_MINIMAL_FLAG,
            REPORT_DOWNLOAD_REGEX_FLAGS[0],
            REPORT_DOWNLOAD_REGEX_FLAGS[1],
            "--build_event_binary_file=/tmp/bep.json",
            "--build_event_binary_file_path_conversion=false",
        ] {
            assert!(position(flag) > remote, "{flag}: {plan:?}");
        }
        assert!(position("--jobs=4") < position(DOWNLOAD_MINIMAL_FLAG));
    }

    #[test]
    fn workflow_build_mode_config_leads_user_options() {
        let plan = plan_workflow(
            WorkflowVerb::Test,
            &resolved(&[]),
            &strings(&["--config=remote", "--jobs=4"]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("plan");
        let argv: Vec<&str> = plan.argv.iter().map(String::as_str).collect();
        assert_eq!(
            argv,
            [
                "bazel",
                "--nohome_rc",
                "--nosystem_rc",
                "test",
                "--config=dx_build_dev",
                SKIP_INCOMPATIBLE_FLAG,
                TEST_TARGETS_ONLY_FLAG,
                "--config=remote",
                "--jobs=4",
                CLIPPY_DIAGNOSTICS_FLAG,
                RUSTC_DIAGNOSTICS_FLAG,
                DOWNLOAD_MINIMAL_FLAG,
                REPORT_DOWNLOAD_REGEX_FLAGS[0],
                REPORT_DOWNLOAD_REGEX_FLAGS[1],
                "//...",
            ]
        );
    }

    #[test]
    fn report_verbs_accept_minimal_and_refuse_unknown_download_modes() {
        for verb in [
            WorkflowVerb::Test,
            WorkflowVerb::Coverage,
            WorkflowVerb::Bench,
        ] {
            for option in ["--remote_download_minimal", DOWNLOAD_MINIMAL_FLAG] {
                let plan =
                    plan_workflow(verb, &resolved(&[]), &strings(&[option]), None, None, &[])
                        .expect("minimal is the report default");
                assert!(
                    REPORT_DOWNLOAD_REGEX_FLAGS
                        .iter()
                        .all(|flag| plan.argv.iter().any(|arg| arg == flag)),
                    "{verb:?} {option}: {plan:?}"
                );
            }
            let err = plan_workflow(
                verb,
                &resolved(&[]),
                &strings(&["--remote_download_outputs=everything"]),
                None,
                None,
                &[],
            )
            .expect_err("unknown download mode must fail");
            assert_eq!(
                err,
                dx_process::conflicting_option("remote_download_outputs"),
                "{verb:?}"
            );
        }
        for option in ["--remote_download_minimal", "--remote_download_toplevel"] {
            let plan = plan_workflow(
                WorkflowVerb::Run,
                &resolved(&[]),
                &strings(&[option]),
                None,
                Some(BuildMode::Dev),
                &[],
            )
            .expect("run forces no download mode");
            assert!(plan.argv.iter().any(|arg| arg == option), "{plan:?}");
        }
    }

    #[test]
    fn report_verbs_follow_last_download_choice() {
        let last_download = |argv: &[String]| {
            argv.iter()
                .rev()
                .find(|arg| arg.starts_with("--remote_download_outputs="))
                .cloned()
        };
        for verb in [WorkflowVerb::Test, WorkflowVerb::Coverage] {
            for (options, expected) in [
                (vec![], DOWNLOAD_MINIMAL_FLAG),
                (vec!["--remote_download_minimal"], DOWNLOAD_MINIMAL_FLAG),
                (
                    vec!["--remote_download_all", "--remote_download_minimal"],
                    DOWNLOAD_MINIMAL_FLAG,
                ),
                (vec!["--remote_download_toplevel"], DOWNLOAD_TOPLEVEL_FLAG),
                (
                    vec!["--remote_download_outputs=toplevel"],
                    DOWNLOAD_TOPLEVEL_FLAG,
                ),
                (vec!["--remote_download_all"], DOWNLOAD_ALL_FLAG),
                (vec!["--remote_download_outputs=all"], DOWNLOAD_ALL_FLAG),
                (
                    vec!["--remote_download_all", "--remote_download_toplevel"],
                    DOWNLOAD_TOPLEVEL_FLAG,
                ),
            ] {
                let plan = plan_workflow(verb, &resolved(&[]), &strings(&options), None, None, &[])
                    .expect("plan");
                assert_eq!(
                    last_download(&plan.argv).as_deref(),
                    Some(expected),
                    "{verb:?} {options:?}"
                );
                for flag in REPORT_DOWNLOAD_REGEX_FLAGS {
                    assert_eq!(
                        plan.argv.iter().any(|arg| arg == flag),
                        expected == DOWNLOAD_MINIMAL_FLAG,
                        "{verb:?} {options:?} {flag}"
                    );
                }
            }
        }
        for verb in [WorkflowVerb::Build, WorkflowVerb::Run] {
            let plan = plan_workflow(verb, &resolved(&[]), &[], None, None, &[]).expect("plan");
            assert!(
                !plan
                    .argv
                    .iter()
                    .any(|arg| arg.starts_with("--remote_download_outputs=")),
                "{verb:?}: {plan:?}"
            );
        }
    }

    #[test]
    fn workflow_build_mode_pins_config_flag_in_order() {
        for (build_mode, flag) in [
            (BuildMode::Debug, "--config=dx_build_debug"),
            (BuildMode::Dev, "--config=dx_build_dev"),
            (BuildMode::Release, "--config=dx_build_release"),
        ] {
            let plan = plan_workflow(
                WorkflowVerb::Build,
                &resolved(&[]),
                &[],
                None,
                Some(build_mode),
                &[],
            )
            .expect("plan");
            let argv: Vec<&str> = plan.argv.iter().map(String::as_str).collect();
            assert_eq!(
                argv[..8],
                [
                    "bazel",
                    "--nohome_rc",
                    "--nosystem_rc",
                    "build",
                    flag,
                    SKIP_INCOMPATIBLE_FLAG,
                    CLIPPY_DIAGNOSTICS_FLAG,
                    RUSTC_DIAGNOSTICS_FLAG,
                ],
                "{build_mode:?}: {plan:?}"
            );
        }
        let plan = plan_workflow(WorkflowVerb::Coverage, &resolved(&[]), &[], None, None, &[])
            .expect("plan");
        assert!(
            !plan.argv.iter().any(|arg| arg.starts_with("--config=")),
            "coverage argv is unchanged: {plan:?}"
        );
        let repeated = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &strings(&["--config=dx_build_dev"]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("repeated required config is accepted");
        assert!(repeated.argv.contains(&"--config=dx_build_dev".to_owned()));
        let err = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &strings(&["--config=dx_build_release"]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect_err("conflicting config must fail");
        assert!(err.kind() == ErrorKind::Usage, "got {err:?}");
    }

    #[test]
    fn user_execution_logs_pass_through() {
        let own = "--execution_log_json_file=/tmp/x.json";
        let plan = plan_workflow(
            WorkflowVerb::Build,
            &resolved(&[]),
            &strings(&[own]),
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("plan");
        assert!(plan.argv.iter().any(|arg| arg == own), "{plan:?}");
        assert!(
            !plan
                .argv
                .iter()
                .any(|arg| arg.starts_with("--execution_log_compact_file")),
            "{plan:?}"
        );
    }

    #[test]
    fn bench_runs_bazel_test_with_the_bench_flags_and_guards_them() {
        let plan = plan_workflow(
            WorkflowVerb::Bench,
            &resolved(&["//app:b"]),
            &[],
            None,
            Some(BuildMode::Dev),
            &[],
        )
        .expect("plan");
        assert!(plan.argv.iter().any(|arg| arg == "test"), "{plan:?}");
        for flag in BENCH_FLAGS {
            assert!(plan.argv.iter().any(|arg| arg == flag), "{flag}: {plan:?}");
        }
        assert!(
            plan.argv.iter().any(|arg| *arg == bench_host_flag()),
            "{plan:?}"
        );
        assert!(
            !plan
                .argv
                .iter()
                .any(|arg| arg.contains("nocache_test_results")),
            "{plan:?}"
        );
        for flag in [
            "--runs_per_test=5",
            "--cache_test_results",
            "--nocache_test_results",
            "--local_test_jobs=8",
        ] {
            let got = plan_workflow(
                WorkflowVerb::Bench,
                &resolved(&["//app:b"]),
                &strings(&[flag]),
                None,
                Some(BuildMode::Dev),
                &[],
            );
            let err = got.expect_err("flag must conflict");
            assert!(err.kind() == ErrorKind::Usage, "{flag} produced {err:?}");
        }
    }
}
