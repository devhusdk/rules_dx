use std::ffi::OsStr;

use dx_output::{OutputMode, Threshold};

use super::command::Command;
use super::grammar::{self, Flags};
use super::scope_error;
use super::tokenizer::tokenize;
use super::{ArgsError, Invocation};
use core::time::Duration;
use dx_adopt::defaults;
use dx_adopt::defaults::BuildSlots;
use dx_adopt::defaults::DX_BUILD_SLOTS_ENV;
use dx_adopt::defaults::DX_BUILD_SLOTS_WAIT_ENV;
use dx_adopt::defaults::DX_OUTPUT_ENV;
use dx_worktree::hook::Kind;

/// Breaking against option.
pub const BREAKING_AGAINST_OPTION: &str = "--//config:buf_breaking_against";

/// Offline option.
pub const OFFLINE_OPTION: &str = "--repository_disable_download";

fn decode_scope(value: &OsStr) -> Result<String, ArgsError> {
    value.to_str().map_or_else(
        || {
            Err(ArgsError::InvalidScope {
                scope: value.to_string_lossy().into_owned(),
            })
        },
        |text| Ok(text.to_owned()),
    )
}

const fn affected_narrows_by_scope(command: Command) -> bool {
    matches!(
        command,
        Command::Build
            | Command::Test
            | Command::Coverage
            | Command::Lint
            | Command::Typecheck
            | Command::Format
            | Command::Check
            | Command::Fetch
    )
}

fn missing_positional(command: Command) -> ArgsError {
    ArgsError::MissingValue {
        option: command
            .required_slot()
            .unwrap_or_else(|| command.name())
            .to_owned(),
    }
}

fn unsupported(command: Command, option: impl Into<String>) -> ArgsError {
    ArgsError::UnsupportedOption {
        command: command.name(),
        option: option.into(),
    }
}

fn extra_positional(command: Command, token: &str) -> ArgsError {
    unsupported(command, token)
}

/// Parse.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn parse<S>(args: &[S]) -> Result<Invocation, ArgsError>
where
    S: AsRef<OsStr>,
{
    parse_with(args, &|_| None)
}

/// Early output flag.
#[must_use]
#[inline]
pub fn early_output_flag<S>(args: &[S]) -> Option<String>
where
    S: AsRef<OsStr>,
{
    let words: Vec<&str> = args
        .iter()
        .map(|word| word.as_ref().to_str())
        .take_while(|word| *word != Some("--"))
        .map(|word| word.unwrap_or(""))
        .collect();
    let mut seen: Option<String> = None;
    let mut index = 0;
    while let Some(word) = words.get(index).copied() {
        let next = words.get(index.saturating_add(1)).copied();
        if let Some(option) = grammar::option_at(word, next) {
            if matches!(option.name.as_str(), "--output" | "-o") && option.value.is_some() {
                seen = option.value;
            }
            if option.used_next {
                index = index.saturating_add(1);
            }
        }
        index = index.saturating_add(1);
    }
    seen
}

fn output_supported(command: Command, name: &str) -> bool {
    match name {
        "json" => command.supports_json(),
        _ => true,
    }
}

fn resolve_output_name(
    command: Option<Command>,
    flag: Option<&str>,
    env: Option<&str>,
    agent: bool,
) -> String {
    if let Some(chosen) = flag {
        return chosen.to_owned();
    }
    if let Some(value) = env
        && command.is_none_or(|selected| output_supported(selected, value))
    {
        return value.to_owned();
    }
    if agent && command.is_none_or(Command::supports_json) {
        "json".to_owned()
    } else {
        "text".to_owned()
    }
}

/// Json output intent.
#[must_use]
#[inline]
pub fn json_output_intent<S>(
    args: &[S],
    env_get: &dyn Fn(&str) -> Option<String>,
    is_ci: bool,
) -> bool
where
    S: AsRef<OsStr>,
{
    if let Some(flag) = early_output_flag(args) {
        return flag == "json";
    }
    let command = super::help::help_command_in(args);
    let env = if is_ci {
        None
    } else {
        defaults::env_string(env_get, DX_OUTPUT_ENV)
    };
    let agent = !is_ci && dx_process::is_agent(env_get);
    resolve_output_name(command, None, env.as_deref(), agent) == "json"
}

/// Is discovery exempt.
#[must_use]
#[inline]
pub const fn is_discovery_exempt(command: Command) -> bool {
    matches!(
        command,
        Command::Init | Command::Completion | Command::Worktree
    )
}

fn wrapped_invocation<S>(
    args: &[S],
    tokenized: &super::tokenizer::Tokenized,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Option<Result<Invocation, ArgsError>>
where
    S: AsRef<OsStr>,
{
    let wrapped = tokenized.targets.first()?.to_str()?.to_owned();
    if !dx_adopt::WATCHABLE_COMMANDS.contains(&wrapped.as_str()) {
        return None;
    }
    let watch_at = args
        .iter()
        .position(|word| word.as_ref().to_str().and_then(Command::parse) == Some(Command::Watch))?;
    let wrapped_at = args
        .iter()
        .enumerate()
        .skip(watch_at.saturating_add(1))
        .find(|&(_, word)| word.as_ref().to_str() == Some(wrapped.as_str()))?
        .0;
    let dashes_at = args
        .iter()
        .position(|word| word.as_ref().to_str() == Some("--"))
        .unwrap_or(args.len());
    let poll = args
        .iter()
        .take(dashes_at)
        .any(|word| word.as_ref().to_str() == Some("--poll"));
    let mut rest: Vec<&OsStr> = vec![OsStr::new(&wrapped)];
    rest.extend(
        args.iter()
            .enumerate()
            .filter(|&(index, word)| {
                index != watch_at
                    && index != wrapped_at
                    && !(index < dashes_at && word.as_ref().to_str() == Some("--poll"))
            })
            .map(|(_, word)| word.as_ref()),
    );
    Some(parse_inner(&rest, env_get).map(|mut inner| {
        inner.command = Command::Watch;
        inner.poll = poll;
        inner.targets.insert(0, wrapped);
        inner
    }))
}

/// Parse with.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn parse_with<S>(
    args: &[S],
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Result<Invocation, ArgsError>
where
    S: AsRef<OsStr>,
{
    parse_with_ci(args, env_get, false)
}

fn validate_config(command: Command, targets: &[String]) -> Result<(), ArgsError> {
    let max = if targets
        .first()
        .is_some_and(|word| word == "diff" || word == "override")
    {
        2
    } else {
        1
    };
    if max == 2 && targets.len() < 2 {
        return Err(missing_positional(command));
    }
    targets
        .get(max)
        .map_or(Ok(()), |extra| Err(extra_positional(command, extra)))
}

fn validate_worktree(targets: &[String]) -> Result<(), ArgsError> {
    let command = Command::Worktree;
    let Some(sub) = targets.first() else {
        return Ok(());
    };
    let (min, max) = match sub.as_str() {
        "add" | "path" | "hook" => (2, 2),
        "release" => (1, 2),
        "list" | "prune" => (1, 1),
        other => return Err(unsupported(command, other)),
    };
    if targets.len() < min {
        return Err(missing_positional(command));
    }
    if let Some(extra) = targets.get(max) {
        return Err(extra_positional(command, extra));
    }
    if sub == "hook"
        && let Some(hook) = targets.get(1)
        && Kind::from_word(hook).is_none()
    {
        return Err(ArgsError::Usage {
            text: format!(
                "unknown dx worktree hook {:?}: want one of: {}",
                hook,
                Kind::names()
            ),
        });
    }
    Ok(())
}

/// Parse with ci.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn parse_with_ci<S>(
    args: &[S],
    env_get: &dyn Fn(&str) -> Option<String>,
    is_ci: bool,
) -> Result<Invocation, ArgsError>
where
    S: AsRef<OsStr>,
{
    if is_ci {
        let filtered = |name: &str| {
            if ci_ignores_env(name, true) || dx_process::AGENT_ENVS.contains(&name) {
                None
            } else {
                env_get(name)
            }
        };
        return parse_inner(args, &filtered);
    }
    parse_inner(args, env_get)
}

/// Ci ignores env.
#[must_use]
#[inline]
pub fn ci_ignores_env(name: &str, is_ci: bool) -> bool {
    is_ci
        && matches!(
            name,
            DX_OUTPUT_ENV | DX_BUILD_SLOTS_ENV | DX_BUILD_SLOTS_WAIT_ENV
        )
}

fn resolve_build_slots(
    flag: Option<String>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<BuildSlots>, ArgsError> {
    use dx_adopt::defaults::{BuildSlots, DX_BUILD_SLOTS_ENV, env_string};
    let (source, value) = match (flag, env_string(env_get, DX_BUILD_SLOTS_ENV)) {
        (Some(chosen), _) => ("--build-slots", chosen),
        (None, Some(env)) => (DX_BUILD_SLOTS_ENV, env),
        (None, None) => return Ok(None),
    };
    BuildSlots::parse(&value)
        .map(Some)
        .ok_or(ArgsError::BadBuildSlots {
            origin: source,
            value,
        })
}

fn resolve_build_slots_wait(
    flag: Option<String>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Duration>, ArgsError> {
    use dx_adopt::defaults::{DX_BUILD_SLOTS_WAIT_ENV, env_string, parse_wait};
    let (origin, value) = match (flag, env_string(env_get, DX_BUILD_SLOTS_WAIT_ENV)) {
        (Some(chosen), _) => ("--build-slots-wait", chosen),
        (None, Some(env)) => (DX_BUILD_SLOTS_WAIT_ENV, env),
        (None, None) => return Ok(None),
    };
    parse_wait(&value)
        .map(Some)
        .ok_or(ArgsError::BadBuildSlotsWait { origin, value })
}

#[expect(
    clippy::too_many_lines,
    reason = "one linear sequence of steps read top to bottom"
)]
fn parse_inner<S>(
    args: &[S],
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Result<Invocation, ArgsError>
where
    S: AsRef<OsStr>,
{
    use dx_adopt::defaults as invocation_defaults;
    if let Some(error) = super::help::help_verb_error_in(args) {
        return Err(error);
    }
    let tokenized = tokenize(args)?;
    if tokenized.command == Command::Watch
        && let Some(wrapped) = wrapped_invocation(args, &tokenized, env_get)
    {
        return wrapped;
    }
    let command = tokenized.command;
    let Flags {
        workspace: workspace_os,
        quiet,
        verbose,
        color: color_name,
        output,
        diff,
        poll,
        path_only,
        report,
        fail_on,
        build_slots,
        build_slots_wait,
        include_edits,
        max_findings,
        apply,
        unsafe_fixes,
        online,
        platforms,
        breaking_against,
        debug,
        release,
        agents,
        ci,
        no_generate,
        accept_license,
        to,
        here,
        affected,
        since,
        base,
        lint_scope,
        plan_only,
        serve,
        port,
        host,
        open,
        offline,
        vendor,
        frozen,
        outdated,
        prune,
        clean_bazel,
        check,
        expunge,
        add_missing,
        pr,
        automerge,
        min_age,
        allow_major,
        max_prs,
        reason,
        accept,
        expires,
        verify,
        repo,
        bundle,
        cases,
        create,
        force,
        disk,
        bases,
        download_age,
        capabilities,
        files,
        timings,
        coverage,
        budget,
        jobs,
        max_regression,
        compare,
        bazel_startup_options: startup_tokens,
        bazel_options: option_tokens,
    } = tokenized.flags;
    let targets_os = tokenized.targets;
    let passthrough = tokenized.passthrough;
    let flag_workspace = match workspace_os {
        Some(value) => Some(decode_scope(value.as_os_str())?),
        None => None,
    };
    let mut targets = Vec::with_capacity(targets_os.len());
    for scope in &targets_os {
        targets.push(decode_scope(scope.as_os_str())?);
    }
    if flag_workspace.as_deref().is_some_and(str::is_empty) {
        return Err(ArgsError::MissingValue {
            option: "--workspace".to_owned(),
        });
    }
    let workspace = flag_workspace;
    let agent = dx_process::is_agent(env_get);
    let output_from_flag = output.is_some();
    let fail_on_from_flag = fail_on.is_some();
    let apply_without_output_flag = command == Command::Init && apply && !output_from_flag;
    let output_name = resolve_output_name(
        Some(command),
        output.as_deref(),
        invocation_defaults::env_string(env_get, DX_OUTPUT_ENV).as_deref(),
        agent && !apply_without_output_flag,
    );
    let fail_on_name = fail_on.unwrap_or_else(|| "warning".to_owned());
    let build_slots_second = resolve_build_slots(build_slots, env_get)?;
    let build_slots_wait_second = resolve_build_slots_wait(build_slots_wait, env_get)?;
    let color_name_second = color_name.unwrap_or_else(|| "auto".to_owned());
    let color = dx_output::ColorMode::parse(&color_name_second)
        .ok()
        .ok_or_else(|| ArgsError::BadColor {
            value: color_name_second.clone(),
        })?;
    let mut bazel_startup_options = Vec::with_capacity(startup_tokens.len());
    for token in &startup_tokens {
        match dx_process::validate_startup_option(token) {
            Ok(kept) => bazel_startup_options.push(kept),
            Err(error) => {
                return Err(ArgsError::BadStartupOption {
                    value: error.offending(),
                });
            }
        }
    }
    let reports = report;
    if here && !targets.is_empty() {
        return Err(ArgsError::ConflictingHere);
    }
    if since.is_some() && !affected {
        return Err(ArgsError::SinceNeedsAffected);
    }
    if base.is_some() && !affected {
        return Err(ArgsError::BaseNeedsAffected);
    }
    if lint_scope.is_some() && !affected {
        return Err(ArgsError::LintScopeNeedsAffected);
    }
    if plan_only && !affected {
        return Err(ArgsError::PlanOnlyNeedsAffected);
    }
    if affected && here {
        return Err(ArgsError::AffectedWithHere);
    }
    if coverage && !affected && (here || !targets.iter().all(|scope| scope == "//...")) {
        return Err(ArgsError::CoverageNeedsAffected);
    }
    if coverage && apply {
        return Err(ArgsError::CoverageWithApply);
    }
    if let Some(unmet) = reports.iter().find(|candidate| {
        !coverage
            && command == Command::Check
            && matches!(candidate.format.as_str(), "lcov" | "sources")
    }) {
        return Err(ArgsError::ReportNeedsCoverage {
            format: unmet.format.clone(),
        });
    }
    if affected && !targets.is_empty() && !affected_narrows_by_scope(command) {
        return Err(ArgsError::ConflictingAffected);
    }
    for scope in &targets {
        if scope == "-" {
            return Err(ArgsError::UnknownOption {
                option: scope.clone(),
            });
        }
        if scope.is_empty() || scope.starts_with(':') {
            return Err(scope_error(scope));
        }
    }
    if fail_on_name == "none" {
        return Err(ArgsError::BadFailOn {
            value: fail_on_name,
        });
    }
    let parsed_fail_on =
        Threshold::parse(&fail_on_name)
            .ok()
            .ok_or_else(|| ArgsError::BadFailOn {
                value: fail_on_name.clone(),
            })?;
    let fail_on_second =
        if fail_on_name != "warning" && command != Command::Watch && !command.supports_fail_on() {
            if fail_on_from_flag {
                return Err(unsupported(command, "--fail-on"));
            }
            Threshold::Warning
        } else {
            parsed_fail_on
        };
    if matches!(command, Command::Clean | Command::Lock)
        && let Some(scope) = targets.first()
    {
        return Err(unsupported(command, scope.clone()));
    }
    if !passthrough.is_empty() && !grammar::advertises_passthrough(command) {
        return Err(unsupported(command, "--"));
    }
    let (mut bazel_options, app_args) = if grammar::takes_app_args(command) {
        (option_tokens, passthrough)
    } else {
        (passthrough, Vec::new())
    };
    if let Some(reference) = breaking_against {
        bazel_options.insert(0, format!("{BREAKING_AGAINST_OPTION}={reference}"));
    }
    if offline && matches!(command, Command::Build | Command::Test) {
        bazel_options.insert(0, OFFLINE_OPTION.to_owned());
    }
    if command.is_managed()
        && let Err(error) = dx_setup::resolve_scope(&targets)
    {
        return Err(match error {
            dx_setup::ScopeError::MultipleTargets { count } => ArgsError::UnsupportedOption {
                command: command.name(),
                option: targets
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| format!("<{count} targets>")),
            },
            dx_setup::ScopeError::TargetPattern { value }
            | dx_setup::ScopeError::NotTargetLabel { value } => scope_error(&value),
        });
    }
    if command == Command::Update && outdated {
        let culprit = if apply {
            Some("--apply")
        } else if matches!(targets.as_slice(), [_, version] if super::invocation::is_version(version))
        {
            Some("<version>")
        } else {
            None
        };
        if let Some(option) = culprit {
            return Err(unsupported(command, option));
        }
    }
    if command == Command::Update && prune && (!apply || frozen) {
        return Err(unsupported(
            command,
            if apply {
                "--prune with --frozen"
            } else {
                "--prune without --apply"
            },
        ));
    }
    if command == Command::Update && add_missing && (!apply || frozen || offline) {
        return Err(unsupported(
            command,
            if !apply {
                "--add-missing without --apply"
            } else if frozen {
                "--add-missing with --frozen"
            } else {
                "--add-missing with --offline"
            },
        ));
    }
    if command == Command::Update && pr {
        let culprit = if outdated {
            Some("--outdated")
        } else if prune {
            Some("--prune")
        } else if add_missing {
            Some("--add-missing")
        } else if apply {
            Some("--apply")
        } else if offline {
            Some("--offline")
        } else if matches!(targets.as_slice(), [_, version] if super::invocation::is_version(version))
        {
            Some("<version>")
        } else {
            None
        };
        if let Some(option) = culprit {
            return Err(unsupported(command, option));
        }
    }
    if command == Command::Update && !pr {
        let stray = [
            (automerge.is_some(), "--automerge"),
            (min_age.is_some(), "--min-age"),
            (allow_major, "--allow-major"),
            (max_prs.is_some(), "--max-prs"),
        ];
        if let Some(&(_, name)) = stray.iter().find(|&&(set, _)| set) {
            return Err(unsupported(command, name));
        }
    }
    if matches!(command, Command::Security | Command::License) {
        if accept.is_empty() {
            if reason.is_some() {
                return Err(unsupported(command, "--reason without --accept"));
            }
            if expires.is_some() {
                return Err(unsupported(command, "--expires without --accept"));
            }
        } else {
            if reason.is_none() {
                return Err(ArgsError::MissingValue {
                    option: "--reason <text>".to_owned(),
                });
            }
            if expires.is_none() {
                return Err(ArgsError::MissingValue {
                    option: "--expires <YYYY-MM-DD>".to_owned(),
                });
            }
        }
    }
    if command == Command::Security {
        if verify.is_none() {
            if repo.is_some() {
                return Err(unsupported(command, "--repo without --verify"));
            }
            if bundle.is_some() {
                return Err(unsupported(command, "--bundle without --verify"));
            }
        } else {
            if repo.is_none() {
                return Err(ArgsError::MissingValue {
                    option: "--repo <owner/name>".to_owned(),
                });
            }
            if !accept.is_empty() {
                return Err(unsupported(command, "--verify with --accept"));
            }
            if affected || here || !reports.is_empty() || !targets.is_empty() {
                return Err(unsupported(
                    command,
                    "--verify with scopes, --here, --affected or --report",
                ));
            }
            if !bazel_options.is_empty() {
                return Err(unsupported(command, "--verify with -- bazel-options"));
            }
        }
    }
    if command == Command::Generate
        && let Some(scope) = targets.iter().find(|scope| {
            scope.starts_with('@') && !scope.starts_with("@//") && !scope.starts_with("@@//")
        })
    {
        return Err(ArgsError::InvalidScope {
            scope: scope.clone(),
        });
    }
    if command == Command::Upgrade
        && let Some(scope) = targets.first()
    {
        return Err(unsupported(command, scope.clone()));
    }
    if command == Command::Docs {
        if port.is_some() && !serve {
            return Err(unsupported(command, "--port"));
        }
        if host.is_some() && !serve {
            return Err(unsupported(command, "--host"));
        }
        if open && !serve {
            return Err(unsupported(command, "--open"));
        }
    }

    if command == Command::Worktree {
        validate_worktree(&targets)?;
        if path_only && targets.first().is_none_or(|verb| verb != "add") {
            return Err(unsupported(command, "--path-only"));
        }
    }
    if diff && output_from_flag && output_name == "json" {
        return Err(unsupported(command, "--diff"));
    }
    let output_second = if diff {
        OutputMode::Diff
    } else {
        OutputMode::parse(&output_name, quiet)
            .ok()
            .ok_or_else(|| ArgsError::BadOutput {
                value: output_name.clone(),
            })?
    };
    if command.is_adoption() {
        match command {
            Command::Status => {
                if let Some(extra) = targets.first() {
                    return Err(extra_positional(command, extra));
                }
            }
            Command::Config => validate_config(command, &targets)?,
            Command::Completion => {
                if let Some(extra) = targets.get(1) {
                    return Err(extra_positional(command, extra));
                }
                if targets.is_empty() {
                    return Err(missing_positional(command));
                }
            }
            Command::Watch if targets.is_empty() => {
                return Err(missing_positional(command));
            }
            Command::Init => {
                if let Some(extra) = targets.get(1) {
                    return Err(extra_positional(command, extra));
                }
            }
            Command::Security
            | Command::License
            | Command::Lint
            | Command::Typecheck
            | Command::Format
            | Command::Generate
            | Command::Build
            | Command::Test
            | Command::Coverage
            | Command::Bench
            | Command::Run
            | Command::Deploy
            | Command::Check
            | Command::Clean
            | Command::Lock
            | Command::Update
            | Command::Sync
            | Command::Upgrade
            | Command::Watch
            | Command::Docs
            | Command::Worktree
            | Command::Fuzz
            | Command::Fetch => {}
        }
    }
    if output_from_flag && !output_supported(command, &output_name) {
        return Err(unsupported(command, format!("--output={output_name}")));
    }
    if max_findings.is_some() && output_name != "json" {
        return Err(ArgsError::NeedsJson {
            option: "--max-findings",
        });
    }
    if include_edits && output_name != "json" {
        return Err(ArgsError::NeedsJson {
            option: "--include-edits",
        });
    }
    if !platforms.is_empty() && (apply || diff) {
        return Err(ArgsError::PlatformsNeedCheck);
    }
    if unsafe_fixes && !apply && !diff {
        return Err(ArgsError::UnsafeNeedsFixes);
    }
    let mut once = Vec::new();
    for candidate in agents {
        if !once.contains(&candidate) {
            once.push(candidate);
        }
    }
    let agents_second = once;
    let mut listed_platforms: Vec<String> = Vec::new();
    for key in platforms {
        if !listed_platforms.contains(&key) {
            listed_platforms.push(key);
        }
    }
    Ok(Invocation {
        command,
        apply,
        debug,
        release,
        workspace,
        quiet,
        verbose,
        color,
        output: output_second,
        reports,
        fail_on: fail_on_second,
        build_slots: build_slots_second,
        build_slots_wait: build_slots_wait_second,
        poll,
        include_edits,
        max_findings,
        unsafe_fixes,
        online,
        platforms: listed_platforms,
        coverage_minimums: dx_config::CoverageConfig::default(),
        targets,
        bazel_options,
        app_args,
        agents: agents_second,
        ci,
        no_generate,
        accept_license,
        to,
        here,
        affected,
        since,
        base,
        lint_closure: lint_scope.as_deref() == Some("closure"),
        plan_only,
        affected_handoff: None,
        serve,
        port,
        host,
        open,
        offline,
        vendor,
        frozen,
        outdated,
        prune,
        clean_bazel,
        check,
        expunge,
        add_missing,
        pr,
        automerge,
        min_age,
        allow_major,
        max_prs,
        reason,
        accept,
        expires,
        verify,
        repo,
        bundle,
        cases,
        create,
        force,
        disk,
        bases,
        download_age,
        capabilities,
        files,
        timings,
        coverage,
        budget,
        jobs,
        bench_regression: max_regression,
        bench_compare: compare,
        path_only,
        agent,
        piped: false,
        bazel_startup_options,
    })
}

#[cfg(test)]
#[path = "affected_tests.rs"]
mod affected_tests;
#[cfg(test)]
#[path = "defaults_tests.rs"]
mod defaults_tests;
#[cfg(test)]
#[path = "parser_commands.rs"]
mod parser_commands;
#[cfg(test)]
#[path = "parser_core.rs"]
mod parser_core;
#[cfg(test)]
#[path = "strict_tests.rs"]
mod strict_tests;
#[cfg(test)]
#[path = "tutorial_tests.rs"]
mod tutorial_tests;

#[cfg(test)]
mod startup_tests {
    use super::*;
    use crate::args::help;
    use dx_adopt::defaults::DX_OUTPUT_ENV;
    use dx_testing::cli::strings;
    #[cfg(unix)]
    use std::ffi::OsString;

    #[cfg(unix)]
    #[test]
    fn early_output_flag_reads_past_a_non_utf8_word() {
        use std::os::unix::ffi::OsStringExt as _;
        let args = [
            OsString::from("lint"),
            OsString::from_vec(vec![0xff]),
            OsString::from("--output"),
            OsString::from("json"),
        ];
        assert_eq!(early_output_flag(&args), Some("json".to_owned()));
        assert!(json_output_intent(&args, &|_| None, false));
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one linear sequence of steps read top to bottom"
    )]
    fn early_output_flag_reads_the_last_spelling_before_passthrough() {
        assert_eq!(
            early_output_flag(&strings(&["lint", "--output=json"])),
            Some("json".to_owned())
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "--output", "json"])),
            Some("json".to_owned())
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "--output=text", "--output", "json"])),
            Some("json".to_owned())
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "--output=json", "--output=text"])),
            Some("text".to_owned())
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "--output="])),
            Some(String::new())
        );
        assert_eq!(early_output_flag(&strings(&["lint"])), None);
        assert_eq!(early_output_flag(&strings(&["lint", "--output"])), None);
        assert_eq!(
            early_output_flag(&strings(&["lint", "--output", "--quiet"])),
            None
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "--", "--output=json"])),
            None
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "--to", "--output"])),
            None,
            "a value slot swallows the next word"
        );
        for short in [
            &["lint", "-o", "json"][..],
            &["lint", "-o=json"],
            &["lint", "-ojson"],
        ] {
            assert_eq!(
                early_output_flag(&strings(short)),
                Some("json".to_owned()),
                "{short:?}"
            );
        }
        assert_eq!(
            early_output_flag(&strings(&["lint", "-o="])),
            Some(String::new())
        );
        assert_eq!(early_output_flag(&strings(&["lint", "-o"])), None);
        assert_eq!(
            early_output_flag(&strings(&["lint", "-o", "--quiet"])),
            None
        );
        assert_eq!(early_output_flag(&strings(&["lint", "--", "-ojson"])), None);
        assert_eq!(
            early_output_flag(&strings(&["lint", "--output=json", "-o", "text"])),
            Some("text".to_owned())
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "-ojson", "--output", "text"])),
            Some("text".to_owned())
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "-o", "text", "-o=json"])),
            Some("json".to_owned())
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "-ojson", "-o"])),
            Some("json".to_owned()),
            "a bare flag keeps the earlier value"
        );
        assert_eq!(
            early_output_flag(&strings(&["lint", "--to", "-1", "-o"])),
            None,
            "a value slot swallows a negative number"
        );
        for cluster in [
            &["lint", "-qojson"][..],
            &["lint", "-vo", "json"],
            &["lint", "-qvojson"],
            &["lint", "-qo=json"],
        ] {
            assert_eq!(
                early_output_flag(&strings(cluster)),
                Some("json".to_owned()),
                "{cluster:?}"
            );
        }
        for words in [
            &["lint", "-qo"][..],
            &["lint", "-qo", "--quiet"],
            &["lint", "-q=false"],
            &["lint", "-json"],
            &["lint", "-qv"],
            &["lint", "--", "-qojson"],
        ] {
            assert_eq!(early_output_flag(&strings(words)), None, "{words:?}");
        }
        assert_eq!(
            early_output_flag(&strings(&["lint", "-qojson", "-o", "text"])),
            Some("text".to_owned())
        );
    }

    #[test]
    fn json_intent_follows_flag_and_environment_layers() {
        let empty_env = |_: &str| None;
        assert!(!json_output_intent(&strings(&["lint"]), &empty_env, false));
        assert!(json_output_intent(
            &strings(&["lint", "--output=json"]),
            &empty_env,
            false
        ));
        assert!(!json_output_intent(
            &strings(&["lint", "--output=text"]),
            &empty_env,
            false
        ));
        assert!(!json_output_intent(
            &strings(&["lint", "--output=xml"]),
            &empty_env,
            false
        ));
        let json_env = |name: &str| (name == "DX_OUTPUT").then(|| "json".to_owned());
        assert!(json_output_intent(&strings(&["lint"]), &json_env, false));
        assert!(!json_output_intent(&strings(&["lint"]), &json_env, true));
        assert!(json_output_intent(
            &strings(&["lint", "--output=json"]),
            &json_env,
            true
        ));
        assert!(!json_output_intent(
            &strings(&["lint", "--output=text"]),
            &json_env,
            false
        ));
        assert!(!json_output_intent(
            &strings(&["lint", "--output="]),
            &json_env,
            false
        ));
    }

    #[test]
    fn json_intent_applies_per_command_fallback() {
        let empty_env = |_: &str| None;
        let json_env = |name: &str| (name == "DX_OUTPUT").then(|| "json".to_owned());
        for words in [&["completion"][..], &["deploy"][..]] {
            assert!(
                !json_output_intent(&strings(words), &json_env, false),
                "{words:?}"
            );
        }
        assert!(json_output_intent(&strings(&["lint"]), &json_env, false));
        assert!(json_output_intent(
            &strings(&["completion", "--output=json"]),
            &empty_env,
            false
        ));
        let none: [&str; 0] = [];
        assert!(json_output_intent(&none, &json_env, false));
        assert!(json_output_intent(&strings(&["--quiet"]), &json_env, false));
    }

    #[test]
    fn json_intent_matches_parsed_output_across_layers() {
        let agent_env = dx_process::AGENT_ENVS[0];
        let mut cases = 0i32;
        for words in [
            &["lint"][..],
            &["lint", "--output=text"][..],
            &["lint", "--output=json"][..],
            &["worktree", "add", "branch"][..],
            &["worktree", "list"][..],
            &["status"][..],
        ] {
            for env_output in [None, Some("json"), Some("text")] {
                for agent in [false, true] {
                    let env = |name: &str| {
                        if name == DX_OUTPUT_ENV {
                            env_output.map(str::to_owned)
                        } else if name == agent_env && agent {
                            Some("1".to_owned())
                        } else {
                            None
                        }
                    };
                    let args = strings(words);
                    let Ok(parsed) = parse_with(&args, &env) else {
                        continue;
                    };
                    cases += 1i32;
                    assert_eq!(
                        json_output_intent(&args, &env, false),
                        parsed.output == OutputMode::Json,
                        "{words:?} env={env_output:?} agent={agent}"
                    );
                }
            }
        }
        assert!(cases > 25i32, "{cases}");
    }

    #[test]
    fn json_intent_under_agents_follows_supports_json() {
        use clap::ValueEnum as _;
        for marker in dx_process::AGENT_ENVS {
            let agent = |name: &str| (name == marker).then(|| "1".to_owned());
            for command in Command::value_variants() {
                let name = command.name();
                assert_eq!(
                    help::help_command_in(&strings(&[name])),
                    Some(*command),
                    "{name}"
                );
                for words in [
                    &[name, "--bogus"][..],
                    &["--workspace", "/repo", name, "--bogus"][..],
                ] {
                    assert_eq!(
                        json_output_intent(&strings(words), &agent, false),
                        command.supports_json(),
                        "{marker} {words:?}"
                    );
                    assert!(
                        !json_output_intent(&strings(words), &agent, true),
                        "{marker} {words:?} ci"
                    );
                }
            }
            assert!(
                !json_output_intent(&strings(&["deploy", "--bogus"]), &agent, false),
                "{marker} deploy --bogus"
            );
            assert!(
                json_output_intent(&strings(&["lint", "--bogus"]), &agent, false),
                "{marker} lint"
            );
        }
    }

    #[test]
    fn json_intent_reads_short_output_spellings() {
        let intent = |words: &[&str], env: &dyn Fn(&str) -> Option<String>, is_ci: bool| {
            json_output_intent(&strings(words), env, is_ci)
        };
        let empty_env = |_: &str| None;
        assert!(intent(&["lint", "-o", "json"], &empty_env, false));
        assert!(intent(&["lint", "-ojson"], &empty_env, false));
        assert!(intent(&["lint", "-o=json"], &empty_env, false));
        assert!(!intent(&["lint", "-o", "text"], &empty_env, false));
        assert!(!intent(&["lint", "-oxml"], &empty_env, false));
        let json_env = |name: &str| (name == "DX_OUTPUT").then(|| "json".to_owned());
        assert!(!intent(&["lint", "-o", "text"], &json_env, false));
        assert!(!intent(&["lint", "-otext"], &json_env, false));
        assert!(intent(&["lint", "-o", "json"], &json_env, true));
        assert!(intent(&["lint", "-ojson"], &empty_env, true));
        let agent_env = |name: &str| (name == "CLAUDECODE").then(|| "1".to_owned());
        assert!(intent(&["lint"], &agent_env, false));
        assert!(!intent(&["lint", "-o", "text"], &agent_env, false));
        assert!(intent(&["lint", "-qojson", "--bogus"], &empty_env, true));
        assert!(intent(&["lint", "-vo", "json"], &empty_env, false));
        assert!(!intent(&["lint", "-qotext"], &json_env, false));
        assert!(intent(&["lint", "-json"], &json_env, false));
    }

    #[test]
    fn discovery_runs_without_a_module_only_for_init_and_completion() {
        for command in [Command::Init, Command::Completion] {
            assert!(is_discovery_exempt(command), "{command:?} is exempt");
        }
        for command in [
            Command::Lint,
            Command::Build,
            Command::Status,
            Command::Docs,
            Command::Check,
            Command::Update,
        ] {
            assert!(
                !is_discovery_exempt(command),
                "{command:?} needs a workspace"
            );
        }
    }
}
