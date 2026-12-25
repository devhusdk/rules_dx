pub mod generate;
pub mod managed;
pub mod quality;
pub mod registry;
pub mod run_deploy;
pub mod run_temp;
pub mod workflow;

use crate::args;

use alloc::borrow::Cow;
use dx_atomic_fs::path_io::PathIoError;
use dx_error::DxError;
use dx_process::rc;
use dx_process::{ArgvPolicy, ProtectedFlag, SharedSettingGuards, WorkflowArgv};
pub use dx_process::{
    BAZEL_SETTINGS, CLIPPY_DIAGNOSTICS_FLAG, RUSTC_DIAGNOSTICS_FLAG, head_settings,
};
pub use generate::{
    GENERATE_ENV_INTENDED, GENERATE_ENV_LOCK_SETS, GENERATE_ENV_MODE, GENERATE_ENV_SCOPE,
    generate_scope_json, generate_scope_visits, plan_generate,
};
pub use managed::{plan_managed, plan_managed_with_roots};
pub use quality::{
    Bundles, QUALITY_COMMANDS, Selection, bundle_event_key, bundles, command_aspects,
    host_platform_key, known_families, plan_build, plan_build_with, plan_checks_with_tests,
    plan_docs, plan_shared_build,
};
pub(crate) use quality::{workflow_bazel_labels, workflow_scope_labels};
pub use registry::{Consumer, spec};
pub use run_deploy::{
    PROBE_EXPR, plan_deploy_build, plan_deploy_run, plan_run, plan_run_build, plan_run_targets,
    run_probe, shell_join, shell_quote,
};
pub use run_temp::{
    bep_path, clean_for_stop, create_run_temp_dir, intended_path, patch_path, remove_on_stop,
    results_path, run_id,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
pub use workflow::{WorkflowVerb, plan_workflow};

pub(crate) const BEP_FLAG_NAME: &str = "build_event_binary_file";

pub(crate) const BEP_PATH_CONVERSION_FLAG: &str = "--build_event_binary_file_path_conversion=false";

const CRATE_LICENSES_ASPECT: &str = "rust/private:crate_licenses.bzl%crate_license_aspect";

pub const CRATE_LICENSES_OUTPUT_GROUP: &str = "dx_crate_licenses";

pub const DOCS_SHARD_OUTPUT_GROUP: &str = "dx_docs_shards";

pub const DOCS_SITE_OUTPUT_GROUP: &str = "dx_docs_sites";

pub const DOCS_TOOLS_OUTPUT_GROUP: &str = "dx_docs_tools";

pub(crate) const DOWNLOAD_ALL_FLAG: &str = "--remote_download_outputs=all";

pub(crate) const DOWNLOAD_MINIMAL_FLAG: &str = "--remote_download_outputs=minimal";

pub(crate) const DOWNLOAD_TOPLEVEL_FLAG: &str = "--remote_download_outputs=toplevel";

pub(crate) const KEEP_GOING_FLAG: &str = "--keep_going";

pub const LINK_REQUEST_OUTPUT_GROUP: &str = "dx_link_requests";

pub const OUTPUT_GROUP: &str = "dx_results";

static PATTERN_DIR: OnceLock<PathBuf> = OnceLock::new();

const PATTERN_FILE_BYTES: usize = 4096;

const PATTERN_FILE_VERBS: [&str; 3] = ["build", "test", "coverage"];

pub(crate) const REPORT_DOWNLOAD_REGEX_FLAG: &str =
    r"--remote_download_regex=.*/testlogs/.*|.*\.dx_coverage_sources\.txt";

pub(crate) const CHECK_DOWNLOAD_REGEX_FLAG: &str =
    r"--remote_download_regex=.*-real-[^/]*(\.pb|-request\.json|-skips\.txt|-unrecognized\.txt)";

const RULES_DX: &str = "rules_dx";

static RULES_DX_REPO: OnceLock<String> = OnceLock::new();

static RUST_SETTINGS: OnceLock<bool> = OnceLock::new();

pub const SKIP_INCOMPATIBLE_FLAG: &str = "--skip_incompatible_explicit_targets";

pub const SKIP_OUTPUT_GROUP: &str = "dx_skips";

pub const UNRECOGNIZED_OUTPUT_GROUP: &str = "dx_unrecognized";

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BuildPlan {
    pub argv: Vec<String>,
    pub summary: String,
}

#[inline]
pub fn bazel_argv(
    bazel_command: &str,
    user_options: &[String],
    required_options: &[String],
    protected: &[ProtectedFlag],
    labels: &[String],
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    with_global_policy(|policy| {
        bazel_argv_under(
            policy,
            bazel_command,
            user_options,
            required_options,
            protected,
            labels,
            startup_options,
        )
    })
}

pub(crate) fn with_global_policy<Out>(build: impl FnOnce(ArgvPolicy<'_>) -> Out) -> Out {
    build(ArgvPolicy::new(rc::current()))
}

#[inline]
pub(crate) fn bazel_argv_under(
    policy: ArgvPolicy<'_>,
    bazel_command: &str,
    user_options: &[String],
    required_options: &[String],
    protected: &[ProtectedFlag],
    labels: &[String],
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    let (required, pattern_labels) = target_pattern_file(
        PATTERN_DIR.get().map(PathBuf::as_path),
        bazel_command,
        required_options,
        labels,
    )?;
    let mut guards = protected.to_vec();
    if PATTERN_FILE_VERBS.contains(&bazel_command) {
        guards.push(ProtectedFlag::new(
            Vec::new(),
            "target_pattern_file".to_owned(),
            None,
        ));
    }
    let settings = SharedSettingGuards::new(rules_dx_repo(), bazel_command, rust_settings())?;
    dx_plan_argv::workflow_argv(
        policy,
        WorkflowArgv::new(bazel_command, settings)
            .with_user_options(user_options)
            .with_required_options(&required)
            .with_protected(&guards)
            .with_labels(pattern_labels)
            .with_startup_options(startup_options),
    )
}

#[inline]
pub fn crate_licenses_argv(
    labels: &[String],
    bazel_options: &[String],
    bep_path: &str,
    offline: bool,
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    let mut required = vec![
        format!("--aspects={}", rules_dx_label(CRATE_LICENSES_ASPECT)),
        format!("--output_groups={CRATE_LICENSES_OUTPUT_GROUP}"),
        KEEP_GOING_FLAG.to_owned(),
        SKIP_INCOMPATIBLE_FLAG.to_owned(),
    ];
    if offline {
        required.push("--repository_disable_download".to_owned());
    }
    required.extend(bep_options(bep_path));
    let mut protected = vec![
        ProtectedFlag::new(Vec::new(), "aspects".to_owned(), None),
        ProtectedFlag::new(Vec::new(), "output_groups".to_owned(), None),
    ];
    protected.extend(bep_guards());
    bazel_argv(
        "build",
        bazel_options,
        &required,
        &protected,
        labels,
        startup_options,
    )
}

pub(crate) fn bep_guards() -> Vec<ProtectedFlag> {
    vec![
        ProtectedFlag::new(Vec::new(), BEP_FLAG_NAME.to_owned(), None),
        ProtectedFlag::new(
            Vec::new(),
            "build_event_binary_file_path_conversion".to_owned(),
            Some(BEP_PATH_CONVERSION_FLAG.to_owned()),
        ),
        ProtectedFlag::new(
            vec!["--nobuild_event_binary_file_path_conversion".to_owned()],
            "nobuild_event_binary_file_path_conversion".to_owned(),
            None,
        ),
    ]
}

pub(crate) fn bep_options(path: &str) -> Vec<String> {
    vec![
        format!("--{BEP_FLAG_NAME}={path}"),
        BEP_PATH_CONVERSION_FLAG.to_owned(),
    ]
}

pub(crate) fn build_mode_options(
    build_mode: Option<args::BuildMode>,
    options: &[String],
) -> Vec<String> {
    let mut leading = Vec::with_capacity(options.len().saturating_add(1));
    if let Some(mode) = build_mode {
        leading.push(mode.config_flag());
    }
    leading.extend(options.iter().cloned());
    leading
}

pub(crate) fn dev_argv(
    policy: ArgvPolicy<'_>,
    bazel_command: &str,
    user_options: &[String],
    required_options: &[String],
    protected: &[ProtectedFlag],
    labels: &[String],
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    let mode = args::BuildMode::Dev;
    let named = args::without_build_mode_configs(user_options).len() != user_options.len();
    let shared = !named && policy.rc.defines_config(bazel_command, mode.config());
    bazel_argv_under(
        policy,
        bazel_command,
        &build_mode_options(shared.then_some(mode), user_options),
        required_options,
        protected,
        labels,
        startup_options,
    )
}

pub(crate) fn download_flag(user_options: &[String]) -> &'static str {
    download_flag_or(DOWNLOAD_TOPLEVEL_FLAG, user_options)
}

fn download_flag_or(default: &'static str, user_options: &[String]) -> &'static str {
    let mut flag = default;
    for option in user_options {
        match option.as_str() {
            DOWNLOAD_ALL_FLAG | "--remote_download_all" => flag = DOWNLOAD_ALL_FLAG,
            DOWNLOAD_TOPLEVEL_FLAG | "--remote_download_toplevel" => flag = DOWNLOAD_TOPLEVEL_FLAG,
            _ => {}
        }
    }
    flag
}

pub(crate) fn checks_with_coverage_download_options(user_options: &[String]) -> Vec<String> {
    let flag = download_flag_or(DOWNLOAD_MINIMAL_FLAG, user_options);
    vec![
        flag.to_owned(),
        REPORT_DOWNLOAD_REGEX_FLAG.to_owned(),
        CHECK_DOWNLOAD_REGEX_FLAG.to_owned(),
    ]
}

pub(crate) fn report_download_options(user_options: &[String]) -> Vec<String> {
    let mut flag = DOWNLOAD_MINIMAL_FLAG;
    for option in user_options {
        match option.as_str() {
            DOWNLOAD_ALL_FLAG | "--remote_download_all" => flag = DOWNLOAD_ALL_FLAG,
            DOWNLOAD_TOPLEVEL_FLAG | "--remote_download_toplevel" => flag = DOWNLOAD_TOPLEVEL_FLAG,
            DOWNLOAD_MINIMAL_FLAG | "--remote_download_minimal" => flag = DOWNLOAD_MINIMAL_FLAG,
            _ => {}
        }
    }
    if flag == DOWNLOAD_MINIMAL_FLAG {
        vec![flag.to_owned(), REPORT_DOWNLOAD_REGEX_FLAG.to_owned()]
    } else {
        vec![flag.to_owned()]
    }
}

pub(crate) fn report_download_guards() -> Vec<ProtectedFlag> {
    vec![ProtectedFlag::new(
        vec![
            DOWNLOAD_TOPLEVEL_FLAG.to_owned(),
            DOWNLOAD_ALL_FLAG.to_owned(),
            DOWNLOAD_MINIMAL_FLAG.to_owned(),
        ],
        "remote_download_outputs".to_owned(),
        None,
    )]
}

pub(crate) fn download_guards() -> Vec<ProtectedFlag> {
    vec![
        ProtectedFlag::new(
            vec![
                DOWNLOAD_TOPLEVEL_FLAG.to_owned(),
                DOWNLOAD_ALL_FLAG.to_owned(),
            ],
            "remote_download_outputs".to_owned(),
            None,
        ),
        ProtectedFlag::new(Vec::new(), "remote_download_minimal".to_owned(), None),
    ]
}

#[must_use]
pub(crate) fn preset_sets_rust_settings(workspace: &Path, repo: &str) -> bool {
    fs::read_to_string(workspace.join(dx_preset::PRESET_FILE))
        .is_ok_and(|text| dx_process::preset_sets_settings(&text, repo))
}

#[must_use]
#[inline]
pub fn platform_option(platform: &str) -> String {
    let label = if platform.contains([':', '/']) {
        platform.to_owned()
    } else {
        rules_dx_label(&format!("platforms:{platform}"))
    };
    format!("--platforms={label}")
}

#[must_use]
#[inline]
pub fn rules_dx_label(rest: &str) -> String {
    format!("@{}//{rest}", rules_dx_repo())
}

pub(crate) fn rules_dx_repo() -> &'static str {
    RULES_DX_REPO.get().map_or(RULES_DX, String::as_str)
}

#[must_use]
#[inline]
pub fn rules_dx_repo_of(module_text: &str) -> String {
    dx_module_bazel::rules_dx_repo_of(module_text)
}

fn rust_settings() -> bool {
    RUST_SETTINGS.get().copied().unwrap_or(true)
}

#[inline]
pub fn set_pattern_dir(dir: &Path) {
    drop(PATTERN_DIR.set(dir.to_owned()));
}

#[inline]
pub fn set_rules_dx_repo(workspace: &Path) -> Result<(), PathIoError> {
    drop(RULES_DX_REPO.set(dx_module_bazel::rules_dx_repo(workspace)?));
    Ok(())
}

#[inline]
pub fn set_rust_settings(workspace: &Path) {
    RUST_SETTINGS
        .set(preset_sets_rust_settings(workspace, rules_dx_repo()))
        .unwrap_or(());
}

#[must_use]
#[inline]
pub fn settings_for(repo: &str, bazel_command: &str) -> Vec<String> {
    dx_process::settings_in(repo, bazel_command, rust_settings())
}

#[must_use]
#[inline]
pub fn shared_settings(bazel_command: &str) -> Vec<String> {
    settings_for(rules_dx_repo(), bazel_command)
}

fn target_pattern_file<'src>(
    dir: Option<&Path>,
    bazel_command: &str,
    required_options: &'src [String],
    labels: &'src [String],
) -> Result<(Cow<'src, [String]>, &'src [String]), DxError> {
    let long = labels
        .iter()
        .map(|label| label.len().saturating_add(1))
        .sum::<usize>()
        > PATTERN_FILE_BYTES;
    let Some(pattern_dir) = dir.filter(|_| long && PATTERN_FILE_VERBS.contains(&bazel_command))
    else {
        return Ok((Cow::Borrowed(required_options), labels));
    };
    let path = pattern_dir.join(format!("dx-targets-{}.txt", run_temp::run_nonce()));
    let mut text = labels.join("\n");
    text.push('\n');
    dx_atomic_fs::write_scratch(&path, text.as_bytes()).map_err(|error| {
        DxError::from_io(
            format!(
                "target pattern file {} not written: {error}",
                path.display()
            ),
            &error,
        )
    })?;
    let mut required = required_options.to_vec();
    required.push(format!("--target_pattern_file={}", path.display()));
    Ok((Cow::Owned(required), &[]))
}

#[cfg(test)]
fn resolved(targets: &[&str]) -> crate::resolve::ResolvedScope {
    use dx_process::Scope;
    use dx_testing::cli::strings;

    crate::resolve::ResolvedScope {
        scope: if targets.is_empty() {
            Scope::Repository
        } else {
            Scope::Labels(strings(targets))
        },
        targets: strings(targets),
        excluded: Vec::new(),
        kept: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BAZEL_SETTINGS, dev_argv, preset_sets_rust_settings, rules_dx_label, rules_dx_repo_of,
        settings_for, target_pattern_file, with_global_policy,
    };
    use dx_error::DxError;
    use dx_process::rc::BazelRcPolicy;
    use dx_process::{ArgvPolicy, SharedSettingGuards, WorkflowArgv};
    use dx_testing::cli::strings;
    use std::fs;
    use std::path::Path;

    fn argv_in(
        repo: &str,
        command: &str,
        user: &[String],
        rust: bool,
    ) -> Result<Vec<String>, DxError> {
        with_global_policy(|policy| {
            dx_process::build_workflow_argv_with(
                policy,
                WorkflowArgv::new(command, SharedSettingGuards::new(repo, command, rust)?)
                    .with_user_options(user),
            )
        })
    }

    fn configs_with(rc: &str, user: &[&str]) -> Vec<String> {
        let policy = BazelRcPolicy::from_env(&|_name| None, Path::new("/w"), &|path| {
            (path == Path::new("/w/.bazelrc")).then(|| rc.to_owned())
        });
        dev_argv(
            ArgvPolicy::new(&policy),
            "build",
            &strings(user),
            &[],
            &[],
            &strings(&["//a"]),
            &[],
        )
        .expect("argv")
        .into_iter()
        .filter(|arg| arg.starts_with("--config"))
        .collect()
    }

    #[test]
    fn the_development_mode_leads_unless_it_is_undefined_or_the_user_names_a_mode() {
        let preset = "build:dx_build_dev -c fastbuild\nbuild:dx_build_release -c opt\n";
        let dev = "--config=dx_build_dev";
        assert_eq!(configs_with(preset, &[]), [dev]);
        assert_eq!(configs_with(preset, &["--config=ci"]), [dev, "--config=ci"]);
        for named in [dev, "--config=dx_build_release"] {
            assert_eq!(configs_with(preset, &[named]), [named]);
        }
        assert_eq!(
            configs_with(preset, &["--config", "dx_build_release"]),
            ["--config"]
        );
        assert_eq!(
            configs_with("build --keep_going\n", &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_long_label_list_goes_through_a_target_pattern_file() {
        let dir = dx_test_scratch::tempdir("dx-plan-");
        let required = vec!["--keep_going".to_owned()];
        let labels = many_labels();
        for verb in ["build", "test", "coverage"] {
            let (options, left) =
                target_pattern_file(Some(dir.path()), verb, &required, &labels).expect("plan");
            assert!(left.is_empty(), "{left:?}");
            assert_eq!(options.first().map(String::as_str), Some("--keep_going"));
            let path = options
                .get(1)
                .expect("pattern file option")
                .strip_prefix("--target_pattern_file=")
                .expect("pattern file flag");
            let text = fs::read_to_string(path).expect("pattern file");
            assert_eq!(text.lines().collect::<Vec<_>>(), labels);
        }
    }

    #[test]
    fn crate_licenses_build_applies_the_license_aspect_to_every_crate() {
        let labels = vec!["@crates//serde-1.0.0".to_owned()];
        let user = vec!["--jobs=4".to_owned()];
        let argv = super::crate_licenses_argv(&labels, &user, "/tmp/licenses.bep", true, &[])
            .expect("plan");
        for expected in [
            format!("--aspects={}", rules_dx_label(super::CRATE_LICENSES_ASPECT)),
            format!("--output_groups={}", super::CRATE_LICENSES_OUTPUT_GROUP),
            "--build_event_binary_file=/tmp/licenses.bep".to_owned(),
            "--repository_disable_download".to_owned(),
            "--jobs=4".to_owned(),
            "@crates//serde-1.0.0".to_owned(),
        ] {
            assert!(argv.contains(&expected), "{expected} {argv:?}");
        }
        let online = super::crate_licenses_argv(&labels, &[], "/tmp/licenses.bep", false, &[])
            .expect("plan");
        assert!(
            !online.contains(&"--repository_disable_download".to_owned()),
            "{online:?}"
        );
        let output_groups = vec!["--output_groups=mine".to_owned()];
        let _conflict =
            super::crate_licenses_argv(&labels, &output_groups, "/tmp/l.bep", false, &[])
                .expect_err("a user output group conflicts with the license output group");
    }

    #[test]
    fn a_user_target_pattern_file_conflicts_with_the_dx_scope() {
        let user = vec!["--target_pattern_file=mine.txt".to_owned()];
        let labels = vec!["//a:b".to_owned()];
        let error = super::bazel_argv("build", &user, &[], &[], &labels, &[]).expect_err("guard");
        assert!(
            error.message().contains("target_pattern_file"),
            "{}",
            error.message()
        );
    }

    #[test]
    fn a_workspace_with_rust_gets_and_guards_the_rust_settings() {
        let dir = workspace(Some(&preset_with(&["python", "rust"])));
        assert!(preset_sets_rust_settings(dir.path(), "rules_dx"));
        assert!(!preset_sets_rust_settings(dir.path(), "my_dx"));
        let argv = argv_in("rules_dx", "build", &[], true).expect("plan");
        for setting in BAZEL_SETTINGS {
            assert!(
                argv.contains(&setting.to_owned()),
                "{setting} missing from {argv:?}"
            );
        }
        let conflicting = vec!["--@rules_dx//config:clippy_output_diagnostics=false".to_owned()];
        let error = argv_in("rules_dx", "build", &conflicting, true).expect_err("conflict");
        assert!(error.message().starts_with("conflicting_option: --"));
    }

    #[test]
    fn a_workspace_without_rust_gets_no_rust_settings() {
        for preset in [None, Some(preset_with(&[])), Some(preset_with(&["python"]))] {
            let dir = workspace(preset.as_deref());
            assert!(!preset_sets_rust_settings(dir.path(), "rules_dx"));
        }
        let argv = argv_in("rules_dx", "build", &[], false).expect("plan");
        assert!(
            !argv.iter().any(|arg| arg.contains("output_diagnostics")),
            "{argv:?}"
        );
        let user = vec!["--@rules_dx//config:clippy_output_diagnostics=false".to_owned()];
        let user_argv = argv_in("rules_dx", "build", &user, false).expect("plan");
        assert!(user_argv.contains(&user[0]), "{user_argv:?}");
    }

    #[test]
    fn bad_input_falls_back_to_rules_dx() {
        assert_eq!(rules_dx_repo_of("bazel_dep(name = "), "rules_dx");
        for bad in ["my dx", "a//b", "", "1dx", "@dx"] {
            let text = format!(
                "bazel_dep(name = \"rules_dx\", version = \"0.0.0\", repo_name = \"{bad}\")\n"
            );
            assert_eq!(rules_dx_repo_of(&text), "rules_dx", "{bad:?}");
        }
    }

    #[test]
    fn default_settings_match_the_rules_dx_spelling() {
        for verb in dx_process::SHARED_SETTINGS_VERBS {
            assert_eq!(settings_for("rules_dx", verb), BAZEL_SETTINGS, "{verb}");
        }
        assert_eq!(settings_for("my_dx", "query"), Vec::<String>::new());
        assert_eq!(settings_for("my_dx", "mod"), Vec::<String>::new());
        assert_eq!(settings_for("rules_dx", "fetch"), BAZEL_SETTINGS);
        assert_eq!(settings_for("rules_dx", "vendor"), BAZEL_SETTINGS);
    }

    #[test]
    fn labels_default_to_the_rules_dx_repo() {
        assert_eq!(
            rules_dx_label("config:workspace"),
            "@rules_dx//config:workspace"
        );
    }

    fn many_labels() -> Vec<String> {
        let mut labels: Vec<String> = (0u32..400u32).map(|n| format!("//pkg{n}:target")).collect();
        labels.push("-//pkg0:target".to_owned());
        labels
    }

    fn preset_with(families: &[&str]) -> String {
        let mut text = dx_preset::render("rules_dx");
        for (_, flags) in dx_families::setup_flags(families.iter().copied()) {
            for flag in flags {
                text.push_str(&flag);
                text.push('\n');
            }
        }
        text
    }

    #[test]
    fn renamed_repo_settings_are_spelled_and_guarded_with_that_repo() {
        let plan = |user: &[String]| argv_in("my_dx", "build", user, true);
        let argv = plan(&[]).expect("plan");
        for setting in BAZEL_SETTINGS {
            let renamed = setting.replacen("@rules_dx//", "@my_dx//", 1);
            assert!(argv.contains(&renamed), "{renamed} missing from {argv:?}");
            assert!(!argv.contains(&setting.to_owned()), "{setting} in {argv:?}");
        }
        for conflicting in [
            "--@my_dx//config:clippy_output_diagnostics=false",
            "--@my_dx//config:rustc_output_diagnostics=false",
        ] {
            let err = plan(&[conflicting.to_owned()]).expect_err("conflicting setting must fail");
            assert!(
                err.message().starts_with("conflicting_option: --"),
                "{conflicting} produced {err:?}"
            );
        }
    }

    #[test]
    fn repo_name_comes_from_the_rules_dx_bazel_dep() {
        assert_eq!(
            rules_dx_repo_of(
                "module(name = \"consumer\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\", repo_name = \"my_dx\")\n"
            ),
            "my_dx"
        );
        assert_eq!(
            rules_dx_repo_of(
                "module(name = \"consumer\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n"
            ),
            "rules_dx"
        );
        assert_eq!(
            rules_dx_repo_of("module(name = \"consumer\")\n"),
            "rules_dx"
        );
    }

    #[test]
    fn root_module_uses_its_own_repo_name() {
        assert_eq!(
            rules_dx_repo_of("module(name = \"rules_dx\", repo_name = \"dx\")\n"),
            "dx"
        );
        assert_eq!(
            rules_dx_repo_of("module(name = \"rules_dx\")\n"),
            "rules_dx"
        );
        assert_eq!(
            rules_dx_repo_of("module(name = \"fixture\", repo_name = \"rules_dx\")\n"),
            "rules_dx"
        );
    }

    #[test]
    fn settings_use_the_given_repo_name() {
        assert_eq!(
            settings_for("my_dx", "cquery"),
            [
                "--@my_dx//config:clippy_output_diagnostics=true",
                "--@my_dx//config:rustc_output_diagnostics=true",
            ]
        );
    }

    #[test]
    fn short_lists_and_single_target_verbs_keep_their_labels_inline() {
        let dir = dx_test_scratch::tempdir("dx-plan-");
        let short = vec!["//a:b".to_owned()];
        let long = many_labels();
        for (scope_dir, verb, labels) in [
            (Some(dir.path()), "build", &short),
            (Some(dir.path()), "run", &long),
            (Some(dir.path()), "cquery", &long),
            (None, "build", &long),
        ] {
            let (options, left) = target_pattern_file(scope_dir, verb, &[], labels).expect("plan");
            assert!(options.is_empty(), "{verb}: {options:?}");
            assert_eq!(left, labels.as_slice(), "{verb}");
        }
        assert_eq!(fs::read_dir(dir.path()).expect("dir").count(), 0);
    }

    fn workspace(preset: Option<&str>) -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-plan-");
        if let Some(text) = preset {
            let path = dir.path().join(dx_preset::PRESET_FILE);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, text).expect("write preset");
        }
        dir
    }
}
