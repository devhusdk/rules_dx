use dx_env_vars::REMOTE_CACHE_OFF;
use std::io::Write;

use clap::ValueEnum as _;

use dx_exec_core::common::{check_stdout_write, emit_built, emit_event};
use dx_output::{
    CapabilityEvent, ConfigFileEvent, FamilyToolsEvent, FinishedCounts, OutputMode, OwnedFileEvent,
    StatusEvent, capability_event, command_finished, command_started, config_file_event,
    family_tools_event, owned_file_event, status_event,
};
use dx_plan::args::grammar::advertises_passthrough;
use dx_plan::args::{Command, Invocation};

use super::AdoptEnv;
use super::config;
use super::init_files;
use super::init_files::Drift;
use super::status_environment::{Environment, environment_checks};
use super::status_tools;
use super::status_unsupported::unsupported_checks;
use super::{operational, summaries_suppressed};
use alloc::collections::BTreeSet;
use dx_adopt::scaffold::{Deployments, RELEASE_CALLER};
use dx_adopt::{CiProvider, FileSnapshot, Ownership};
use dx_error::code::ErrorCode;
use dx_error::stdio::counted;
use dx_exec_core::common;
use dx_exec_notices::remote_cache;
use dx_module_bazel::MODULE_BAZEL;
use dx_path::host::Os;
use dx_plan::args::grammar;
use dx_plan::plan;
use dx_plan::reports;
use dx_plan::resolve::{QueryRunner, ResolveError, RuleGraph};
use dx_process::rc::BazelRcPolicy;
use dx_process::remote_cache::{Credential, RemoteState, RemoteStatus};
use dx_settings::Settings;
use dx_worktree::pool::lease_for_workspace;
use std::env;
use std::path::Path;

struct Report {
    bound: Bindings,
    checks: Vec<dx_adopt::StatusCheck>,
    owned: Vec<OwnedFileEvent>,
    passed: usize,
    records: Vec<CapabilityEvent>,
}

struct Bindings {
    configs: Vec<ConfigFileEvent>,
    problems: Vec<dx_adopt::StatusCheck>,
    tools: Vec<FamilyToolsEvent>,
}

fn effect_of(command: Command) -> &'static str {
    if command.supports_apply() {
        "apply"
    } else {
        "none"
    }
}

fn output_names(command: Command) -> Vec<String> {
    let mut modes = vec!["text".to_owned()];
    if command.supports_json() {
        modes.push("json".to_owned());
    }
    modes
}

fn command_capability(command: Command) -> CapabilityEvent {
    let spec = plan::spec(command);
    CapabilityEvent {
        name: command.name().to_owned(),
        source: "cli-grammar".to_owned(),
        availability: "available".to_owned(),
        detail: command.describe().to_owned(),
        flags: grammar::advertised_flags(command)
            .into_iter()
            .map(|flag| format!("--{flag}"))
            .collect(),
        outputs: output_names(command),
        reports: reports::format_names(spec.reports)
            .into_iter()
            .map(ToOwned::to_owned)
            .collect(),
        scope_policy: command.scope_policy().to_owned(),
        effect: effect_of(command).to_owned(),
        passthrough: advertises_passthrough(command),
    }
}

fn tools_capability(tools: &dx_adopt::StatusCheck) -> CapabilityEvent {
    let availability = match tools.status.as_str() {
        "ok" => "available",
        "error" => "unavailable",
        _ => "unknown",
    };
    CapabilityEvent {
        name: "workspace:tools".to_owned(),
        source: "workspace-record".to_owned(),
        availability: availability.to_owned(),
        detail: tools.detail.clone(),
        flags: Vec::new(),
        outputs: Vec::new(),
        reports: Vec::new(),
        scope_policy: "reject".to_owned(),
        effect: "none".to_owned(),
        passthrough: false,
    }
}

fn capabilities(tools: &dx_adopt::StatusCheck) -> Vec<CapabilityEvent> {
    let mut records: Vec<CapabilityEvent> = Command::value_variants()
        .iter()
        .map(|command| command_capability(*command))
        .collect();
    records.push(tools_capability(tools));
    records
}

fn failure(checks: &[dx_adopt::StatusCheck]) -> Option<(ErrorCode, String)> {
    let failed: Vec<&str> = checks
        .iter()
        .filter(|check| check.status == "error")
        .map(|check| check.name.as_str())
        .collect();
    if failed.is_empty() {
        return None;
    }
    Some((
        ErrorCode::StatusCheckFailed,
        format!("failed checks: {} (see hint)", failed.join(", ")),
    ))
}

fn capability_line(capability: &CapabilityEvent) -> String {
    let join = |items: &[String], separator: &str| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(separator)
        }
    };
    format!(
        "capability {}: {} [source: {}; availability: {}; flags: {}; output: {}; reports: {}; scopes: {}; effect: {}; passthrough: {}]",
        capability.name,
        capability.detail,
        capability.source,
        capability.availability,
        join(&capability.flags, " "),
        join(&capability.outputs, "|"),
        join(&capability.reports, "|"),
        capability.scope_policy,
        capability.effect,
        if capability.passthrough { "yes" } else { "no" },
    )
}

fn init_check(workspace: &Path) -> dx_adopt::StatusCheck {
    let drift = match init_files::plan(workspace, "refresh", dx_adopt::is_fresh_dir(workspace), &[])
    {
        Ok(files) => init_files::drift(workspace, "", &files),
        Err(error) => Drift {
            other: vec![error.to_string()],
            ..Default::default()
        },
    };
    let mut parts: Vec<String> = Vec::new();
    if !drift.missing.is_empty() {
        parts.push(format!("missing {}", drift.missing.join(", ")));
    }
    if !drift.stale.is_empty() {
        parts.push(format!("stale {}", drift.stale.join(", ")));
    }
    parts.extend(drift.other);
    let (status, detail) = if parts.is_empty() {
        ("ok", "every file dx init writes is current".to_owned())
    } else {
        ("warn", parts.join("; "))
    };
    dx_adopt::StatusCheck {
        detail,
        hint: "dx init --apply writes the missing and stale files".to_owned(),
        name: "init".to_owned(),
        status: status.to_owned(),
    }
}

fn deployments(
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Deployments, ResolveError> {
    if !workspace.join(MODULE_BAZEL).exists()
        || workspace.join(RELEASE_CALLER).exists()
        || CiProvider::detect(workspace) != CiProvider::Github
    {
        return Ok(Deployments::Absent);
    }
    let excluded = dx_adopt::excluded_scopes(&dx_adopt::SourceTree::changing(workspace))
        .map_err(ResolveError::Config)?;
    let graph = RuleGraph::load_main(workspace, query_runner, startup_options)?;
    Ok(match graph.target_of_kind("deployment", &excluded)? {
        Some(_) => Deployments::Present,
        None => Deployments::Absent,
    })
}

fn owned_files(
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<(Vec<OwnedFileEvent>, Option<dx_adopt::StatusCheck>), dx_error::DxError> {
    let (known, unread) = match deployments(workspace, query_runner, startup_options) {
        Ok(known) => (known, None),
        Err(error) => (Deployments::Present, Some(error.with_cause())),
    };
    let files = init_files::plan_for(
        workspace,
        "refresh",
        dx_adopt::is_fresh_dir(workspace),
        &[],
        None,
        known,
    )
    .map_err(|error| super::from_adopt("", &error))?;
    let drift = init_files::drift(workspace, "", &files);
    let owned = files
        .iter()
        .map(|file| {
            let owns = file.ownership();
            let state = if unread.is_some() && file.path == RELEASE_CALLER {
                "unknown"
            } else if init_files::named(&drift.missing, &file.path) {
                "missing"
            } else if init_files::named(&drift.unread, &file.path) {
                "unreadable"
            } else if init_files::named(&drift.absent, &file.path) {
                "absent"
            } else if init_files::named(&drift.stale, &file.path) {
                "stale"
            } else if owns == Ownership::Once {
                "yours"
            } else {
                "current"
            };
            OwnedFileEvent {
                path: file.path.clone(),
                owns: owns.label().to_owned(),
                state: state.to_owned(),
            }
        })
        .collect();
    let check = unread.map(|reason| {
        problem_check(
            "graph",
            format!("dx cannot tell whether {RELEASE_CALLER} is needed: {reason}"),
        )
    });
    Ok((owned, check))
}

fn severity(status: &str) -> &str {
    match status {
        "ok" => "info",
        "warn" => "warning",
        other => other,
    }
}

fn problem_check(name: &str, detail: String) -> dx_adopt::StatusCheck {
    dx_adopt::StatusCheck {
        detail,
        hint: format!("fix the {name} problem, then run dx status"),
        name: name.to_owned(),
        status: "warn".to_owned(),
    }
}

fn family_tools(settings: &Settings, detected: &BTreeSet<String>) -> Vec<FamilyToolsEvent> {
    let mut events = Vec::new();
    for (id, family) in &settings.families {
        if !detected.contains(id) {
            continue;
        }
        for (capability, tools) in family.capabilities() {
            if !tools.is_empty() {
                events.push(FamilyToolsEvent {
                    family: id.clone(),
                    capability: capability.to_owned(),
                    tools: tools.clone(),
                });
            }
        }
    }
    events
}

fn config_line(config: &ConfigFileEvent) -> String {
    let mut line = format!("config {}: {}", config.tool, config.file);
    if let Some(base) = config.base.as_ref() {
        line.push_str("  ");
        line.push_str(base);
    }
    if config.edited == Some(true) {
        line.push_str("  edited");
    }
    line
}

fn bindings(workspace: &Path) -> Bindings {
    let settings = match dx_settings::load(workspace) {
        Ok(settings) => settings,
        Err(error) => {
            return Bindings {
                configs: Vec::new(),
                tools: Vec::new(),
                problems: vec![problem_check(MODULE_BAZEL, error.to_string())],
            };
        }
    };
    let families = match dx_adopt::detected_families(&dx_adopt::SourceTree::changing(workspace)) {
        Ok(families) => families,
        Err(error) => {
            return Bindings {
                configs: Vec::new(),
                tools: Vec::new(),
                problems: vec![problem_check("workspace", error.to_string())],
            };
        }
    };
    let mut problems = Vec::new();
    let tools = family_tools(&settings, &families);
    let root_files = config::root_names(workspace).unwrap_or_else(|error| {
        problems.push(problem_check("workspace", error.to_string()));
        BTreeSet::new()
    });
    let configs =
        config::listed(workspace, &settings, &families, &root_files).unwrap_or_else(|error| {
            problems.push(problem_check("workspace", error.to_string()));
            Vec::new()
        });
    Bindings {
        configs,
        problems,
        tools,
    }
}

fn lease_check(workspace: &Path) -> Option<dx_adopt::StatusCheck> {
    let (path, record) = lease_for_workspace(workspace)?;
    let detail = match (record.holder(true), record.branch.as_deref()) {
        (Some(holder), Some(branch)) => format!("{} held by {holder} on {branch}", path.display()),
        (Some(holder), None) => format!("{} held by {holder}", path.display()),
        (None, _) => format!("{} is free", path.display()),
    };
    Some(dx_adopt::StatusCheck {
        detail,
        hint: "dx worktree release frees this slot".to_owned(),
        name: "lease".to_owned(),
        status: "ok".to_owned(),
    })
}

fn remote_cache_check(
    workspace: &Path,
    policy: &BazelRcPolicy,
    reachable: &dyn Fn(&RemoteState) -> bool,
) -> dx_adopt::StatusCheck {
    let check = |status: &str, detail: String, hint: String| dx_adopt::StatusCheck {
        detail,
        hint,
        name: "remote_cache".to_owned(),
        status: status.to_owned(),
    };
    let state = match policy.remote.as_ref() {
        Ok(Some(state)) => state,
        Ok(None) => {
            return check(
                "ok",
                "the rc files name no remote cache".to_owned(),
                "add `common --remote_cache=<url>` to .bazelrc to share build outputs across checkouts and machines"
                    .to_owned(),
            );
        }
        Err(problem) => return check("warn", problem.to_string(), problem.hint().to_owned()),
    };
    let url = state.cache.url.clone();
    let key = if state.key_accepted {
        "accepted key"
    } else {
        "untested key"
    };
    let credential = match &state.status {
        RemoteStatus::TurnedOff => {
            return check(
                "warn",
                format!("{url} is off: {REMOTE_CACHE_OFF}=1"),
                format!("unset {REMOTE_CACHE_OFF}"),
            );
        }
        RemoteStatus::MissingKey(_)
        | RemoteStatus::RejectedKey(_)
        | RemoteStatus::UnreadableKey { .. } => {
            let message = state.gap().unwrap_or_default();
            let (detail, hint) = message.split_once("; ").unwrap_or((&message, ""));
            return check("warn", detail.to_owned(), hint.to_owned());
        }
        RemoteStatus::HelperFailed(error) => {
            return check(
                "warn",
                format!("{url} is off: cannot write its credential helper: {error}"),
                "make the user cache directory writable".to_owned(),
            );
        }
        RemoteStatus::Active(Credential::Env(name)) => format!("{key} from {name}"),
        RemoteStatus::Active(Credential::File(path)) => format!("{key} from {}", path.display()),
        RemoteStatus::Active(Credential::NotNeeded) => "no key needed".to_owned(),
        RemoteStatus::Active(Credential::RcFiles) => "credentials from the rc files".to_owned(),
    };
    let hits = match remote_cache::last_run(workspace) {
        Ok(Some(run)) => {
            let percent = run
                .remote
                .saturating_mul(100)
                .checked_div(run.actions())
                .unwrap_or(0);
            format!(
                "last run: {} of {} from the remote cache ({percent}%)",
                run.remote,
                counted(run.actions(), "action", "actions")
            )
        }
        Ok(None) => "no run recorded yet".to_owned(),
        Err(error) => error.to_string(),
    };
    if reachable(state) {
        check(
            "ok",
            format!("{url} reachable; {credential}; {hits}"),
            "every build uses the remote cache".to_owned(),
        )
    } else {
        check(
            "warn",
            format!("{url} unreachable; {credential}; {hits}"),
            format!(
                "check the network path to {}:{}; builds run locally until it answers",
                state.host, state.port
            ),
        )
    }
}

fn emit_status_json(
    invocation: &Invocation,
    report: &Report,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if let Err(exit) = emit_built(out, command_started(invocation.command.name(), "default")) {
        return exit;
    }
    for check in &report.checks {
        if let Err(exit) = emit_built(
            out,
            status_event(&StatusEvent {
                name: check.name.clone(),
                severity: severity(&check.status).to_owned(),
                detail: check.detail.clone(),
                hint: check.hint.clone(),
            }),
        ) {
            return exit;
        }
    }
    let events = report
        .bound
        .configs
        .iter()
        .map(config_file_event)
        .chain(report.bound.tools.iter().map(family_tools_event));
    for event in events {
        match event {
            Ok(item) => {
                if let Err(exit) = emit_event(out, &item) {
                    return exit;
                }
            }
            Err(error) => {
                return operational(
                    invocation,
                    out,
                    err,
                    ErrorCode::InvalidResult,
                    &error.to_string(),
                );
            }
        }
    }
    for capability in &report.records {
        match capability_event(capability) {
            Ok(event) => {
                if let Err(exit) = emit_event(out, &event) {
                    return exit;
                }
            }
            Err(error) => {
                return operational(
                    invocation,
                    out,
                    err,
                    ErrorCode::InvalidResult,
                    &error.to_string(),
                );
            }
        }
    }
    for file in &report.owned {
        match owned_file_event(file) {
            Ok(event) => {
                if let Err(exit) = emit_event(out, &event) {
                    return exit;
                }
            }
            Err(error) => {
                return operational(
                    invocation,
                    out,
                    err,
                    ErrorCode::InvalidResult,
                    &error.to_string(),
                );
            }
        }
    }
    if let Some((code, message)) = failure(&report.checks) {
        return operational(invocation, out, err, code, &message);
    }
    if let Err(exit) = emit_event(out, &command_finished(0, &FinishedCounts::default())) {
        return exit;
    }
    0
}

fn print_status_text(
    invocation: &Invocation,
    report: &Report,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if !report.checks.is_empty()
        && let Err(exit) = check_stdout_write(writeln!(
            out,
            "{}",
            dx_adopt::render_status_text(&report.checks)
        ))
    {
        return exit;
    }
    if report.passed > 0
        && !summaries_suppressed(invocation)
        && let Err(exit) = check_stdout_write(writeln!(
            out,
            "{} ok; run `dx status --all` to see every check",
            counted(report.passed, "check", "checks")
        ))
    {
        return exit;
    }
    let config_lines = report.bound.configs.iter().map(config_line);
    let tool_lines = report.bound.tools.iter().map(|entry| {
        format!(
            "tools {} {}: {}",
            entry.family,
            entry.capability,
            entry.tools.join(", ")
        )
    });
    for line in config_lines.chain(tool_lines) {
        if let Err(exit) = check_stdout_write(writeln!(out, "{line}")) {
            return exit;
        }
    }
    for capability in &report.records {
        if let Err(exit) = check_stdout_write(writeln!(out, "{}", capability_line(capability))) {
            return exit;
        }
    }
    for file in &report.owned {
        if let Err(exit) = check_stdout_write(writeln!(
            out,
            "file {} {} {}",
            file.path, file.owns, file.state
        )) {
            return exit;
        }
    }
    if let Some((code, message)) = failure(&report.checks) {
        return operational(invocation, out, err, code, &message);
    }
    0
}

pub(crate) fn execute_status(invocation: &Invocation, env: AdoptEnv<'_>) -> i32 {
    let AdoptEnv {
        workspace,
        runner,
        query_runner,
        out,
        err,
        ..
    } = env;
    let _files = FileSnapshot::begin();
    let tools = status_tools::managed_tools_check(workspace);
    let records = if invocation.capabilities {
        capabilities(&tools)
    } else {
        Vec::new()
    };
    let (owned, graph) = if invocation.files {
        match owned_files(workspace, query_runner, &invocation.bazel_startup_options) {
            Ok(files) => files,
            Err(error) => {
                return common::report_dx_error(
                    invocation.output,
                    out,
                    err,
                    ErrorCode::InitFailed,
                    &error,
                );
            }
        }
    } else {
        (Vec::new(), None)
    };
    let mut bound = bindings(workspace);
    let mut checks = dx_adopt::observed_status_checks(workspace, tools);
    checks.append(&mut bound.problems);
    checks.push(init_check(workspace));
    checks.extend(graph);
    if let Some(check) = lease_check(workspace) {
        checks.push(check);
    }
    let env_get = |name: &str| env::var(name).ok();
    checks.push(remote_cache_check(
        workspace,
        dx_process::rc::current(),
        &RemoteState::reachable,
    ));
    checks.extend(environment_checks(
        workspace,
        &Environment {
            env: &env_get,
            free_bytes: &|dir| runner.free_disk_bytes(dir),
            os: Os::host(),
            path: &env::var_os("PATH").unwrap_or_default(),
            startup_options: &invocation.bazel_startup_options,
        },
    ));
    if let Some(host) = plan::host_platform_key() {
        checks.extend(unsupported_checks(&host, &bound.tools));
    }
    let mut report = Report {
        bound,
        checks,
        owned,
        passed: 0,
        records,
    };
    if !invocation.all {
        let total = report.checks.len();
        report.checks.retain(|check| check.status != "ok");
        report.passed = total - report.checks.len();
        report.bound.configs.clear();
        report.bound.tools.clear();
    }
    if invocation.output == OutputMode::Json {
        return emit_status_json(invocation, &report, out, err);
    }
    print_status_text(invocation, &report, out, err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;
    use crate::test_support::{adopt, event_kinds, invocation, json_events, run, run_with};
    use dx_adopt::MODULE_VERSION;
    use dx_atomic_fs::path_io::read_to_string_if_exists;
    use dx_error::DxError;
    use dx_plan::args::Agent;
    use dx_plan::resolve::QueryResult;
    use dx_process::rc::RemoteSetup;
    use dx_process::{ChildStatus, Runner};
    use dx_testing::cli::{graph_rule_of_kind, graph_stdout, stderr_diagnostics};
    use dx_worktree::setup;
    use dx_worktree::setup::CLAUDE;
    use dx_worktree::setup::CODEX;
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{self, ErrorKind};

    #[test]
    fn owned_list_covers_preset_paths() {
        let scratch = dx_test_scratch::tempdir("dx-status-owned-");
        let owned: Vec<String> = init_files::plan(scratch.path(), "my_project", true, &Agent::ALL)
            .expect("plan")
            .into_iter()
            .map(|file| file.path)
            .collect();
        for path in dx_adopt::preset_paths() {
            assert!(owned.contains(&path), "{path}");
        }
    }

    fn text_lines(out: &str) -> BTreeMap<&str, &str> {
        out.lines()
            .filter_map(|line| line.split_once(": "))
            .collect()
    }

    fn check_line<'out>(out: &'out str, name: &str) -> Option<(&'out str, &'out str, &'out str)> {
        let (status, rest) = text_lines(out).get(name)?.split_once(" (")?;
        let (detail, hint) = rest.rsplit_once(") hint: ")?;
        Some((status, detail, hint))
    }

    fn error_codes(err: &str) -> Vec<&str> {
        stderr_diagnostics(err)
            .into_iter()
            .map(|found| found.0)
            .collect()
    }

    fn write_module(root: &Path) {
        fs::write(
            root.join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
    }

    #[test]
    fn status_inside_a_leased_slot_shows_the_lease_and_its_holder() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-lease-");
        let pool = scratch.path().join("pool");
        let slot = pool.join("3");
        fs::create_dir_all(&slot).expect("slot");
        fs::create_dir_all(pool.join(".dx")).expect("meta");
        let record = serde_json::json!({
            "slot": 3u32,
            "held": true,
            "branch": Some("feature/a".to_owned()),
            "last_branch": null,
            "session": Some("s1".to_owned()),
            "agent": null,
            "pid": Some(7u32),
            "pid_start": null,
            "boot_id": null,
            "gone": false,
            "stopped_at": null,
            "unclaimed": false,
            "broken": false,
            "leased_at": 0u32,
            "last_used": 0u32,
            "lock_digest": null,
        });
        fs::write(
            pool.join(".dx").join("3.json"),
            serde_json::to_vec(&record).expect("json"),
        )
        .expect("record");
        let check = lease_check(&slot).expect("lease check");
        assert_eq!(
            (check.name.as_str(), check.status.as_str(), check.detail),
            (
                "lease",
                "ok",
                format!("{} held by session s1 pid 7 on feature/a", slot.display())
            )
        );
        assert!(lease_check(scratch.path()).is_none());
    }

    #[test]
    fn remote_cache_check_reports_the_key_reach_and_last_hit_rate_without_the_key() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-remote-");
        let root = scratch.path();
        let policy = |rc: &str, header: Result<Option<&str>, DxError>| {
            let env = |name: &str| {
                (name == "XDG_CONFIG_HOME").then(|| root.join("config").display().to_string())
            };
            let read = |path: &Path| {
                if path == root.join(".bazelrc") {
                    return Some(rc.to_owned());
                }
                fs::read_to_string(path).ok()
            };
            let mut policy = BazelRcPolicy::from_env(&env, root, &read);
            policy.use_remote_cache(
                &RemoteSetup::new(&[], &|_, _| false, &|| {
                    header.clone().map(|name| name.map(str::to_owned))
                }),
                &env,
                &read_to_string_if_exists,
            );
            policy
        };
        let buildbuddy = "common --remote_cache=grpcs://remote.buildbuddy.io\n";
        for (rc, header, status, detail) in [
            ("", Ok(None), "ok", "the rc files name no remote cache"),
            (
                "common --remote_cache=grpcs://me:s3cr3t@cache.example\n",
                Ok(None),
                "warn",
                "dx finds no host in the --remote_cache of the rc files, so it adds no key",
            ),
            (
                buildbuddy,
                Err(DxError::failure("unreadable")),
                "warn",
                "dx cannot read its settings, so it adds no key for the remote cache",
            ),
        ] {
            let check = remote_cache_check(root, &policy(rc, header), &|_| true);
            assert_eq!(
                (
                    check.name.as_str(),
                    check.status.as_str(),
                    check.detail.as_str()
                ),
                ("remote_cache", status, detail)
            );
        }
        let keyed = || policy(buildbuddy, Ok(Some("x-buildbuddy-api-key")));
        let config = root.join("config");
        let key = config
            .join("dx")
            .join("remote-cache")
            .join("remote.buildbuddy.io");
        let missing = remote_cache_check(root, &keyed(), &|_| true);
        assert_eq!(
            (
                missing.status.as_str(),
                missing.detail.as_str(),
                missing.hint.clone()
            ),
            (
                "warn",
                "remote cache grpcs://remote.buildbuddy.io is off: no key found",
                format!(
                    "set DX_REMOTE_CACHE_KEY or write the key to {}",
                    key.display()
                )
            )
        );
        fs::create_dir_all(&key).expect("a directory as the key file");
        let unreadable = remote_cache_check(root, &keyed(), &|_| true);
        assert!(
            unreadable.detail.starts_with(&format!(
                "remote cache grpcs://remote.buildbuddy.io is off: cannot read {}: ",
                key.display()
            )),
            "{}",
            unreadable.detail
        );
        assert_eq!(
            (unreadable.status.as_str(), unreadable.hint.as_str()),
            ("warn", "make that file readable or set DX_REMOTE_CACHE_KEY")
        );
        fs::remove_dir(&key).expect("remove");
        fs::write(&key, "s3cr3t-value\n").expect("key");
        let fresh = remote_cache_check(root, &keyed(), &|_| true);
        let reached = format!(
            "grpcs://remote.buildbuddy.io reachable; untested key from {}",
            key.display()
        );
        assert_eq!(
            (fresh.status.as_str(), fresh.detail.clone()),
            ("ok", format!("{reached}; no run recorded yet"))
        );
        let tally = common::ActionTally::default();
        tally.record(&dx_output::lifecycle::ActionCounts {
            executed: 6,
            local: 1,
            remote: 3,
            ..dx_output::lifecycle::ActionCounts::default()
        });
        remote_cache::record_last_run(root, &tally);
        let ok = remote_cache_check(root, &keyed(), &|_| true);
        let last_run = "last run: 3 of 10 actions from the remote cache (30%)";
        assert_eq!(
            (ok.status.as_str(), ok.detail.clone()),
            ("ok", format!("{reached}; {last_run}"))
        );
        let record = dx_path::state::local_dir(root).join(dx_path::state::REMOTE_CACHE_LAST_RUN);
        let recorded = fs::read(&record).expect("record");
        fs::remove_file(&record).expect("remove");
        fs::create_dir_all(&record).expect("a directory as the record");
        let unread = remote_cache_check(root, &keyed(), &|_| true).detail;
        assert!(
            unread.starts_with(&format!("{reached}; cannot read {}: ", record.display())),
            "{unread}"
        );
        fs::remove_dir(&record).expect("remove");
        fs::write(&record, recorded).expect("record");
        let down = remote_cache_check(root, &keyed(), &|_| false);
        assert_eq!(
            (
                down.status.as_str(),
                down.detail.clone(),
                down.hint.as_str()
            ),
            (
                "warn",
                format!(
                    "grpcs://remote.buildbuddy.io unreachable; untested key from {}; {last_run}",
                    key.display()
                ),
                "check the network path to remote.buildbuddy.io:443; builds run locally until it answers"
            )
        );
        let with_state = |change: &dyn Fn(&mut RemoteState)| {
            let mut changed = keyed();
            if let Ok(Some(state)) = changed.remote.as_mut() {
                change(state);
            }
            remote_cache_check(root, &changed, &|_| true)
        };
        let accepted = with_state(&|state| state.key_accepted = true);
        assert_eq!(
            (accepted.status.as_str(), accepted.detail.clone()),
            (
                "ok",
                format!(
                    "grpcs://remote.buildbuddy.io reachable; accepted key from {}; {last_run}",
                    key.display()
                )
            )
        );
        let rejected = with_state(&|state| {
            state.status = RemoteStatus::RejectedKey(Credential::File(key.clone()));
        });
        assert_eq!(
            (
                rejected.status.as_str(),
                rejected.detail.clone(),
                rejected.hint.as_str()
            ),
            (
                "warn",
                format!(
                    "remote cache grpcs://remote.buildbuddy.io is off: it rejected the key from {}",
                    key.display()
                ),
                "write a working key to that file"
            )
        );
        for check in [missing, fresh, ok, down, accepted, rejected] {
            assert!(!check.detail.contains("s3cr3t") && !check.hint.contains("s3cr3t"));
        }
    }

    #[test]
    fn status_flags_a_missing_or_stale_agents_block_and_accepts_a_current_one() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-agents-");
        let root = scratch.path();
        let first = init_check(root);
        assert_eq!(
            (first.name.as_str(), first.status.as_str()),
            ("init", "warn")
        );
        let missing: Vec<&str> = first
            .detail
            .split("; ")
            .find_map(|clause| clause.strip_prefix("missing "))
            .map(|paths| paths.split(", ").collect())
            .unwrap_or_default();
        assert!(missing.contains(&"MODULE.bazel"), "{}", first.detail);
        let (code, _out, err) = run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            root,
        );
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(init_check(root).status, "ok");
        fs::write(
            root.join("AGENTS.md"),
            "# Mine\n<!-- dx:begin -->\n- old\n<!-- dx:end -->\n",
        )
        .expect("stale");
        let stale = init_check(root);
        assert_eq!(
            (stale.status.as_str(), stale.detail.as_str()),
            ("warn", "stale AGENTS.md")
        );
        let current = super::super::agents::expected(root).expect("block");
        fs::write(root.join("AGENTS.md"), current).expect("current");
        fs::remove_file(root.join(".claude/settings.json")).expect("rm");
        assert_eq!(init_check(root).status, "ok");
        fs::write(
            root.join(".claude/settings.json"),
            setup::settings_text(&CLAUDE),
        )
        .expect("settings");
        fs::write(root.join("CLAUDE.md"), "# Mine\n").expect("claude");
        let claude = init_check(root);
        assert_eq!(
            (claude.status.as_str(), claude.detail.as_str()),
            ("warn", "stale CLAUDE.md (lacks @AGENTS.md)")
        );
        fs::write(root.join("CLAUDE.md"), "@AGENTS.md\n").expect("claude");
        assert_eq!(init_check(root).status, "ok");
        #[cfg(unix)]
        {
            fs::remove_file(root.join("CLAUDE.md")).expect("rm");
            std::os::unix::fs::symlink("AGENTS.md", root.join("CLAUDE.md")).expect("link");
            assert_eq!(init_check(root).status, "ok");
        }
        fs::create_dir_all(root.join(".codex")).expect("dir");
        fs::write(root.join(".codex/hooks.json"), "{}\n").expect("codex");
        let lacks = setup::workspace_missing(root)
            .0
            .into_iter()
            .find(|entry| entry.0 == CODEX.path)
            .map(|entry| entry.1.join("; "))
            .expect("codex hooks lack entries");
        let codex = init_check(root);
        assert_eq!(
            (codex.status.as_str(), codex.detail.clone()),
            (
                "warn",
                format!("stale {} (lacks hooks: {lacks})", CODEX.path)
            )
        );
        fs::write(root.join(".codex/hooks.json"), setup::settings_text(&CODEX)).expect("codex");
        assert_eq!(init_check(root).status, "ok");
    }

    #[test]
    fn an_unreadable_hooks_file_is_named_beside_what_the_other_one_lacks() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-unreadable-hooks-");
        let root = scratch.path();
        let apply = invocation(&["init", "--apply", "--agents=claude,codex"]);
        assert_eq!(run(&apply, root).0, 0i32);
        assert_eq!(init_check(root).status, "ok");
        fs::write(root.join(CODEX.path), "{}\n").expect("codex");
        let settings = root.join(CLAUDE.path);
        fs::write(&settings, b"{} \xff").expect("not UTF-8");
        let unread = format!("cannot read {}", settings.display());
        let lacks = format!("stale {} (lacks hooks: ", CODEX.path);
        let status = init_check(root);
        assert_eq!(status.status, "warn");
        let (code, _out, err) = run(&invocation(&["init"]), root);
        assert_eq!(code, 1i32, "{err}");
        for shown in [&status.detail, &err] {
            assert!(shown.contains(&unread), "{shown}");
            assert!(shown.contains(&lacks), "{shown}");
        }
    }

    #[test]
    fn status_reports_a_matching_rules_dx_version() {
        let inv = invocation(&["status", "--all"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-status-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert_eq!(
            check_line(&out, "module").map(|line| line.0),
            Some("ok"),
            "{out}"
        );
    }

    #[test]
    fn status_shows_what_needs_attention_and_counts_the_rest() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-attention-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        fs::write(root.join("a.py"), "x = 1\n").expect("source");
        fs::write(root.join("ruff.toml"), "").expect("config");
        let json = |words: &[&str]| json_events(&run(&invocation(words), &root).1);
        let shown = json(&["status", "--output=json"]);
        let every = json(&["status", "--all", "--output=json"]);
        let severe: Vec<&serde_json::Value> = every
            .iter()
            .filter(|event| event["event"] == "status" && event["severity"] != "info")
            .collect();
        assert!(!severe.is_empty(), "{every:?}");
        let kept: Vec<&serde_json::Value> = shown
            .iter()
            .filter(|event| {
                event["event"] != "command_started" && event["event"] != "command_finished"
            })
            .collect();
        assert_eq!(kept, severe);

        let passed = test_support::events_of_kind(&every, "status").len() - severe.len();
        let summary = format!("{passed} checks ok; run `dx status --all` to see every check");
        let text = |words: &[&str]| run(&invocation(words), &root).1;
        let loud = text(&["status"]);
        assert_eq!(loud.lines().last(), Some(summary.as_str()), "{loud}");
        assert_eq!(loud.lines().count(), severe.len() + 1, "{loud}");
        let quiet = text(&["status", "--quiet"]);
        assert_eq!(quiet.lines().count(), severe.len(), "{quiet}");
        let all = text(&["status", "--all"]);
        assert!(!all.lines().any(|line| line == summary), "{all}");
    }

    #[test]
    fn status_json_streams_envelope() {
        let inv = invocation(&["status", "--all", "--output=json"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-json-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        let text = out;
        let events = json_events(&text);
        assert!(!events.is_empty(), "expected non-empty");
        for event in &events {
            assert!(event.get("schema").is_some(), "{event}");
            assert!(event.get("event").is_some(), "{event}");
        }
        let kinds = event_kinds(&events);
        assert_eq!(kinds[0], "command_started");
        assert_eq!(kinds[kinds.len() - 1], "command_finished");
        assert!(kinds.contains(&"status"), "{kinds:?}");
        assert!(!kinds.contains(&"error"), "{kinds:?}");
        assert_eq!(
            events.last().expect("finished")["exit_code"],
            serde_json::json!(0i32)
        );
        let status = events
            .iter()
            .find(|event| {
                event["event"] == serde_json::json!("status")
                    && event["name"] == serde_json::json!("module")
            })
            .expect("module status event");
        assert_eq!(status["severity"], serde_json::json!("info"));
        assert!(err.is_empty(), "{err:?}");
    }

    fn status_with(files: &[(&str, &str)], words: &[&str]) -> String {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-config-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        for &(name, text) in files {
            fs::write(root.join(name), text).expect("file");
        }
        run(&invocation(words), &root).1
    }

    #[test]
    fn status_without_a_root_config_lists_none() {
        let out = status_with(&[], &["status"]);
        assert!(
            text_lines(&out)
                .keys()
                .all(|key| !key.starts_with("config ")),
            "{out}"
        );
    }

    fn python_tools(tags: &str) -> BTreeMap<String, Vec<String>> {
        let module = module_with(tags);
        let files = [("a.py", "x = 1\n"), ("MODULE.bazel", module.as_str())];
        let out = status_with(&files, &["status", "--all"]);
        let text: BTreeMap<String, String> = text_lines(&out)
            .into_iter()
            .filter_map(|(key, value)| {
                let capability = key.strip_prefix("tools python ")?;
                Some((capability.to_owned(), value.to_owned()))
            })
            .collect();
        let json = json_events(&status_with(&files, &["status", "--all", "--output=json"]));
        let tools: BTreeMap<String, Vec<String>> = json
            .iter()
            .filter(|event| event["event"] == "tools" && event["family"] == "python")
            .map(|event| {
                let capability = event["capability"].as_str().expect("capability");
                let tools = serde_json::from_value(event["tools"].clone()).expect("tools");
                (capability.to_owned(), tools)
            })
            .collect();
        let joined: BTreeMap<String, String> = tools
            .iter()
            .map(|(capability, tools)| (capability.clone(), tools.join(", ")))
            .collect();
        assert_eq!(text, joined, "{out}");
        tools
    }

    #[test]
    fn status_lists_the_effective_tools_per_family() {
        let mut want = python_tools("");
        let lint = want.get_mut("lint").expect("default lint tools");
        assert!(lint.contains(&"typos".to_owned()), "{lint:?}");
        lint.retain(|tool| tool != "typos");
        assert!(!lint.is_empty(), "typos is the only default lint tool");
        let first = lint.remove(0);
        assert!(!want["format"].is_empty(), "{want:?}");
        want.extend([
            ("format".to_owned(), Vec::new()),
            ("typecheck".to_owned(), vec!["ty".to_owned()]),
        ]);
        want.retain(|_, tools| !tools.is_empty());
        assert_eq!(
            python_tools(&format!(
                "dx.settings(skip_tools = [\"typos\"])\ndx.tools(language = \"python\", format = [], lint = [\"-{first}\"], typecheck = [\"ty\"])"
            )),
            want
        );
    }

    fn module_with(tags: &str) -> String {
        format!(
            "bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\ndx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\n{tags}\n"
        )
    }

    #[test]
    fn status_warns_about_settings_it_cannot_load() {
        for (tag, want) in [
            ("dx.tools(language = \"nope\")", "unknown language `nope`"),
            ("dx.tool(language = \"go\")", "`dx` has no tag `tool`"),
        ] {
            let module = module_with(tag);
            let files = [("MODULE.bazel", module.as_str())];
            let events = json_events(&status_with(&files, &["status", "--output=json"]));
            let found: Vec<(&str, &str)> = events
                .iter()
                .filter(|event| event["event"] == "status" && event["name"] == "MODULE.bazel")
                .filter_map(|event| Some((event["severity"].as_str()?, event["detail"].as_str()?)))
                .collect();
            assert!(
                matches!(found[..], [("warning", detail)] if detail.contains(want)),
                "{tag}: {found:?}"
            );
        }
    }

    #[test]
    fn status_lists_the_root_config_of_a_detected_tool() {
        let files = [("a.py", "x = 1\n"), ("ruff.toml", "")];
        let out = status_with(&files, &["status", "--all"]);
        let lines = text_lines(&out);
        assert_eq!(
            lines.get("config ruff"),
            Some(&"ruff.toml  override of .cache/dx/config/ruff/base.toml"),
            "{out}"
        );
        assert_eq!(
            lines.get("config tombi"),
            Some(&".cache/dx/config/tombi/base.toml  dx base"),
            "{out}"
        );
        let json = json_events(&status_with(&files, &["status", "--all", "--output=json"]));
        let config = json
            .iter()
            .find(|event| event["event"] == "config_file" && event["tool"] == "ruff")
            .expect("ruff");
        assert_eq!(config["role"], "root");
        assert_eq!(config["path"], "ruff.toml");
        assert_eq!(config["edited"], false);
    }

    #[test]
    fn status_marks_a_root_config_with_the_override_header() {
        let files = [
            ("a.py", "x = 1\n"),
            ("ruff.toml", "# dx: override of base abc123\n[lint]\n"),
        ];
        let out = status_with(&files, &["status", "--all"]);
        assert_eq!(
            text_lines(&out).get("config ruff"),
            Some(&"ruff.toml  override of .cache/dx/config/ruff/base.toml  edited"),
            "{out}"
        );
    }

    fn assert_module_fails(module: &str, hint: &str) {
        for words in [vec!["status"], vec!["status", "--output=json"]] {
            let scratch = dx_test_scratch::tempdir("dx-adopt-status-module-");
            fs::write(scratch.path().join("MODULE.bazel"), module).expect("module");
            let (code, out, err) = run(&invocation(&words), scratch.path());
            assert_eq!(code, 1i32, "{words:?}: {module}: {err}");
            assert_eq!(
                stderr_diagnostics(&err),
                [(
                    ErrorCode::StatusCheckFailed.name(),
                    "failed checks: module (see hint)"
                )],
                "{err}"
            );
            if words.contains(&"--output=json") {
                let events = json_events(&out);
                let check = events
                    .iter()
                    .find(|event| event["name"] == serde_json::json!("module"))
                    .expect("module status event");
                assert_eq!(check["severity"], serde_json::json!("error"));
                assert_eq!(check["hint"], serde_json::json!(hint));
            } else {
                let check = check_line(&out, "module").expect("module line");
                assert_eq!((check.0, check.2), ("error", hint), "{out}");
            }
        }
    }

    #[test]
    fn status_without_a_rules_dx_dependency_points_at_init() {
        assert_module_fails("module(name = \"demo\")\n", "dx init");
    }

    #[test]
    fn status_points_a_wrong_rules_dx_version_at_the_upgrade_that_rewrites_it() {
        for version in ["9.9.9", "", "v1"] {
            assert_module_fails(
                &format!("bazel_dep(name = \"rules_dx\", version = \"{version}\")\n"),
                &format!("dx upgrade --to {MODULE_VERSION}"),
            );
        }
    }

    #[test]
    fn status_text_lists_every_command_and_workspace_tools() {
        let inv = invocation(&["status", "--capabilities"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-cap-text-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        let lines = text_lines(&out);
        let capabilities: BTreeSet<&str> = lines
            .keys()
            .filter_map(|key| key.strip_prefix("capability "))
            .collect();
        let expected: BTreeSet<&str> = Command::value_variants()
            .iter()
            .map(|command| command.name())
            .chain(["workspace:tools"])
            .collect();
        assert_eq!(capabilities, expected, "{out}");
        let fields: Vec<&str> = lines
            .get("capability workspace:tools")
            .and_then(|value| value.split_once(" [")?.1.strip_suffix(']'))
            .map(|fields| fields.split("; ").collect())
            .unwrap_or_default();
        assert!(fields.contains(&"availability: unknown"), "{out}");
    }

    fn state_of(out: &str, path: &str) -> String {
        out.lines()
            .find_map(|line| {
                let words: Vec<&str> = line.split(' ').collect();
                (words.len() == 4 && words[0] == "file" && words[1] == path)
                    .then(|| format!("{} {}", words[2], words[3]))
            })
            .unwrap_or_else(|| panic!("no file line for {path}: {out}"))
    }

    #[test]
    fn status_files_lists_every_planned_file_and_flags_a_stale_pin() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-files-");
        let root = scratch.path().to_path_buf();
        adopt(&root);
        let query = graph_answer(0, &[], "");
        let run = |inv: &Invocation, workspace: &Path| run_queried(inv, workspace, &query);
        let (code, out, err) = run(&invocation(&["status", "--files"]), &root);
        assert_eq!(code, 0i32, "{err}");
        let planned = init_files::plan(&root, "refresh", false, &[]).expect("plan");
        for file in &planned {
            let state = state_of(&out, &file.path);
            let expected = if file.ownership() == Ownership::Once {
                "yours"
            } else {
                "current"
            };
            assert_eq!(
                state,
                format!("{} {expected}", file.ownership().label()),
                "{}",
                file.path
            );
        }
        let ci = root.join(".github/workflows/ci.yml");
        let fresh = fs::read_to_string(&ci).expect("ci");
        let old = fresh.replace(dx_adopt::CONSUMER_WORKFLOW_PIN, "0.0.1");
        fs::write(&ci, old).expect("edit");
        let (_edit_code, edited_out, _edit_err) = run(&invocation(&["status", "--files"]), &root);
        assert_eq!(
            state_of(&edited_out, ".github/workflows/ci.yml"),
            "pin stale"
        );
        let (_json_code, json_out, _json_err) =
            run(&invocation(&["status", "--files", "--output=json"]), &root);
        let events = json_events(&json_out);
        let owned = test_support::events_of_kind(&events, "owned_file");
        assert_eq!(owned.len(), planned.len());
        assert!(owned.iter().any(|event| {
            event["path"] == ".github/workflows/ci.yml"
                && event["owns"] == "pin"
                && event["state"] == "stale"
        }));
    }

    struct Graph {
        answer: QueryResult,
        asked: Cell<usize>,
    }

    impl QueryRunner for Graph {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.asked.set(self.asked.get() + 1);
            Ok(self.answer.clone())
        }
    }

    fn graph_answer(code: i32, rules: &[String], stderr: &str) -> Graph {
        Graph {
            answer: QueryResult {
                code: Some(code),
                stdout: graph_stdout(rules).into_bytes(),
                stderr: stderr.as_bytes().to_vec(),
            },
            asked: Cell::new(0),
        }
    }

    fn run_queried(
        inv: &Invocation,
        root: &Path,
        query_runner: &dyn QueryRunner,
    ) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = execute_status(
            inv,
            AdoptEnv {
                query_runner,
                ..test_support::env(root, &mut out, &mut err)
            },
        );
        (
            code,
            String::from_utf8(out).expect("stdout"),
            String::from_utf8(err).expect("stderr"),
        )
    }

    const NO_PACKAGES: &str = "ERROR: Skipping '//...': no targets found beneath ''\n";

    #[test]
    fn status_files_asks_the_graph_whether_the_release_caller_is_needed() {
        let deployment = || graph_rule_of_kind("//app:from_a_macro", "deployment", &[], &[]);
        let bad = "ERROR: error loading package 'app': name 'x' is not defined\n";
        let stray =
            "load(\"@rules_dx//deploy:defs.bzl\", \"deployment\")\ndeployment(name = \"x\")\n";
        for (name, query, args, files, want, asked) in [
            (
                "macro",
                graph_answer(0, &[deployment()], ""),
                &["status", "--files"][..],
                &[][..],
                Some("absent"),
                1,
            ),
            (
                "text only",
                graph_answer(0, &[], ""),
                &["status", "--files"],
                &[("old/BUILD.bazel", stray)],
                None,
                1,
            ),
            (
                "unreadable",
                graph_answer(7, &[], bad),
                &["status", "--files"],
                &[],
                Some("unknown"),
                1,
            ),
            (
                "no package loads",
                graph_answer(3, &[], &format!("{bad}{NO_PACKAGES}")),
                &["status", "--files"],
                &[],
                Some("unknown"),
                1,
            ),
            (
                "no packages",
                graph_answer(3, &[], NO_PACKAGES),
                &["status", "--files"],
                &[],
                None,
                1,
            ),
            (
                "excluded folder does not load",
                graph_answer(3, &[], &format!("{bad}{NO_PACKAGES}")),
                &["status", "--files"],
                &[("app/BUILD.bazel", "# dx:exclude\nx\n")],
                None,
                1,
            ),
            (
                "only in an excluded folder",
                graph_answer(0, &[deployment()], ""),
                &["status", "--files"],
                &[("app/BUILD.bazel", "# dx:exclude\n")],
                None,
                1,
            ),
            (
                "caller exists",
                graph_answer(7, &[], bad),
                &["status", "--files"],
                &[(RELEASE_CALLER, "on: push\n")],
                Some("current"),
                0,
            ),
            (
                "gitlab",
                graph_answer(7, &[], bad),
                &["status", "--files"],
                &[(".gitlab-ci.yml", "stages: []\n")],
                None,
                0,
            ),
            (
                "no --files",
                graph_answer(7, &[], bad),
                &["status"],
                &[],
                None,
                0,
            ),
        ] {
            let scratch = dx_test_scratch::tempdir("dx-adopt-status-release-");
            let root = scratch.path();
            write_module(root);
            for &(path, text) in files {
                dx_test_scratch::write_file(root, path, text);
            }
            let (_code, out, _err) = run_queried(&invocation(args), root, &query);
            let line = format!("file {RELEASE_CALLER} pin ");
            let state = out.lines().find_map(|text| text.strip_prefix(&line));
            assert_eq!(state, want, "{name}: {out}");
            assert_eq!(query.asked.get(), asked, "{name}");
            let graph = check_line(&out, "graph");
            assert_eq!(graph.is_some(), want == Some("unknown"), "{name}: {out}");
            if let Some((severity, detail, _hint)) = graph {
                assert_eq!(severity, "warn");
                assert!(detail.contains("name 'x' is not defined"), "{detail}");
            }
        }
    }

    #[test]
    fn status_files_before_a_module_file_never_asks_bazel() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-no-module-");
        let query = graph_answer(7, &[], "ERROR: not a workspace\n");
        let (_code, out, _err) =
            run_queried(&invocation(&["status", "--files"]), scratch.path(), &query);
        assert_eq!(query.asked.get(), 0);
        assert!(!out.contains(RELEASE_CALLER), "{out}");
    }

    #[test]
    fn unreadable_files_are_named_by_init_and_status() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-unreadable-files-");
        for prefix in ["", "svc/"] {
            let dir = prefix.trim_end_matches('/');
            let words = |head: &[&str]| {
                let mut words = head.to_vec();
                words.extend((!dir.is_empty()).then_some(dir));
                invocation(&words)
            };
            let root = scratch.path().join(dir);
            let apply = words(&["init", "--apply", "--agents=claude,codex"]);
            let (applied, _apply_out, apply_err) = run(&apply, scratch.path());
            assert_eq!(applied, 0i32, "{apply_err}");
            let generated = root.join(".dx/bazelrc");
            fs::remove_file(&generated).expect("remove");
            fs::create_dir_all(&generated).expect("a directory as the generated file");
            let settings = root.join(CLAUDE.path);
            fs::write(&settings, b"{} \xff").expect("not UTF-8");
            for path in ["AGENTS.md", ".bazelrc"] {
                fs::write(root.join(path), b"\xff").expect("not UTF-8");
            }
            let (code, _out, err) = run(&words(&["init"]), scratch.path());
            assert_eq!(code, 1i32, "{err}");
            for whole in [
                format!("; cannot read {}: ", generated.display()),
                format!("cannot read {}: ", settings.display()),
                format!("; {prefix}AGENTS.md: "),
                format!("{prefix}.bazelrc: read .bazelrc: "),
            ] {
                assert!(err.contains(&whole), "{whole}: {err}");
            }
            assert!(!err.contains("svc/cannot read"), "{err}");
            let (_code, out, _err) = run(&invocation(&["status", "--files"]), &root);
            for path in [".dx/bazelrc", CLAUDE.path, "AGENTS.md", ".bazelrc"] {
                let state = state_of(&out, path);
                assert!(state.ends_with(" unreadable"), "{path}: {state}");
            }
        }
    }

    #[test]
    fn status_default_output_omits_file_records() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-nofiles-");
        let root = scratch.path().to_path_buf();
        adopt(&root);
        let (_code, out, _err) = run(&invocation(&["status"]), &root);
        assert!(out.lines().all(|line| !line.starts_with("file ")), "{out}");
    }

    #[test]
    fn status_default_output_omits_capability_records() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-compact-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        let json = invocation(&["status", "--output=json"]);
        let (code, out, err) = run(&json, &root);
        assert_eq!(code, 0i32, "{err}");
        let events = json_events(&out);
        let kinds = event_kinds(&events);
        assert!(!kinds.contains(&"capability"), "{kinds:?}");
        assert!(kinds.contains(&"status"), "{kinds:?}");
        assert_eq!(kinds[0], "command_started");
        assert_eq!(kinds[kinds.len() - 1], "command_finished");
        let text = invocation(&["status"]);
        let (plain_code, plain_out, plain_err) = run(&text, &root);
        assert_eq!(plain_code, 0i32, "{plain_err}");
        assert!(
            text_lines(&plain_out)
                .keys()
                .all(|key| !key.starts_with("capability ")),
            "{plain_out}"
        );
    }

    #[test]
    fn status_json_verbose_emits_no_capability_records() {
        let inv = invocation(&["status", "--output=json", "--verbose"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-verbose-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        let events = json_events(&out);
        let capabilities = test_support::events_of_kind(&events, "capability");
        assert!(capabilities.is_empty(), "{capabilities:?}");
    }

    #[test]
    fn status_json_streams_capability_records() {
        let inv = invocation(&["status", "--output=json", "--capabilities"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-cap-json-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        let events = json_events(&out);
        let capabilities = test_support::events_of_kind(&events, "capability");
        assert_eq!(capabilities.len(), Command::value_variants().len() + 1);
        let lint = capabilities
            .iter()
            .find(|event| event["name"] == serde_json::json!("lint"))
            .expect("lint record");
        assert_eq!(lint["source"], serde_json::json!("cli-grammar"));
        for (name, effect) in [
            ("lint", "apply"),
            ("check", "apply"),
            ("build", "none"),
            ("status", "none"),
        ] {
            let record = capabilities
                .iter()
                .find(|event| event["name"] == serde_json::json!(name))
                .expect("capability record");
            assert_eq!(record["effect"], serde_json::json!(effect), "{name}");
        }
        assert_eq!(lint["availability"], serde_json::json!("available"));
        let tools = capabilities
            .iter()
            .find(|event| event["name"] == serde_json::json!("workspace:tools"))
            .expect("tools record");
        assert_eq!(tools["availability"], serde_json::json!("unknown"));
        assert_eq!(tools["source"], serde_json::json!("workspace-record"));
    }

    #[test]
    fn status_reports_actionable_health_checks() {
        let inv = invocation(&["status", "--all", "--output=json"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-health-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join(".dx")).expect("dx");
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n",
        )
        .expect("module");
        let before = fs::read_dir(&root).expect("dir").count();
        let (code, out, _) = run(&inv, &root);
        assert_eq!(code, 1i32);
        let events = json_events(&out);
        let module = events
            .iter()
            .find(|event| event["name"] == serde_json::json!("module"))
            .expect("module check");
        assert_eq!(module["severity"], serde_json::json!("error"));
        assert!(module["hint"].as_str().expect("hint").starts_with("dx "));
        for name in ["bazel", "host", "tools"] {
            assert!(
                events
                    .iter()
                    .any(|event| event["name"] == serde_json::json!(name)),
                "{name}"
            );
        }
        assert_eq!(fs::read_dir(&root).expect("dir").count(), before);
        let error = events
            .iter()
            .find(|event| event["event"] == serde_json::json!("error"))
            .expect("error event");
        assert_eq!(
            error["code"],
            serde_json::json!(ErrorCode::StatusCheckFailed.name())
        );
        assert_eq!(
            error["message"],
            serde_json::json!("failed checks: module (see hint)")
        );
    }

    #[test]
    fn status_files_with_unloadable_settings_fails_with_init_failed() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-files-config-");
        let root = scratch.path().to_path_buf();
        write_module(&root);
        fs::write(root.join("MODULE.bazel"), module_with("dx.tools()")).expect("module");
        let (code, _out, err) = run(&invocation(&["status", "--files"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(error_codes(&err), ["init_failed"], "{err}");
    }

    #[test]
    fn a_missing_managed_tool_fails_status() {
        let inv = invocation(&["status", "--output=json", "--capabilities"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-tool-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join(".cache/dx/setups")).expect("setups");
        write_module(&root);
        fs::write(root.join(".cache/dx/setups/current"), "foreign").expect("foreign");
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 1i32);
        assert_eq!(
            error_codes(&err),
            [ErrorCode::StatusCheckFailed.name()],
            "{err}"
        );
        let events = json_events(&out);
        let tools = events
            .iter()
            .find(|event| {
                event["event"] == serde_json::json!("status")
                    && event["name"] == serde_json::json!("tools")
            })
            .expect("tools check");
        assert_eq!(tools["severity"], serde_json::json!("error"));
        let record = events
            .iter()
            .find(|event| event["name"] == serde_json::json!("workspace:tools"))
            .expect("tools record");
        assert_eq!(record["availability"], serde_json::json!("unavailable"));
    }

    #[test]
    fn status_reports_capabilities_alongside_a_failed_check() {
        let inv = invocation(&["status", "--output=json", "--capabilities"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-cap-fail-");
        let root = scratch.path().to_path_buf();
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n",
        )
        .expect("module");
        let (code, out, _) = run(&inv, &root);
        assert_eq!(code, 1i32);
        let events = json_events(&out);
        let module = events
            .iter()
            .find(|event| event["name"] == serde_json::json!("module"))
            .expect("module status event");
        assert_eq!(module["severity"], serde_json::json!("error"));
        let kinds = event_kinds(&events);
        assert!(kinds.contains(&"capability"), "{kinds:?}");
        assert_eq!(kinds[kinds.len() - 1], "command_finished");
    }

    #[test]
    fn disk_space_comes_from_the_runner() {
        struct Disk(Option<u64>);
        impl Runner for Disk {
            fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
                self.0
            }

            fn run(
                &self,
                _argv: &[String],
                _cwd: &Path,
                _env: &[(&str, &str)],
            ) -> io::Result<ChildStatus> {
                Ok(ChildStatus::exited(0))
            }
        }
        let scratch = dx_test_scratch::tempdir("dx-adopt-status-disk-");
        let inv = invocation(&["status", "--output=json", "--all"]);
        for (free, want) in [
            (None, None),
            (Some(0), Some("warning")),
            (Some(u64::MAX), Some("info")),
        ] {
            let (_code, out, _err) = run_with(&inv, scratch.path(), &Disk(free));
            let severity = json_events(&out)
                .into_iter()
                .find(|event| event["name"] == serde_json::json!("disk"))
                .map(|event| event["severity"].clone());
            assert_eq!(severity, want.map(serde_json::Value::from), "{free:?}");
        }
    }

    #[test]
    fn status_broken_pipe_returns_141() {
        for words in [vec!["status"], vec!["status", "--output=json"]] {
            let inv = invocation(&words);
            let scratch = dx_test_scratch::tempdir("dx-adopt-status-broken-");
            let root = scratch.path().to_path_buf();
            fs::create_dir_all(root.join(".dx")).expect("dx");
            write_module(&root);
            let mut err = Vec::new();
            let code = execute_status(
                &inv,
                test_support::env(
                    &root,
                    &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
                    &mut err,
                ),
            );
            assert_eq!(code, 128i32 + 13i32, "words: {words:?}");
        }
    }
}
