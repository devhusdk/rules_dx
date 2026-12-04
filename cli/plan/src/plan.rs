/// The generate module.
pub mod generate;
/// The managed module.
pub mod managed;
/// The quality module.
pub mod quality;
/// The registry module.
pub mod registry;
/// The run deploy module.
pub mod run_deploy;
/// The run temp module.
pub mod run_temp;
/// The workflow module.
pub mod workflow;

use crate::args;

use alloc::borrow::Cow;
use dx_error::DxError;
use dx_process::ProtectedFlag;
pub use dx_process::{
    BAZEL_SETTINGS, CLIPPY_DIAGNOSTICS_FLAG, RUSTC_DIAGNOSTICS_FLAG, head_settings,
};
pub use generate::{
    GENERATE_ENV_INTENDED, GENERATE_ENV_MODE, GENERATE_ENV_SCOPE, generate_package_scope,
    generate_package_scope_within, generate_scope_json, generate_scope_visits, plan_generate,
};
pub use managed::{managed_aspects, plan_managed, plan_managed_with_roots};
pub use quality::{
    Bundles, QUALITY_SET_ENV, Selection, bundle_event_key, bundles, command_aspects, plan_build,
    plan_build_with, plan_docs, plan_shared_build,
};
pub(in crate) use quality::{workflow_bazel_labels, workflow_scope_labels};
pub use registry::{Consumer, spec};
pub use run_deploy::{
    plan_deploy_build, plan_deploy_run, plan_run, plan_run_build, plan_run_targets, shell_join,
    shell_quote,
};
pub use run_temp::{
    bep_path, clean_for_stop, create_run_temp_dir, intended_path, patch_path, remove_on_stop,
    remove_stale_run_dirs, results_path, run_id,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
pub use workflow::{WorkflowVerb, plan_workflow, workflow_protected};

pub(in crate) const BEP_FLAG_NAME: &str = "build_event_json_file";

pub(in crate) const BEP_PATH_CONVERSION_FLAG: &str = "--build_event_json_file_path_conversion=false";

/// The docs shard output group.
pub const DOCS_SHARD_OUTPUT_GROUP: &str = "dx_docs_shards";

/// The docs site output group.
pub const DOCS_SITE_OUTPUT_GROUP: &str = "dx_docs_sites";

/// The docs tools output group.
pub const DOCS_TOOLS_OUTPUT_GROUP: &str = "dx_docs_tools";

pub(in crate) const DOWNLOAD_ALL_FLAG: &str = "--remote_download_outputs=all";

pub(in crate) const DOWNLOAD_TOPLEVEL_FLAG: &str = "--remote_download_outputs=toplevel";

pub(in crate) const KEEP_GOING_FLAG: &str = "--keep_going";

/// The link request output group.
pub const LINK_REQUEST_OUTPUT_GROUP: &str = "dx_link_requests";

/// The output group.
pub const OUTPUT_GROUP: &str = "dx_results";

static PATTERN_DIR: OnceLock<PathBuf> = OnceLock::new();

const PATTERN_FILE_BYTES: usize = 4096;

const PATTERN_FILE_VERBS: [&str; 3] = ["build", "test", "coverage"];

const RULES_DX: &str = "rules_dx";

static RULES_DX_REPO: OnceLock<String> = OnceLock::new();

static RUST_SETTINGS: OnceLock<bool> = OnceLock::new();

/// The skip incompatible flag.
pub const SKIP_INCOMPATIBLE_FLAG: &str = "--skip_incompatible_explicit_targets";

/// The skip output group.
pub const SKIP_OUTPUT_GROUP: &str = "dx_skips";

const UPSTREAM_SETTINGS: [&str; 2] = [
    "--@rules_rust//rust/settings:clippy_output_diagnostics=true",
    "--@rules_rust//rust/settings:rustc_output_diagnostics=true",
];

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
/// The build plan type.
pub struct BuildPlan {
    /// The argv.
    pub argv: Vec<String>,
    /// The summary.
    pub summary: String,
}

/// Bazel argv.
#[inline]
pub fn bazel_argv(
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
        guards.push(ProtectedFlag {
            name: "target_pattern_file".to_owned(),
            required: None,
            allowed: Vec::new(),
        });
    }
    bazel_argv_in(
        rules_dx_repo(),
        bazel_command,
        user_options,
        &required,
        &guards,
        pattern_labels,
        startup_options,
        rust_settings(),
    )
}

#[expect(
    clippy::disallowed_methods,
    clippy::too_many_arguments,
    reason = "the argv carries no build settings; each argument is a distinct input"
)]
fn bazel_argv_in(
    repo: &str,
    bazel_command: &str,
    user_options: &[String],
    required_options: &[String],
    protected: &[ProtectedFlag],
    labels: &[String],
    startup_options: &[String],
    rust: bool,
) -> Result<Vec<String>, DxError> {
    let settings = settings_in(repo, bazel_command, rust);
    let mut required = settings.clone();
    required.extend(required_options.iter().cloned());
    let mut guards = protected.to_vec();
    let upstream: &[&str] = if settings.is_empty() {
        &[]
    } else {
        &UPSTREAM_SETTINGS
    };
    for setting in settings
        .iter()
        .map(String::as_str)
        .chain(upstream.iter().copied())
    {
        guards.push(ProtectedFlag {
            name: quality::setting_name(setting)?,
            required: Some(setting.to_owned()),
            allowed: Vec::new(),
        });
    }
    dx_process::build_workflow_argv(
        bazel_command,
        user_options,
        &required,
        &guards,
        labels,
        startup_options,
    )
}

pub(in crate) fn bep_guards() -> Vec<ProtectedFlag> {
    vec![
        ProtectedFlag {
            name: BEP_FLAG_NAME.to_owned(),
            required: None,
            allowed: Vec::new(),
        },
        ProtectedFlag {
            name: "build_event_json_file_path_conversion".to_owned(),
            required: Some(BEP_PATH_CONVERSION_FLAG.to_owned()),
            allowed: Vec::new(),
        },
        ProtectedFlag {
            name: "nobuild_event_json_file_path_conversion".to_owned(),
            required: None,
            allowed: vec!["--nobuild_event_json_file_path_conversion".to_owned()],
        },
    ]
}

pub(in crate) fn bep_options(path: &str) -> Vec<String> {
    vec![
        format!("--{BEP_FLAG_NAME}={path}"),
        BEP_PATH_CONVERSION_FLAG.to_owned(),
    ]
}

pub(in crate) fn build_mode_options(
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

pub(in crate) fn download_flag(user_options: &[String]) -> &'static str {
    let mut flag = DOWNLOAD_TOPLEVEL_FLAG;
    for option in user_options {
        match option.as_str() {
            DOWNLOAD_ALL_FLAG | "--remote_download_all" => flag = DOWNLOAD_ALL_FLAG,
            DOWNLOAD_TOPLEVEL_FLAG | "--remote_download_toplevel" => flag = DOWNLOAD_TOPLEVEL_FLAG,
            _ => {}
        }
    }
    flag
}

pub(in crate) fn download_guards() -> Vec<ProtectedFlag> {
    vec![
        ProtectedFlag {
            name: "remote_download_outputs".to_owned(),
            required: None,
            allowed: vec![
                DOWNLOAD_TOPLEVEL_FLAG.to_owned(),
                DOWNLOAD_ALL_FLAG.to_owned(),
            ],
        },
        ProtectedFlag {
            name: "remote_download_minimal".to_owned(),
            required: None,
            allowed: Vec::new(),
        },
    ]
}

#[must_use]
pub(in crate) fn preset_sets_rust_settings(workspace: &Path, repo: &str) -> bool {
    fs::read_to_string(workspace.join(dx_preset::PRESET_FILE))
        .is_ok_and(|text| dx_process::preset_sets_settings(&text, repo))
}

#[must_use]
/// Rules dx label.
#[inline]
pub fn rules_dx_label(rest: &str) -> String {
    format!("@{}//{rest}", rules_dx_repo())
}

pub(in crate) fn rules_dx_repo() -> &'static str {
    RULES_DX_REPO.get().map_or(RULES_DX, String::as_str)
}

#[must_use]
/// Rules dx repo of.
#[inline]
pub fn rules_dx_repo_of(module_text: &str) -> String {
    dx_module_bazel::rules_dx_repo_of(module_text)
}

fn rust_settings() -> bool {
    RUST_SETTINGS.get().copied().unwrap_or(true)
}

/// Set pattern dir.
#[inline]
pub fn set_pattern_dir(dir: &Path) {
    drop(PATTERN_DIR.set(dir.to_owned()));
}

/// Set rules dx repo.
#[inline]
pub fn set_rules_dx_repo(workspace: &Path) {
    drop(RULES_DX_REPO.set(dx_module_bazel::rules_dx_repo(workspace)));
}

/// Set rust settings.
#[inline]
pub fn set_rust_settings(workspace: &Path) {
    RUST_SETTINGS
        .set(preset_sets_rust_settings(workspace, rules_dx_repo()))
        .unwrap_or(());
}

#[must_use]
/// Settings for.
#[inline]
pub fn settings_for(repo: &str, bazel_command: &str) -> Vec<String> {
    settings_in(repo, bazel_command, rust_settings())
}

fn settings_in(repo: &str, bazel_command: &str, rust: bool) -> Vec<String> {
    if rust && takes_settings(bazel_command) {
        head_settings(repo)
    } else {
        Vec::new()
    }
}

#[must_use]
/// Shared settings.
#[inline]
pub fn shared_settings(bazel_command: &str) -> Vec<String> {
    settings_for(rules_dx_repo(), bazel_command)
}

fn takes_settings(bazel_command: &str) -> bool {
    dx_process::takes_shared_settings(bazel_command) || matches!(bazel_command, "fetch" | "vendor")
}

fn target_pattern_file<'a>(
    dir: Option<&Path>,
    bazel_command: &str,
    required_options: &'a [String],
    labels: &'a [String],
) -> Result<(Cow<'a, [String]>, &'a [String]), DxError> {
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
mod tests {
    use super::{
        BAZEL_SETTINGS, bazel_argv_in, preset_sets_rust_settings, rules_dx_label, rules_dx_repo_of,
        settings_for, target_pattern_file,
    };
    use std::fs;

    #[test]
    fn a_long_label_list_goes_through_a_target_pattern_file() {
        let dir = tempfile::tempdir().expect("tempdir");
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
        let argv = bazel_argv_in("rules_dx", "build", &[], &[], &[], &[], &[], true).expect("plan");
        for setting in BAZEL_SETTINGS {
            assert!(
                argv.contains(&setting.to_owned()),
                "{setting} missing from {argv:?}"
            );
        }
        let conflicting = vec!["--@rules_dx//config:clippy_output_diagnostics=false".to_owned()];
        let error = bazel_argv_in("rules_dx", "build", &conflicting, &[], &[], &[], &[], true)
            .expect_err("conflict");
        assert!(error.message().starts_with("conflicting_option: --"));
    }

    #[test]
    fn a_workspace_without_rust_gets_no_rust_settings() {
        for preset in [None, Some(preset_with(&[])), Some(preset_with(&["python"]))] {
            let dir = workspace(preset.as_deref());
            assert!(!preset_sets_rust_settings(dir.path(), "rules_dx"));
        }
        let argv =
            bazel_argv_in("rules_dx", "build", &[], &[], &[], &[], &[], false).expect("plan");
        assert!(
            !argv.iter().any(|arg| arg.contains("output_diagnostics")),
            "{argv:?}"
        );
        let user = vec!["--@rules_dx//config:clippy_output_diagnostics=false".to_owned()];
        let user_argv =
            bazel_argv_in("rules_dx", "build", &user, &[], &[], &[], &[], false).expect("plan");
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
        let mut labels: Vec<String> = (0_u32..400_u32)
            .map(|n| format!("//pkg{n}:target"))
            .collect();
        labels.push("-//pkg0:target".to_owned());
        labels
    }

    fn preset_with(families: &[&str]) -> String {
        let mut text = dx_preset::render_with("rules_dx", Some(true));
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
        let plan =
            |user: &[String]| bazel_argv_in("my_dx", "build", user, &[], &[], &[], &[], true);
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
        let dir = tempfile::tempdir().expect("tempdir");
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

    fn workspace(preset: Option<&str>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        if let Some(text) = preset {
            let path = dir.path().join(dx_preset::PRESET_FILE);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, text).expect("write preset");
        }
        dir
    }
}
