use dx_error::DxError;
use dx_process::{
    ArgvPolicy, ProtectedFlag, Scope, describe_scope, operation_summary, redact_url_credentials,
};

use super::{
    BuildPlan, DOCS_SHARD_OUTPUT_GROUP, DOCS_SITE_OUTPUT_GROUP, DOCS_TOOLS_OUTPUT_GROUP,
    KEEP_GOING_FLAG, LINK_REQUEST_OUTPUT_GROUP, OUTPUT_GROUP, REPORT_DOWNLOAD_REGEX_FLAGS,
    SKIP_INCOMPATIBLE_FLAG, SKIP_OUTPUT_GROUP, bep_guards, bep_options,
    checks_with_coverage_download_options, dev_argv, download_flag, download_guards,
    registry::docs_aspects,
    results_group, rules_dx_label, with_global_policy,
    workflow::{
        COVERAGE_ALL_TARGETS_FLAG, COVERAGE_BUILT_GROUP_FLAG, coverage_guards, coverage_options,
    },
};
use crate::args::{Command, WorkflowVerb};
use crate::platform;
use crate::resolve::ResolvedScope;
use crate::resolve::exclude;
use alloc::collections::BTreeSet;
use core::mem;
use dx_shim::protocol;

#[derive(Debug, Clone, Copy, Default)]
pub struct Selection<'sel> {
    pub checks: &'sel [String],
    pub online: bool,
    pub unsafe_fixes: bool,
}

enum Pending {
    Env(String),
    Keyed(String),
    None,
    Secret,
}

pub const QUALITY_COMMANDS: [Command; 3] = [Command::Format, Command::Lint, Command::Typecheck];

fn shaped_options(group: &str, bazel_options: &[String], bep_path: &str) -> Vec<String> {
    let mut required = vec![
        format!("--output_groups={group}"),
        download_flag(bazel_options).to_owned(),
        KEEP_GOING_FLAG.to_owned(),
    ];
    required.extend(bep_options(bep_path));
    required
}

#[inline]
pub fn protected_flags(required: &[String]) -> Result<Vec<ProtectedFlag>, DxError> {
    let keep_going = required
        .iter()
        .find(|option| option.as_str() == KEEP_GOING_FLAG)
        .cloned()
        .ok_or_else(|| dx_process::invalid_required_option("keep_going"))?;
    let mut protected = vec![
        ProtectedFlag::new(Vec::new(), "aspects".to_owned(), None),
        ProtectedFlag::new(Vec::new(), "output_groups".to_owned(), None),
        ProtectedFlag::new(Vec::new(), "keep_going".to_owned(), Some(keep_going)),
        ProtectedFlag::new(Vec::new(), "nokeep_going".to_owned(), None),
    ];
    protected.extend(bep_guards());
    protected.extend(download_guards());
    Ok(protected)
}

pub(crate) fn workflow_scope_labels(resolved: &ResolvedScope) -> (Scope, Vec<String>) {
    if resolved.targets.is_empty() {
        (Scope::Repository, vec![describe_scope(&Scope::Repository)])
    } else {
        (resolved.scope.clone(), resolved.targets.clone())
    }
}

pub(crate) fn workflow_bazel_labels(resolved: &ResolvedScope) -> (Scope, Vec<String>) {
    let (scope, labels) = workflow_scope_labels(resolved);
    if resolved.targets.is_empty() {
        (scope, labels)
    } else {
        (scope, exclude::bazel_labels(resolved))
    }
}

#[inline]
pub fn plan_build(
    command: Command,
    resolved: &ResolvedScope,
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
) -> Result<BuildPlan, DxError> {
    plan_build_with(
        command,
        resolved,
        bazel_options,
        bep_path,
        startup_options,
        Selection::default(),
    )
}

#[inline]
pub fn plan_build_with(
    command: Command,
    resolved: &ResolvedScope,
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
    selection: Selection<'_>,
) -> Result<BuildPlan, DxError> {
    with_global_policy(|policy| {
        plan_build_under(
            policy,
            command,
            resolved,
            bazel_options,
            bep_path,
            startup_options,
            selection,
        )
    })
}

#[inline]
pub(crate) fn plan_build_under(
    policy: ArgvPolicy<'_>,
    command: Command,
    resolved: &ResolvedScope,
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
    selection: Selection<'_>,
) -> Result<BuildPlan, DxError> {
    let required = selected_options(bazel_options, bep_path, selection);
    shaped_plan(
        policy,
        command,
        resolved,
        bazel_options,
        startup_options,
        &required,
        selection.checks,
    )
}

#[must_use]
#[inline]
pub fn host_platform_key() -> Option<String> {
    if cfg!(test) {
        return Some("linux_x86_64".to_owned());
    }
    let (os, arch) = protocol::host_platform();
    platform::platform_key(os, arch).map(str::to_owned)
}

#[inline]
pub fn plan_shared_build(
    resolved: &ResolvedScope,
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
    selection: Selection<'_>,
) -> Result<BuildPlan, DxError> {
    let required = selected_options(bazel_options, bep_path, selection);
    with_global_policy(|policy| {
        shaped_plan(
            policy,
            Command::Check,
            resolved,
            bazel_options,
            startup_options,
            &required,
            selection.checks,
        )
    })
}

#[inline]
pub fn plan_checks_with_tests(
    tests: Command,
    resolved: &ResolvedScope,
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
    selection: Selection<'_>,
) -> Result<BuildPlan, DxError> {
    let mut required = selected_options(bazel_options, bep_path, selection);
    if tests == Command::Coverage {
        required.retain(|option| option != download_flag(bazel_options));
        required.extend(checks_with_coverage_download_options(bazel_options));
        required.extend(coverage_options());
        required.push(COVERAGE_BUILT_GROUP_FLAG.to_owned());
    } else {
        required.extend(REPORT_DOWNLOAD_REGEX_FLAGS.map(str::to_owned));
    }
    with_global_policy(|policy| {
        shaped_plan(
            policy,
            tests,
            resolved,
            bazel_options,
            startup_options,
            &required,
            selection.checks,
        )
    })
}

fn selected_options(
    bazel_options: &[String],
    bep_path: &str,
    selection: Selection<'_>,
) -> Vec<String> {
    let results = results_group(selection.unsafe_fixes);
    let mut groups = format!("{results},{SKIP_OUTPUT_GROUP}");
    if selection.online {
        groups.push(',');
        groups.push_str(LINK_REQUEST_OUTPUT_GROUP);
    }
    shaped_options(&groups, bazel_options, bep_path)
}

#[inline]
pub fn plan_docs(
    resolved: &ResolvedScope,
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
    languages: &BTreeSet<&str>,
) -> Result<BuildPlan, DxError> {
    let aspects: Vec<String> = docs_aspects(languages)
        .iter()
        .map(|aspect| rules_dx_label(aspect))
        .collect();
    let groups = format!(
        "{OUTPUT_GROUP},{DOCS_SITE_OUTPUT_GROUP},{DOCS_SHARD_OUTPUT_GROUP},{DOCS_TOOLS_OUTPUT_GROUP},dx_docs_tool_files"
    );
    let mut required = shaped_options(&groups, bazel_options, bep_path);
    required.insert(0, format!("--aspects={}", aspects.join(",")));
    with_global_policy(|policy| {
        shaped_plan(
            policy,
            Command::Docs,
            resolved,
            bazel_options,
            startup_options,
            &required,
            &[rules_dx_label(dx_families::repo_relative(
                dx_families::DOCS_SCOPE_TOOLS,
            ))],
        )
    })
}

fn shaped_plan(
    policy: ArgvPolicy<'_>,
    command: Command,
    resolved: &ResolvedScope,
    bazel_options: &[String],
    startup_options: &[String],
    required: &[String],
    extra_labels: &[String],
) -> Result<BuildPlan, DxError> {
    let mut protected = protected_flags(required)?;
    let (scope, mut labels) = workflow_bazel_labels(resolved);
    labels.extend(extra_labels.iter().cloned());
    let mut options = vec![SKIP_INCOMPATIBLE_FLAG.to_owned()];
    let verb = command.workflow_verb();
    if verb == Some(WorkflowVerb::Coverage) {
        protected.extend(coverage_guards());
    }
    if verb == Some(WorkflowVerb::Test) {
        options.push(COVERAGE_ALL_TARGETS_FLAG.to_owned());
    }
    options.extend(bazel_options.iter().cloned());
    let argv = dev_argv(
        policy,
        verb.map_or("build", WorkflowVerb::bazel_command),
        &options,
        required,
        &protected,
        &labels,
        startup_options,
    )?;
    let summary = operation_summary(command.name(), "analysis", &scope);
    Ok(BuildPlan { argv, summary })
}

const fn provenance_secret_names() -> &'static [&'static str] {
    &[
        "password",
        "passwd",
        "token",
        "secret",
        "apikey",
        "api_key",
        "credential",
        "auth",
        "private_key",
        "oauth",
        "header",
    ]
}

const fn provenance_env_names() -> &'static [&'static str] {
    &[
        "action_env",
        "host_action_env",
        "test_env",
        "repo_env",
        "client_env",
    ]
}

const fn provenance_keyed_names() -> &'static [&'static str] {
    &["define", "build_metadata"]
}

fn secret_key(name: &str) -> bool {
    let normalized = name.to_lowercase().replace(['-', '.'], "_");
    normalized.split('_').any(|segment| {
        let word = segment.strip_suffix('s').unwrap_or(segment);
        [segment, word].iter().any(|candidate| {
            matches!(*candidate, "key" | "pat") || provenance_secret_names().contains(candidate)
        })
    })
}

fn embedded_secret(text: &str) -> bool {
    text.match_indices('=').any(|(at, _)| {
        let head = text.get(..at).unwrap_or_default();
        let start = head
            .rfind(|letter: char| {
                !(letter.is_ascii_alphanumeric() || matches!(letter, '_' | '.' | '-'))
            })
            .map_or(0, |index| index.saturating_add(1));
        let key = head.get(start..).unwrap_or_default();
        let key_second = key
            .strip_prefix("--")
            .or_else(|| key.strip_prefix("-D"))
            .or_else(|| key.strip_prefix('-'))
            .unwrap_or(key);
        !key_second.is_empty() && secret_key(key_second)
    })
}

fn starlark_target(name: &str) -> Option<&str> {
    let rest = match name.strip_prefix("no") {
        Some(rest) if rest.starts_with("//") || rest.starts_with('@') => rest,
        _ => name,
    };
    if !(rest.starts_with("//") || rest.starts_with('@')) {
        return None;
    }
    Some(rest.rsplit([':', '/']).next().unwrap_or(rest))
}

fn provenance_option_name(option: &str) -> &str {
    let bare = option.strip_prefix("--").unwrap_or(option);
    bare.split('=').next().unwrap_or(bare)
}

fn env_assignment(value: &str) -> String {
    match value.split_once('=') {
        Some((name, _)) => format!("{name}=(value)"),
        None => value.to_owned(),
    }
}

fn keyed_secret(assignment: &str) -> bool {
    assignment
        .split_once('=')
        .is_some_and(|(key, _)| secret_key(key))
}

#[must_use]
#[inline]
pub fn partition_provenance_options(options: &[String]) -> (Vec<String>, Vec<String>) {
    let mut safe = Vec::new();
    let mut withheld = Vec::new();
    let mut pending = Pending::None;
    for option in options {
        match mem::replace(&mut pending, Pending::None) {
            Pending::Secret if !option.starts_with('-') => {
                withheld.push("(value)".to_owned());
                continue;
            }
            Pending::Env(name) if !option.starts_with('-') => {
                withheld.push(format!("--{name} {}", env_assignment(option)));
                continue;
            }
            Pending::Keyed(name) if !option.starts_with('-') => {
                if keyed_secret(option) {
                    withheld.push(format!("--{name} {}", env_assignment(option)));
                } else {
                    safe.push(format!("--{name}"));
                    safe.push(redact_url_credentials(option));
                }
                continue;
            }
            Pending::Env(name) | Pending::Keyed(name) => safe.push(format!("--{name}")),
            Pending::None | Pending::Secret => {}
        }
        let name = provenance_option_name(option).to_lowercase();
        if provenance_env_names().contains(&name.as_str()) {
            match option.split_once('=') {
                Some((flag, value)) if value.contains('=') => {
                    withheld.push(format!("{flag}={}", env_assignment(value)));
                }
                Some(_) => safe.push(redact_url_credentials(option)),
                None => pending = Pending::Env(name),
            }
            continue;
        }
        if provenance_keyed_names().contains(&name.as_str()) {
            match option.split_once('=') {
                Some((flag, value)) if keyed_secret(value) => {
                    withheld.push(format!("{flag}={}", env_assignment(value)));
                }
                Some(_) => safe.push(redact_url_credentials(option)),
                None => pending = Pending::Keyed(name),
            }
            continue;
        }
        if let Some(target) = starlark_target(&name) {
            let value_secret = option
                .split_once('=')
                .is_some_and(|(_, value)| embedded_secret(value));
            if secret_key(target) || value_secret {
                withheld.push(format!("--{}", provenance_option_name(option)));
            } else {
                safe.push(redact_url_credentials(option));
            }
            continue;
        }
        let secret = provenance_secret_names()
            .iter()
            .any(|secret| name == *secret || name.ends_with(&format!("_{secret}")));
        if !secret {
            if !option.starts_with("--") {
                if embedded_secret(option) {
                    withheld.push("(value)".to_owned());
                } else {
                    safe.push(redact_url_credentials(option));
                }
            } else if option
                .split_once('=')
                .is_some_and(|(_, value)| embedded_secret(value))
            {
                withheld.push(format!("--{}", provenance_option_name(option)));
            } else {
                safe.push(redact_url_credentials(option));
            }
            continue;
        }
        withheld.push(format!("--{}", provenance_option_name(option)));
        if !option.contains('=') {
            pending = Pending::Secret;
        }
    }
    if let Pending::Env(name) | Pending::Keyed(name) = pending {
        safe.push(format!("--{name}"));
    }
    (safe, withheld)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::BAZEL_SETTINGS;
    use crate::plan::resolved;
    use crate::plan::workflow::{
        COVERAGE_COMBINED_REPORT_FLAG, COVERAGE_SOURCES_GROUP_FLAG, coverage_sources_aspect_flag,
    };
    use crate::plan::{
        CHECK_DOWNLOAD_REGEX_FLAG, DOWNLOAD_ALL_FLAG, DOWNLOAD_MINIMAL_FLAG, DOWNLOAD_TOPLEVEL_FLAG,
    };
    use crate::resolve::{FakeQuery, resolve, tree};
    use dx_error::ErrorKind;
    use dx_process::rc::BazelRcPolicy;
    use dx_testing::cli::{graph_rule, graph_stdout, strings};
    use std::fs;

    #[test]
    fn partition_provenance_options_cases() {
        let cases: &[(&[&str], &[&str], &[&str])] = &[
            (
                &["--define=API_TOKEN=hunter2"],
                &[],
                &["--define=API_TOKEN=(value)"],
            ),
            (
                &["--define", "API_TOKEN=hunter2"],
                &[],
                &["--define API_TOKEN=(value)"],
            ),
            (
                &["--define=DB_PASSWORD=hunter2"],
                &[],
                &["--define=DB_PASSWORD=(value)"],
            ),
            (
                &["--define=AWS_SECRET_ACCESS_KEY=hunter2"],
                &[],
                &["--define=AWS_SECRET_ACCESS_KEY=(value)"],
            ),
            (
                &["--define=GH_PAT=hunter2"],
                &[],
                &["--define=GH_PAT=(value)"],
            ),
            (&["--copt=-DAPI_KEY=hunter2"], &[], &["--copt"]),
            (
                &["--host_jvm_args=-Dauth.token=hunter2"],
                &[],
                &["--host_jvm_args"],
            ),
            (&["--test_arg=--token=hunter2"], &[], &["--test_arg"]),
            (&["--copt", "-DAPI_KEY=hunter2"], &["--copt"], &["(value)"]),
            (
                &["--host_jvm_args=-Dfile.encoding=UTF-8"],
                &["--host_jvm_args=-Dfile.encoding=UTF-8"],
                &[],
            ),
            (&["--copt=-DNDEBUG"], &["--copt=-DNDEBUG"], &[]),
            (&["--config=ci"], &["--config=ci"], &[]),
            (&["--cpu", "k8"], &["--cpu", "k8"], &[]),
            (
                &["--remote_cache=grpcs://cache.example/x"],
                &["--remote_cache=grpcs://cache.example/x"],
                &[],
            ),
            (&["--define=version=1.2"], &["--define=version=1.2"], &[]),
            (
                &["--define", "version=1.2"],
                &["--define", "version=1.2"],
                &[],
            ),
            (
                &["--define=DB=postgres://u:hunter2@h"],
                &["--define=DB=postgres://(credentials)@h"],
                &[],
            ),
            (
                &["--build_metadata=AUTH_TOKEN=hunter2"],
                &[],
                &["--build_metadata=AUTH_TOKEN=(value)"],
            ),
            (&["--//pkg:token=hunter2"], &[], &["--//pkg:token"]),
            (&["--@repo//:secret=hunter2"], &[], &["--@repo//:secret"]),
            (
                &["--@repo//pkg:api-token=hunter2"],
                &[],
                &["--@repo//pkg:api-token"],
            ),
            (&["--//pkg/token=hunter2"], &[], &["--//pkg/token"]),
            (&["--no//pkg:token"], &[], &["--no//pkg:token"]),
            (
                &["--//pkg:token", "//target"],
                &["//target"],
                &["--//pkg:token"],
            ),
            (
                &["--@rules_dx//config:workspace=//consumer:policy"],
                &["--@rules_dx//config:workspace=//consumer:policy"],
                &[],
            ),
            (
                &["--@rules_dx//config:validate=false"],
                &["--@rules_dx//config:validate=false"],
                &[],
            ),
            (
                &["--remote_header=A=Bearer hunter2"],
                &[],
                &["--remote_header"],
            ),
            (
                &["--bes_header", "x=hunter2"],
                &[],
                &["--bes_header", "(value)"],
            ),
            (
                &["--action_env=API_KEY=hunter2"],
                &[],
                &["--action_env=API_KEY=(value)"],
            ),
            (
                &["--test_env", "DB=hunter2"],
                &[],
                &["--test_env DB=(value)"],
            ),
            (&["--repo_env=HOME"], &["--repo_env=HOME"], &[]),
            (
                &["--remote_cache=grpcs://ci:hunter2@cache.example"],
                &["--remote_cache=grpcs://(credentials)@cache.example"],
                &[],
            ),
            (&["--token=abc"], &[], &["--token"]),
            (&["--token=abc", "//target"], &["//target"], &["--token"]),
            (&["--token", "--config=ci"], &["--config=ci"], &["--token"]),
            (&["--define", "--token=abc"], &["--define"], &["--token"]),
            (
                &["--action_env", "--config=ci"],
                &["--action_env", "--config=ci"],
                &[],
            ),
            (&["--//pkg:env=API_KEY=hunter2"], &[], &["--//pkg:env"]),
            (&["--define"], &["--define"], &[]),
        ];
        for &(input, want_safe, want_withheld) in cases {
            let options: Vec<String> = input.iter().map(|word| (*word).to_owned()).collect();
            let (safe, withheld) = partition_provenance_options(&options);
            assert_eq!(&safe, want_safe, "safe for {input:?}");
            assert_eq!(&withheld, want_withheld, "withheld for {input:?}");
            let all = format!("{safe:?}{withheld:?}");
            assert!(!all.contains("hunter2"), "{input:?}: {all}");
        }
    }

    #[test]
    fn quality_builds_keep_the_build_configuration() {
        let user = strings(&["--config=ci"]);
        for command in [Command::Lint, Command::Format, Command::Typecheck] {
            let argv = plan_build(command, &resolved(&[]), &user, "out/bep.json", &[])
                .expect("build")
                .argv;
            let settings: Vec<&str> = argv
                .iter()
                .map(String::as_str)
                .filter(|arg| arg.starts_with("--@"))
                .collect();
            assert_eq!(settings, BAZEL_SETTINGS, "{command:?}");
        }
    }

    #[test]
    fn a_shared_build_has_the_flags_of_one_command_and_builds_the_selected_checks() {
        let checks = strings(&["//pkg:lib.format", "//pkg:lib.lint"]);
        let user = strings(&["--config=ci"]);
        let selection = Selection {
            checks: &checks,
            unsafe_fixes: true,
            ..Selection::default()
        };
        let scope = resolved(&["//pkg:lib"]);
        let shared = plan_shared_build(&scope, &user, "out/bep.json", &[], selection)
            .expect("shared plan")
            .argv;
        assert!(shared.ends_with(&strings(&[
            "//pkg:lib",
            "//pkg:lib.format",
            "//pkg:lib.lint"
        ])));
        for command in QUALITY_COMMANDS {
            let alone = plan_build_with(command, &scope, &user, "out/bep.json", &[], selection)
                .expect("plan");
            assert_eq!(alone.argv, shared, "{command:?}");
            assert_eq!(
                alone.summary,
                format!("Running {} analysis for //pkg:lib", command.name())
            );
        }
    }

    #[test]
    fn checks_with_tests_build_what_the_checks_build_and_run_every_test() {
        let sources_aspect = coverage_sources_aspect_flag();
        let covered = [
            "coverage",
            DOWNLOAD_MINIMAL_FLAG,
            REPORT_DOWNLOAD_REGEX_FLAGS[0],
            REPORT_DOWNLOAD_REGEX_FLAGS[1],
            CHECK_DOWNLOAD_REGEX_FLAG,
            COVERAGE_COMBINED_REPORT_FLAG,
            COVERAGE_ALL_TARGETS_FLAG,
            &sources_aspect,
            COVERAGE_SOURCES_GROUP_FLAG,
            COVERAGE_BUILT_GROUP_FLAG,
        ];
        let tested = [
            "test",
            COVERAGE_ALL_TARGETS_FLAG,
            REPORT_DOWNLOAD_REGEX_FLAGS[0],
            REPORT_DOWNLOAD_REGEX_FLAGS[1],
        ];
        let user = strings(&["--config=ci"]);
        let scope = resolved(&["//..."]);
        let checks = plan_shared_build(&scope, &user, "out/bep.json", &[], Selection::default())
            .expect("checks")
            .argv;
        for (tests, adds, drops) in [
            (Command::Test, &tested[..], &["build"][..]),
            (
                Command::Coverage,
                &covered,
                &["build", DOWNLOAD_TOPLEVEL_FLAG],
            ),
        ] {
            let joined = plan_checks_with_tests(
                tests,
                &scope,
                &user,
                "out/bep.json",
                &[],
                Selection::default(),
            )
            .expect("checks with tests")
            .argv;
            let without = |argv: &[String], other: &[String]| -> Vec<String> {
                argv.iter()
                    .filter(|arg| !other.contains(arg))
                    .cloned()
                    .collect()
            };
            assert_eq!(without(&joined, &checks), adds);
            assert_eq!(without(&checks, &joined), drops);
        }
    }

    #[test]
    fn checks_with_coverage_download_every_file_of_the_output_groups_dx_reads() {
        let argv = plan_checks_with_tests(
            Command::Coverage,
            &resolved(&["//..."]),
            &[],
            "out/bep.json",
            &[],
            Selection {
                online: true,
                ..Selection::default()
            },
        )
        .expect("plan")
        .argv;
        let downloaded: Vec<regex::Regex> = argv
            .iter()
            .filter_map(|arg| arg.strip_prefix("--remote_download_regex="))
            .map(|pattern| regex::Regex::new(&format!("^(?:{pattern})$")).expect("pattern"))
            .collect();
        let listed = dx_testing::read_runfiles(
            &std::env::var("DX_OUTPUT_GROUP_FILES").expect("DX_OUTPUT_GROUP_FILES"),
        );
        let files: Vec<(&str, &str)> = listed
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        let groups = argv
            .iter()
            .filter(|arg| *arg != COVERAGE_BUILT_GROUP_FLAG)
            .filter_map(|arg| arg.strip_prefix("--output_groups="))
            .flat_map(|names| names.split(','))
            .map(|name| name.trim_start_matches('+'));
        for group in groups {
            let paths: Vec<&str> = files
                .iter()
                .filter(|(name, _)| *name == group)
                .map(|(_, path)| *path)
                .collect();
            assert!(!paths.is_empty(), "no file in {group}: {listed}");
            for path in paths {
                assert!(
                    downloaded.iter().any(|pattern| pattern.is_match(path)),
                    "{group}: {path} stays in the remote cache"
                );
            }
        }
    }

    #[test]
    fn checks_with_coverage_keep_the_users_download_mode_and_guard_the_coverage_options() {
        let plan = |option: &str| {
            plan_checks_with_tests(
                Command::Coverage,
                &resolved(&["//..."]),
                &strings(&[option]),
                "out/bep.json",
                &[],
                Selection::default(),
            )
        };
        let argv = plan("--remote_download_all").expect("plan").argv;
        assert!(argv.contains(&DOWNLOAD_ALL_FLAG.to_owned()), "{argv:?}");
        assert!(
            !argv.contains(&DOWNLOAD_MINIMAL_FLAG.to_owned()),
            "{argv:?}"
        );
        for conflicting in ["--build_tests_only", "--combined_report=none"] {
            let error = plan(conflicting).expect_err(conflicting);
            assert_eq!(error.kind(), ErrorKind::Usage, "{conflicting}");
        }
    }

    #[test]
    fn online_adds_the_link_request_output_group() {
        let build = |online| {
            plan_build_with(
                Command::Lint,
                &resolved(&["//pkg:lib"]),
                &[],
                "bep.json",
                &[],
                Selection {
                    online,
                    ..Selection::default()
                },
            )
            .expect("plan")
            .argv
        };
        assert!(
            build(true)
                .contains(&"--output_groups=dx_results,dx_skips,dx_link_requests".to_owned())
        );
        assert!(build(false).contains(&"--output_groups=dx_results,dx_skips".to_owned()));
    }

    #[test]
    fn unsafe_fixes_change_only_the_results_group() {
        let user = strings(&["--config=ci"]);
        let rc = BazelRcPolicy::hermetic();
        let policy = ArgvPolicy::new(&rc);
        for command in [Command::Lint, Command::Format, Command::Typecheck] {
            let build = |unsafe_fixes| {
                plan_build_under(
                    policy,
                    command,
                    &resolved(&["//pkg:lib"]),
                    &user,
                    "/tmp/bep.json",
                    &[],
                    Selection {
                        unsafe_fixes,
                        ..Selection::default()
                    },
                )
                .expect("plan")
                .argv
            };
            let (safe, with_unsafe) = (build(false), build(true));
            assert_eq!(safe.len(), with_unsafe.len(), "{command:?}");
            let changed: Vec<(&str, &str)> = safe
                .iter()
                .zip(&with_unsafe)
                .filter(|(before, after)| before != after)
                .map(|(before, after)| (before.as_str(), after.as_str()))
                .collect();
            assert_eq!(
                changed,
                [(
                    "--output_groups=dx_results,dx_skips",
                    "--output_groups=dx_results_unsafe,dx_skips",
                )],
                "{command:?}"
            );
        }
    }

    #[test]
    fn protected_flags_reject_miswired_required_and_settings() {
        let mut required = selected_options(&[], "out/bep.json", Selection::default());
        required.retain(|option| option.as_str() != KEEP_GOING_FLAG);
        let err = protected_flags(&required).expect_err("missing keep_going");
        assert!(
            err.kind() == ErrorKind::Failure,
            "missing keep_going produced {err:?}"
        );
    }

    #[test]
    fn lint_plan_argv_places_required_after_user_options() {
        let plan = plan_build(
            Command::Lint,
            &resolved(&[]),
            &strings(&["--jobs=4", "--config=x"]),
            "out/bep.json",
            &[],
        )
        .expect("plan");
        let position = |flag: &str| {
            plan.argv
                .iter()
                .position(|arg| arg == flag)
                .unwrap_or_else(|| panic!("{flag} missing: {plan:?}"))
        };
        let user = position("--config=x").max(position("--jobs=4"));
        for required in [
            DOWNLOAD_TOPLEVEL_FLAG,
            "--build_event_binary_file_path_conversion=false",
            "--@rules_dx//config:clippy_output_diagnostics=true",
            "--@rules_dx//config:rustc_output_diagnostics=true",
            "--output_groups=dx_results,dx_skips",
            "--keep_going",
            "--build_event_binary_file=out/bep.json",
        ] {
            assert!(user < position(required), "{required}: {plan:?}");
        }
        assert!(position("build") < user, "{plan:?}");
        assert_eq!(plan.argv.last().map(String::as_str), Some("//..."));
        assert_eq!(plan.summary, "Running lint analysis for //...");
    }

    #[test]
    fn format_plan_lets_user_override_incompatible_skip() {
        let plan = plan_build(
            Command::Format,
            &resolved(&["//a:x"]),
            &strings(&["--noskip_incompatible_explicit_targets"]),
            "out/bep.json",
            &[],
        )
        .expect("plan");
        let position = |flag: &str| {
            plan.argv
                .iter()
                .position(|arg| arg == flag)
                .unwrap_or_else(|| panic!("{flag} missing: {plan:?}"))
        };
        let dx_flag = position("--skip_incompatible_explicit_targets");
        let user_flag = position("--noskip_incompatible_explicit_targets");
        let label = position("//a:x");
        assert!(dx_flag < user_flag, "dx flag precedes override: {plan:?}");
        assert!(user_flag < label, "override precedes labels: {plan:?}");
    }

    #[test]
    fn explicit_targets_replace_repository_scope() {
        let plan = plan_build(
            Command::Lint,
            &resolved(&["//a:one", "//b/..."]),
            &[],
            "out/bep.json",
            &[],
        )
        .expect("plan");
        let argv: Vec<&str> = plan.argv.iter().map(String::as_str).collect();
        assert_eq!(argv[argv.len() - 2..], ["//a:one", "//b/..."]);
        assert_eq!(plan.summary, "Running lint analysis for //a:one //b/...");
    }

    #[test]
    fn resolved_owners_render_sorted_owners_in_summary() {
        let scope = ResolvedScope {
            scope: Scope::ResolvedOwners(strings(&["//a:a", "//b:b"])),
            targets: strings(&["//a:a", "//b:b"]),
            excluded: Vec::new(),
            kept: Vec::new(),
        };
        let plan = plan_build(Command::Lint, &scope, &[], "out/bep.json", &[]).expect("plan");
        let argv: Vec<&str> = plan.argv.iter().map(String::as_str).collect();
        assert_eq!(argv[argv.len() - 2..], ["//a:a", "//b:b"]);
        assert_eq!(plan.summary, "Running lint analysis for //a:a //b:b");
    }

    #[test]
    fn shuffled_query_orders_yield_identical_build_argv() {
        let scratch = dx_test_scratch::tempdir("dx-quality-query-order-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("pkg")).expect("pkg dir");
        fs::write(root.join("pkg/BUILD.bazel"), "").expect("BUILD file");
        fs::write(root.join("pkg/a.py"), "x = 1\n").expect("source file");
        let lib = graph_rule("//pkg:lib", &["//pkg:a.py"], &[]);
        let extra = graph_rule("//pkg:extra", &["//pkg:a.py"], &[]);
        let forward = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            lib.clone(),
            extra.clone(),
        ]))]);
        let reversed = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[extra, lib]))]);
        let first = resolve(&strings(&["pkg/a.py"]), &tree(&root), &forward, &[]).expect("forward");
        let second =
            resolve(&strings(&["pkg/a.py"]), &tree(&root), &reversed, &[]).expect("reversed");
        assert_eq!(first.targets, second.targets);
        assert_eq!(first.targets, strings(&["//pkg:extra", "//pkg:lib"]));
        let first_plan =
            plan_build(Command::Lint, &first, &[], "out/bep.json", &[]).expect("forward plan");
        let second_plan =
            plan_build(Command::Lint, &second, &[], "out/bep.json", &[]).expect("reversed plan");
        assert_eq!(first_plan.argv, second_plan.argv);
    }

    #[test]
    fn keep_going_repetition_is_accepted() {
        let plan = plan_build(
            Command::Lint,
            &resolved(&[]),
            &strings(&["--keep_going"]),
            "out/bep.json",
            &[],
        )
        .expect("plan");
        assert!(plan.argv.iter().any(|arg| arg == "--keep_going"));
    }

    #[test]
    fn consumer_policy_selection_reaches_bazel() {
        let selection = "--@rules_dx//config:workspace=//consumer:policy";
        let plan = plan_build(
            Command::Lint,
            &resolved(&[]),
            &strings(&[selection]),
            "out/bep.json",
            &[],
        )
        .expect("plan");
        assert_eq!(
            plan.argv.iter().filter(|arg| *arg == selection).count(),
            1,
            "the consumer policy selection passes through once: {plan:?}"
        );
    }

    #[test]
    fn docs_plan_adds_the_site_group_and_protects_output_groups() {
        let plan = plan_docs(
            &resolved(&[]),
            &[],
            "out/bep.json",
            &[],
            &BTreeSet::from(["go"]),
        )
        .expect("plan");
        let argv: Vec<&str> = plan.argv.iter().map(String::as_str).collect();
        assert!(
            argv.iter().any(|arg| arg.starts_with(
                "--aspects=@rules_dx//tools/docs:aspect.bzl%real_docs_aspect,@rules_dx//tools/docs/"
            )),
            "{argv:?}"
        );
        assert!(
            argv.contains(&"--output_groups=dx_results,dx_docs_sites,dx_docs_shards,dx_docs_tools,dx_docs_tool_files"),
            "{argv:?}"
        );
        assert!(
            !argv.iter().any(|arg| arg.starts_with("--output_groups=+")),
            "{argv:?}"
        );
        assert!(
            argv.contains(&"--build_event_binary_file=out/bep.json"),
            "{argv:?}"
        );
        assert_eq!(argv[argv.len() - 2], "//...");
        assert!(argv[argv.len() - 1].ends_with("//tools/docs/site/mdbook:scope_tools"));
        let err = plan_docs(
            &resolved(&[]),
            &strings(&["--output_groups=other"]),
            "out/bep.json",
            &[],
            &BTreeSet::new(),
        )
        .expect_err("a second output group must fail");
        assert!(err.kind() == ErrorKind::Usage, "{err:?}");
    }

    #[test]
    fn conflicting_workflow_options_fail_before_execution() {
        for (command, conflicting) in [
            (Command::Lint, "--aspects=//other.bzl%aspect"),
            (Command::Lint, "--output_groups=other"),
            (Command::Lint, "--nokeep_going"),
            (Command::Lint, "--build_event_binary_file=out/other.json"),
            (Command::Lint, "--build_event_binary_file_path_conversion"),
            (
                Command::Lint,
                "--build_event_binary_file_path_conversion=true",
            ),
            (Command::Lint, "--remote_download_minimal"),
            (Command::Lint, "--remote_download_outputs=minimal"),
            (
                Command::Lint,
                "--@rules_rust//rust/settings:clippy_output_diagnostics=false",
            ),
            (
                Command::Lint,
                "--@rules_rust//rust/settings:clippy_output_diagnostics",
            ),
            (
                Command::Lint,
                "--@rules_dx//config:clippy_output_diagnostics=false",
            ),
            (
                Command::Lint,
                "--@rules_dx//config:clippy_output_diagnostics",
            ),
            (
                Command::Typecheck,
                "--@rules_rust//rust/settings:rustc_output_diagnostics=false",
            ),
            (
                Command::Typecheck,
                "--@rules_rust//rust/settings:rustc_output_diagnostics",
            ),
            (
                Command::Typecheck,
                "--@rules_dx//config:rustc_output_diagnostics=false",
            ),
            (
                Command::Typecheck,
                "--@rules_dx//config:rustc_output_diagnostics",
            ),
            (Command::Lint, "--home_rc"),
        ] {
            let err = plan_build(
                command,
                &resolved(&[]),
                &strings(&[conflicting]),
                "out/bep.json",
                &[],
            )
            .expect_err(conflicting);
            assert_eq!(
                err.kind(),
                ErrorKind::Usage,
                "{conflicting} produced {err:?}"
            );
        }
    }

    #[test]
    fn quality_plan_download_mode_follows_last_user_choice() {
        use crate::plan::{DOWNLOAD_ALL_FLAG, DOWNLOAD_TOPLEVEL_FLAG};
        for command in [Command::Lint, Command::Typecheck, Command::Format] {
            for (options, expected) in [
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
                let mut user = strings(&["--config=x"]);
                user.extend(strings(&options));
                let plan =
                    plan_build(command, &resolved(&[]), &user, "out/bep.json", &[]).expect("plan");
                let last = plan
                    .argv
                    .iter()
                    .rposition(|arg| arg.starts_with("--remote_download"))
                    .expect("download flag");
                let config = plan
                    .argv
                    .iter()
                    .position(|arg| arg == "--config=x")
                    .expect("config");
                assert_eq!(plan.argv[last], expected, "{command:?} {options:?}");
                assert!(last > config, "{command:?} {options:?}: {plan:?}");
            }
        }
    }

    #[test]
    fn quality_plan_accepts_local_build_event_paths() {
        for option in [
            "--nobuild_event_binary_file_path_conversion",
            "--build_event_binary_file_path_conversion=false",
        ] {
            let plan = plan_build(
                Command::Lint,
                &resolved(&[]),
                &strings(&[option]),
                "out/bep.json",
                &[],
            )
            .expect("local paths keep the build event file readable");
            assert!(plan.argv.iter().any(|arg| arg == option), "{plan:?}");
            assert_eq!(plan.argv.last(), Some(&"//...".to_owned()), "{plan:?}");
            assert!(
                plan.argv
                    .iter()
                    .any(|arg| arg == "--build_event_binary_file_path_conversion=false")
            );
        }
    }
}
