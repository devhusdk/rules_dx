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

use super::init_files;
use super::init_files::Drift;
use super::operational;
use super::status_tools;
use crate::exec::remote_cache;
use alloc::collections::BTreeSet;
use dx_adopt::FileSnapshot;
use dx_adopt::Ownership;
use dx_adopt::defaults::BuildSlots;
use dx_exec_core::common;
use dx_plan::args::grammar;
use dx_plan::plan;
use dx_plan::reports;
use dx_plan::slots;
use dx_process::remote_cache::{Credential, RemoteState, RemoteStatus, SWITCH_ENV};
use dx_worktree::pool::lease_for_workspace;
use std::env;
use std::fs;
use std::path::Path;

pub(crate) const CODE_STATUS_CHECK_FAILED: &str = "status_check_failed";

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

fn failure(checks: &[dx_adopt::StatusCheck]) -> Option<(&'static str, String)> {
    let failed: Vec<&str> = checks
        .iter()
        .filter(|check| check.status == "error")
        .map(|check| check.name.as_str())
        .collect();
    if failed.is_empty() {
        return None;
    }
    Some((
        CODE_STATUS_CHECK_FAILED,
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
        Ok(files) => init_files::drift(workspace, &files),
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

fn owned_files(workspace: &Path) -> Result<Vec<OwnedFileEvent>, dx_error::DxError> {
    let files = init_files::plan(workspace, "refresh", dx_adopt::is_fresh_dir(workspace), &[])
        .map_err(|error| super::from_adopt("", &error))?;
    let drift = init_files::drift(workspace, &files);
    let named = |list: &[String], path: &str| {
        list.iter().any(|entry| {
            entry == path
                || entry
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.starts_with(' '))
        })
    };
    Ok(files
        .iter()
        .map(|file| {
            let owns = file.ownership();
            let state = if named(&drift.missing, &file.path) {
                "missing"
            } else if named(&drift.absent, &file.path) {
                "absent"
            } else if named(&drift.stale, &file.path) {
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
        .collect())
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

fn family_tools(
    selection: &dx_config::Selection,
    detected: &BTreeSet<String>,
) -> Vec<FamilyToolsEvent> {
    let mut events = Vec::new();
    for (id, family) in &selection.families {
        if !detected.contains(id) {
            continue;
        }
        let capabilities = [
            ("lint", &family.lint),
            ("format", &family.format),
            ("typecheck", &family.typecheck),
            ("audit", &family.audit),
        ];
        for (capability, tools) in capabilities {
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

fn bindings(workspace: &Path) -> Bindings {
    let config = match dx_config::load(workspace) {
        Ok(config) => config,
        Err(error) => {
            return Bindings {
                configs: Vec::new(),
                tools: Vec::new(),
                problems: vec![problem_check("dx.toml", error.to_string())],
            };
        }
    };
    let families = dx_adopt::detected_families(workspace);
    let mut problems = Vec::new();
    let selection = dx_config::effective(config.as_ref());
    let tools = match &selection {
        Ok(selection) => family_tools(selection, &families),
        Err(error) => {
            problems.push(problem_check("dx.toml", error.to_string()));
            Vec::new()
        }
    };
    let mut root_files = BTreeSet::new();
    match fs::read_dir(workspace) {
        Ok(entries) => {
            root_files.extend(
                entries.filter_map(|entry| {
                    Some(entry.ok()?.file_name().to_string_lossy().into_owned())
                }),
            );
        }
        Err(error) => {
            problems.push(problem_check(
                "workspace",
                format!("cannot list the workspace: {error}"),
            ));
        }
    }
    let configs = if selection.is_err() {
        Vec::new()
    } else {
        match dx_generate::bound_configs(config.as_ref(), &families, &root_files) {
            Ok(configs) => configs
                .into_iter()
                .map(|(tool, file)| ConfigFileEvent {
                    tool: tool.to_owned(),
                    file,
                    role: "root".to_owned(),
                    base: None,
                    edited: None,
                    patch: None,
                })
                .collect(),
            Err(error) => {
                problems.push(problem_check("dx.toml", error.to_string()));
                Vec::new()
            }
        }
    };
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

fn slots_check(dir: &Path) -> Option<dx_adopt::StatusCheck> {
    let bad = slots::unusable_slot_files(dir);
    if bad.is_empty() {
        return None;
    }
    let list: Vec<String> = bad
        .iter()
        .map(|entry| format!("{} ({})", entry.0.display(), entry.1))
        .collect();
    Some(dx_adopt::StatusCheck {
        detail: format!("dx cannot use slot files: {}", list.join(", ")),
        hint: "fix the permissions of or remove these slot files".to_owned(),
        name: "slots".to_owned(),
        status: "warn".to_owned(),
    })
}

fn share_check(
    workspace: &Path,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Option<dx_adopt::StatusCheck> {
    let report = slots::share_report(workspace, env_get, BuildSlots::Auto)?;
    if report.held == 0 {
        return None;
    }
    Some(dx_adopt::StatusCheck {
        detail: format!(
            "{} of {} build slots held; a new run gets {} cpus and {} MB",
            report.held, report.count, report.next.cpus, report.next.memory_mb
        ),
        hint: "dx splits the machine across held build slots".to_owned(),
        name: "share".to_owned(),
        status: "ok".to_owned(),
    })
}

fn remote_cache_check(
    workspace: &Path,
    env_get: &dyn Fn(&str) -> Option<String>,
    reachable: &dyn Fn(&RemoteState) -> bool,
) -> dx_adopt::StatusCheck {
    let check = |status: &str, detail: String, hint: String| dx_adopt::StatusCheck {
        detail,
        hint,
        name: "remote_cache".to_owned(),
        status: status.to_owned(),
    };
    let Some(cache) = dx_process::remote_cache::configured(workspace) else {
        return check(
            "ok",
            "dx.toml names no remote cache".to_owned(),
            "add [cache] remote to dx.toml to share build outputs across checkouts and machines"
                .to_owned(),
        );
    };
    let Some(state) = RemoteState::resolve(cache, env_get, &|path| fs::read_to_string(path).ok())
    else {
        return check(
            "warn",
            "dx.toml [cache] remote has no host".to_owned(),
            "fix [cache] remote in dx.toml".to_owned(),
        );
    };
    let url = state.cache.url.clone();
    let credential = match &state.status {
        RemoteStatus::TurnedOff => {
            return check(
                "warn",
                format!("{url} is off: {SWITCH_ENV}=off"),
                format!("unset {SWITCH_ENV}"),
            );
        }
        RemoteStatus::MissingKey(_) => {
            let message = state.gap().unwrap_or_default();
            let (detail, hint) = message.split_once("; ").unwrap_or((&message, ""));
            return check("warn", detail.to_owned(), hint.to_owned());
        }
        RemoteStatus::Active(Credential::Env(name)) => format!("key from {name}"),
        RemoteStatus::Active(Credential::File(path)) => format!("key from {}", path.display()),
        RemoteStatus::Active(Credential::NotNeeded) => "no key needed".to_owned(),
    };
    let hits = remote_cache::last_run(workspace).map_or_else(
        || "no run recorded yet".to_owned(),
        |run| {
            let percent = run
                .remote
                .saturating_mul(100)
                .checked_div(run.actions())
                .unwrap_or(0);
            format!(
                "last run: {} of {} actions from the remote cache ({percent}%)",
                run.remote,
                run.actions()
            )
        },
    );
    if reachable(&state) {
        let hint = if dx_process::rc::current().rc_names_other_remote_cache("build", &[]) {
            "your rc files set another --remote_cache, so builds use that cache instead"
        } else {
            "dx turns the remote cache on for every build"
        };
        check(
            "ok",
            format!("{url} reachable; {credential}; {hits}"),
            hint.to_owned(),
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
    checks: &[dx_adopt::StatusCheck],
    bound: &Bindings,
    records: &[CapabilityEvent],
    owned: &[OwnedFileEvent],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if let Err(exit) = emit_built(out, command_started(invocation.command.name(), "default")) {
        return exit;
    }
    for check in checks {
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
    let events = bound
        .configs
        .iter()
        .map(config_file_event)
        .chain(bound.tools.iter().map(family_tools_event));
    for event in events {
        match event {
            Ok(item) => {
                if let Err(exit) = emit_event(out, &item) {
                    return exit;
                }
            }
            Err(error) => {
                return operational(invocation, out, err, "invalid_result", &error.to_string());
            }
        }
    }
    for capability in records {
        match capability_event(capability) {
            Ok(event) => {
                if let Err(exit) = emit_event(out, &event) {
                    return exit;
                }
            }
            Err(error) => {
                return operational(invocation, out, err, "invalid_result", &error.to_string());
            }
        }
    }
    for file in owned {
        match owned_file_event(file) {
            Ok(event) => {
                if let Err(exit) = emit_event(out, &event) {
                    return exit;
                }
            }
            Err(error) => {
                return operational(invocation, out, err, "invalid_result", &error.to_string());
            }
        }
    }
    if let Some((code, message)) = failure(checks) {
        return operational(invocation, out, err, code, &message);
    }
    if let Err(exit) = emit_event(out, &command_finished(0, &FinishedCounts::default())) {
        return exit;
    }
    0
}

fn print_status_text(
    invocation: &Invocation,
    checks: &[dx_adopt::StatusCheck],
    bound: &Bindings,
    records: &[CapabilityEvent],
    owned: &[OwnedFileEvent],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if let Err(exit) = check_stdout_write(writeln!(out, "{}", dx_adopt::render_status_text(checks)))
    {
        return exit;
    }
    let config_lines = bound
        .configs
        .iter()
        .map(|config| format!("config {}: {}", config.tool, config.file));
    let tool_lines = bound.tools.iter().map(|entry| {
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
    for capability in records {
        if let Err(exit) = check_stdout_write(writeln!(out, "{}", capability_line(capability))) {
            return exit;
        }
    }
    for file in owned {
        if let Err(exit) = check_stdout_write(writeln!(
            out,
            "file {} {} {}",
            file.path, file.owns, file.state
        )) {
            return exit;
        }
    }
    if let Some((code, message)) = failure(checks) {
        return operational(invocation, out, err, code, &message);
    }
    0
}

pub(crate) fn execute_status(
    invocation: &Invocation,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let _files = FileSnapshot::begin();
    let tools = status_tools::managed_tools_check(workspace);
    let records = if invocation.capabilities {
        capabilities(&tools)
    } else {
        Vec::new()
    };
    let owned = if invocation.files {
        match owned_files(workspace) {
            Ok(files) => files,
            Err(error) => {
                return common::report_dx_error(invocation.output, out, err, "init_failed", &error);
            }
        }
    } else {
        Vec::new()
    };
    let mut bound = bindings(workspace);
    let mut checks =
        dx_adopt::observed_status_checks(workspace, dx_adopt::read_version_pin(workspace), tools);
    checks.append(&mut bound.problems);
    checks.push(init_check(workspace));
    if let Some(check) = lease_check(workspace) {
        checks.push(check);
    }
    let env_get = |name: &str| env::var(name).ok();
    if let Some(check) = slots::slots_dir(&env_get).and_then(|dir| slots_check(&dir)) {
        checks.push(check);
    }
    if let Some(check) = share_check(workspace, &env_get) {
        checks.push(check);
    }
    let cache_dir = dx_process::rc::user_cache_dir(&env_get);
    checks.push(remote_cache_check(workspace, &env_get, &|state| {
        state.reachable(cache_dir.as_deref())
    }));
    if invocation.output == OutputMode::Json {
        return emit_status_json(invocation, &checks, &bound, &records, &owned, out, err);
    }
    print_status_text(invocation, &checks, &bound, &records, &owned, out, err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adopt::test_support;
    use crate::adopt::test_support::{event, event_kinds, invocation, json_events, run};
    use dx_adopt::MODULE_VERSION;
    use dx_plan::args::Agent;
    use dx_worktree::setup;
    use dx_worktree::setup::CLAUDE;
    use dx_worktree::setup::CODEX;
    use std::io::ErrorKind;

    #[test]
    fn owned_list_covers_preset_paths_and_no_launchers() {
        let scratch = dx_test_scratch::scratch("dx-status-owned-").unwrap();
        let owned: Vec<String> = init_files::plan(scratch.path(), "my_project", true, &Agent::ALL)
            .expect("plan")
            .into_iter()
            .map(|file| file.path)
            .collect();
        for path in ["dx", "tools/dx.cmd", "tools/bazel", "tools/bazel.bat"] {
            assert!(!owned.iter().any(|path_item| path_item == path), "{path}");
        }
        for path in dx_adopt::preset_paths() {
            assert!(owned.contains(&path), "{path}");
        }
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
        let scratch = dx_test_scratch::scratch("dx-adopt-status-lease-").unwrap();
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
        assert_eq!(check.name, "lease");
        assert!(
            check.detail.contains("session s1 pid 7"),
            "{}",
            check.detail
        );
        assert!(check.detail.contains("feature/a"), "{}", check.detail);
        assert!(lease_check(scratch.path()).is_none());
    }

    #[test]
    fn remote_cache_check_reports_the_key_reach_and_last_hit_rate_without_the_key() {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-remote-").unwrap();
        let root = scratch.path();
        let none = remote_cache_check(root, &|_| None, &|_| true);
        assert_eq!(
            (none.name.as_str(), none.status.as_str()),
            ("remote_cache", "ok")
        );
        assert!(none.detail.contains("no remote cache"), "{}", none.detail);
        fs::write(
            root.join("dx.toml"),
            "schema_version = 1\n[cache]\nremote = \"grpcs://remote.buildbuddy.io\"\nheader = \"x-buildbuddy-api-key\"\n",
        )
        .expect("dx.toml");
        let config = root.join("config");
        let env = |name: &str| (name == "XDG_CONFIG_HOME").then(|| config.display().to_string());
        let key = config
            .join("dx")
            .join("remote-cache")
            .join("remote.buildbuddy.io");
        let missing = remote_cache_check(root, &env, &|_| true);
        assert_eq!(missing.status, "warn");
        assert!(
            missing.detail.contains("no key found"),
            "{}",
            missing.detail
        );
        assert!(
            missing.hint.contains("DX_REMOTE_CACHE_KEY"),
            "{}",
            missing.hint
        );
        assert!(
            missing.hint.contains(&key.display().to_string()),
            "{}",
            missing.hint
        );
        fs::create_dir_all(key.parent().expect("parent")).expect("mkdir");
        fs::write(&key, "s3cr3t-value\n").expect("key");
        let fresh = remote_cache_check(root, &env, &|_| true);
        assert_eq!(fresh.status, "ok");
        assert!(
            fresh.detail.contains("no run recorded yet"),
            "{}",
            fresh.detail
        );
        let tally = crate::ActionTally::default();
        tally.record(&dx_output::lifecycle::ActionCounts {
            executed: 6,
            local: 1,
            remote: 3,
            ..dx_output::lifecycle::ActionCounts::default()
        });
        remote_cache::record_last_run(root, &tally);
        let ok = remote_cache_check(root, &env, &|_| true);
        assert_eq!(ok.status, "ok");
        for part in [
            "grpcs://remote.buildbuddy.io reachable",
            &format!("key from {}", key.display()),
            "3 of 10 actions from the remote cache (30%)",
        ] {
            assert!(ok.detail.contains(part), "{part}: {}", ok.detail);
        }
        let down = remote_cache_check(root, &env, &|_| false);
        assert_eq!(down.status, "warn");
        assert!(down.detail.contains("unreachable"), "{}", down.detail);
        assert!(
            down.hint.contains("remote.buildbuddy.io:443"),
            "{}",
            down.hint
        );
        for check in [missing, fresh, ok, down] {
            assert!(!check.detail.contains("s3cr3t") && !check.hint.contains("s3cr3t"));
        }
    }

    #[test]
    fn slots_check_names_unusable_slot_files_and_creates_nothing() {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-slots-").unwrap();
        let dir = scratch.path();
        assert!(slots_check(dir).is_none());
        fs::write(dir.join("slot-0.lock"), "").expect("file");
        fs::create_dir_all(dir.join("slot-1.lock")).expect("dir");
        fs::write(dir.join("other.txt"), "").expect("other");
        let check = slots_check(dir).expect("slots check");
        assert_eq!(check.name, "slots");
        assert_eq!(check.status, "warn");
        assert!(check.detail.contains("slot-1.lock"), "{}", check.detail);
        assert!(!check.detail.contains("slot-0.lock"), "{}", check.detail);
        assert_eq!(fs::read_dir(dir).expect("dir").count(), 3);
    }

    #[test]
    fn status_flags_a_missing_or_stale_agents_block_and_accepts_a_current_one() {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-agents-").unwrap();
        let root = scratch.path();
        let first = init_check(root);
        assert_eq!(
            (first.name.as_str(), first.status.as_str()),
            ("init", "warn")
        );
        assert!(
            first.detail.contains("missing MODULE.bazel"),
            "{}",
            first.detail
        );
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
        assert_eq!(stale.status, "warn");
        assert!(stale.detail.contains("stale AGENTS.md"), "{}", stale.detail);
        fs::write(root.join("AGENTS.md"), super::super::agents::block()).expect("current");
        fs::remove_file(root.join(".claude/settings.json")).expect("rm");
        assert_eq!(init_check(root).status, "ok");
        fs::write(
            root.join(".claude/settings.json"),
            setup::settings_text(&CLAUDE),
        )
        .expect("settings");
        fs::write(root.join("CLAUDE.md"), "# Mine\n").expect("claude");
        let claude = init_check(root);
        assert!(claude.detail.contains("CLAUDE.md"), "{}", claude.detail);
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
        let codex = init_check(root);
        assert_eq!(codex.status, "warn");
        assert!(
            codex
                .detail
                .contains(".codex/hooks.json (lacks hooks: PreToolUse (Bash)"),
            "{}",
            codex.detail
        );
        assert!(!codex.detail.contains(".claude"), "{}", codex.detail);
        fs::write(root.join(".codex/hooks.json"), setup::settings_text(&CODEX)).expect("codex");
        assert_eq!(init_check(root).status, "ok");
    }

    #[test]
    fn status_reports_pin_and_checks() {
        let inv = invocation(&["status"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-status-status-").unwrap();
        let root = scratch.path().to_path_buf();
        write_module(&root);
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(out.contains("pin: ok"));
    }

    #[test]
    fn status_json_streams_envelope() {
        let inv = invocation(&["status", "--output=json"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-status-json-").unwrap();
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
                    && event["name"] == serde_json::json!("pin")
            })
            .expect("pin status event");
        assert_eq!(status["severity"], serde_json::json!("info"));
        assert!(err.is_empty(), "{err:?}");
    }

    fn status_with(files: &[(&str, &str)], words: &[&str]) -> String {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-config-").unwrap();
        let root = scratch.path().to_path_buf();
        write_module(&root);
        for &(name, text) in files {
            fs::write(root.join(name), text).expect("file");
        }
        run(&invocation(words), &root).1
    }

    #[test]
    fn status_without_dx_toml_lists_no_config() {
        let out = status_with(&[], &["status"]);
        assert!(!out.contains("\nconfig "), "{out}");
    }

    #[test]
    fn status_lists_the_effective_tools_per_family() {
        let files = [
            ("a.py", "x = 1\n"),
            (
                "dx.toml",
                "schema_version = 1\nskip_tools = [\"typos\"]\n[families.python]\nformat = [\"-ruff\"]\n",
            ),
        ];
        let out = status_with(&files, &["status"]);
        assert!(out.contains("tools python lint: ruff\n"), "{out}");
        assert!(out.contains("tools python typecheck: ty\n"), "{out}");
        assert!(!out.contains("tools python format"), "{out}");
        let json = json_events(&status_with(&files, &["status", "--output=json"]));
        let lint = json
            .iter()
            .find(|event| {
                event["event"] == "tools"
                    && event["family"] == "python"
                    && event["capability"] == "lint"
            })
            .expect("python lint tools event");
        assert_eq!(lint["tools"], serde_json::json!(["ruff"]));
    }

    #[test]
    fn status_warns_about_a_dx_toml_it_cannot_load() {
        for text in [
            "schema_version = [\n",
            "schema_version = 1\nnosuchkey = 1\n",
        ] {
            let files = [("dx.toml", text)];
            let out = status_with(&files, &["status"]);
            assert!(out.contains("dx.toml: warn"), "{text}: {out}");
            let json = json_events(&status_with(&files, &["status", "--output=json"]));
            let check = json
                .iter()
                .find(|event| event["event"] == "status" && event["name"] == "dx.toml")
                .expect("dx.toml status event");
            assert_eq!(check["severity"], "warning", "{text}");
        }
    }

    #[test]
    fn status_warns_about_an_unknown_family() {
        let files = [(
            "dx.toml",
            "schema_version = 1\n[families.nosuchfamily]\nlint = []\n",
        )];
        let out = status_with(&files, &["status"]);
        assert_eq!(out.matches("dx.toml: warn").count(), 1, "{out}");
        assert!(out.contains("unknown family `nosuchfamily`"), "{out}");
    }

    #[test]
    fn status_lists_the_root_config_of_a_detected_tool() {
        let files = [("a.py", "x = 1\n"), ("ruff.toml", "")];
        let out = status_with(&files, &["status"]);
        assert!(out.contains("config ruff: ruff.toml\n"), "{out}");
        let json = json_events(&status_with(&files, &["status", "--output=json"]));
        let config = event(&json, "config_file");
        assert_eq!(config["tool"], "ruff");
        assert_eq!(config["file"], "ruff.toml");
    }

    fn assert_pin_warns(words: &[&str], root: &Path, hint: &str) {
        let inv = invocation(words);
        let (code, out, err) = run(&inv, root);
        assert_eq!(code, 1i32, "words: {words:?}: {err}");
        assert!(err.contains("failed checks: module"), "{err}");
        if words.contains(&"--output=json") {
            let events = json_events(&out);
            let pin = events
                .iter()
                .find(|event| event["name"] == serde_json::json!("pin"))
                .expect("pin status event");
            assert_eq!(pin["severity"], serde_json::json!("warning"));
            assert_eq!(pin["hint"], serde_json::json!(hint));
        } else {
            assert!(out.contains("pin: warn"), "{out}");
        }
    }

    #[test]
    fn status_other_version_pin_warns() {
        for words in [vec!["status"], vec!["status", "--output=json"]] {
            let scratch = dx_test_scratch::scratch("dx-adopt-status-mismatch-").unwrap();
            let root = scratch.path().to_path_buf();
            fs::write(
                root.join("MODULE.bazel"),
                "bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n",
            )
            .expect("module");
            assert_pin_warns(&words, &root, "dx upgrade");
        }
    }

    #[test]
    fn status_missing_pin_warns() {
        for words in [vec!["status"], vec!["status", "--output=json"]] {
            let scratch = dx_test_scratch::scratch("dx-adopt-status-missing-").unwrap();
            let root = scratch.path().to_path_buf();
            fs::write(root.join("MODULE.bazel"), "module(name = \"demo\")\n").expect("module");
            assert_pin_warns(&words, &root, "dx init --apply");
        }
    }

    #[test]
    fn status_empty_pin_warns() {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-empty-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"\")\n",
        )
        .expect("module");
        assert_pin_warns(&["status"], &root, "dx init --apply");
    }

    #[test]
    fn status_text_lists_every_command_and_workspace_tools() {
        let inv = invocation(&["status", "--capabilities"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-status-cap-text-").unwrap();
        let root = scratch.path().to_path_buf();
        write_module(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        for command in Command::value_variants() {
            assert!(
                out.contains(&format!("capability {}:", command.name())),
                "{out}"
            );
        }
        assert!(!out.contains("capability capabilities:"), "{out}");
        assert!(
            out.contains("capability workspace:tools:") && out.contains("availability: unknown"),
            "{out}"
        );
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
    fn status_files_lists_every_planned_file_and_flags_a_stale_dx_key() {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-files-").unwrap();
        let root = scratch.path().to_path_buf();
        let (init_code, _init_out, init_err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(init_code, 0i32, "{init_err}");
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
        let settings = root.join(".vscode/settings.json");
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&settings).expect("settings")).expect("json");
        value["files.watcherExclude"]["**/bazel-*/**"] = serde_json::json!(false);
        fs::write(&settings, value.to_string()).expect("edit");
        let (_edit_code, edited_out, _edit_err) = run(&invocation(&["status", "--files"]), &root);
        assert_eq!(state_of(&edited_out, ".vscode/settings.json"), "keys stale");
        let (_json_code, json_out, _json_err) =
            run(&invocation(&["status", "--files", "--output=json"]), &root);
        let events = json_events(&json_out);
        let owned = test_support::events_of_kind(&events, "owned_file");
        assert_eq!(owned.len(), planned.len());
        assert!(owned.iter().any(|event| {
            event["path"] == ".vscode/settings.json"
                && event["owns"] == "keys"
                && event["state"] == "stale"
        }));
    }

    #[test]
    fn status_default_output_omits_file_records() {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-nofiles-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        let (_code, out, _err) = run(&invocation(&["status"]), &root);
        assert!(!out.contains("\nfile "), "{out}");
    }

    #[test]
    fn status_default_output_omits_capability_records() {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-compact-").unwrap();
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
        assert!(!plain_out.contains("capability "), "{plain_out}");
    }

    #[test]
    fn status_json_verbose_emits_no_capability_records() {
        let inv = invocation(&["status", "--output=json", "--verbose"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-status-verbose-").unwrap();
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
        let scratch = dx_test_scratch::scratch("dx-adopt-status-cap-json-").unwrap();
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
        let inv = invocation(&["status", "--output=json"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-status-health-").unwrap();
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
        assert_eq!(error["code"], serde_json::json!(CODE_STATUS_CHECK_FAILED));
        assert_eq!(
            error["message"],
            serde_json::json!("failed checks: module (see hint)")
        );
    }

    #[test]
    fn health_findings_report_check_failed() {
        for words in [vec!["status"], vec!["status", "--output=json"]] {
            let inv = invocation(&words);
            let scratch = dx_test_scratch::scratch("dx-adopt-status-bare-").unwrap();
            let root = scratch.path().to_path_buf();
            fs::create_dir_all(root.join(".dx")).expect("dx");
            fs::write(root.join("MODULE.bazel"), "module(name = \"app\")\n").expect("module");
            let (code, out, err) = run(&inv, &root);
            assert_eq!(code, 1i32, "words: {words:?}");
            assert!(err.contains(CODE_STATUS_CHECK_FAILED), "{err}");
            assert!(out.contains("dx init"), "{out}");
        }
    }

    #[test]
    fn status_files_with_an_unloadable_dx_toml_fails_with_init_failed() {
        let scratch = dx_test_scratch::scratch("dx-adopt-status-files-config-").unwrap();
        let root = scratch.path().to_path_buf();
        write_module(&root);
        fs::write(root.join("dx.toml"), "schema_version = [\n").expect("config");
        let (code, _out, err) = run(&invocation(&["status", "--files"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("init_failed"), "{err}");
    }

    #[test]
    fn a_pin_mismatch_does_not_mask_other_findings() {
        let inv = invocation(&["status"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-status-both-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n",
        )
        .expect("module");
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 1i32);
        assert!(err.contains(CODE_STATUS_CHECK_FAILED), "{err}");
        assert!(out.contains("pin: warn"), "{out}");
    }

    #[test]
    fn a_missing_managed_tool_fails_status() {
        let inv = invocation(&["status", "--output=json", "--capabilities"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-status-tool-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join(".dx/local/setups")).expect("setups");
        write_module(&root);
        fs::write(root.join(".dx/local/setups/current"), "foreign").expect("foreign");
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 1i32);
        assert!(err.contains(CODE_STATUS_CHECK_FAILED), "{err}");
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
    fn status_reports_capabilities_alongside_a_pin_warning() {
        let inv = invocation(&["status", "--output=json", "--capabilities"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-status-cap-fail-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n",
        )
        .expect("module");
        let (code, out, _) = run(&inv, &root);
        assert_eq!(code, 1i32);
        let events = json_events(&out);
        let pin = events
            .iter()
            .find(|event| event["name"] == serde_json::json!("pin"))
            .expect("pin status event");
        assert_eq!(pin["severity"], serde_json::json!("warning"));
        let kinds = event_kinds(&events);
        assert!(kinds.contains(&"capability"), "{kinds:?}");
        assert_eq!(kinds[kinds.len() - 1], "command_finished");
    }

    #[test]
    fn status_broken_pipe_returns_141() {
        for words in [vec!["status"], vec!["status", "--output=json"]] {
            let inv = invocation(&words);
            let scratch = dx_test_scratch::scratch("dx-adopt-status-broken-").unwrap();
            let root = scratch.path().to_path_buf();
            fs::create_dir_all(root.join(".dx")).expect("dx");
            write_module(&root);
            let mut err = Vec::new();
            let code = execute_status(
                &inv,
                &root,
                &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
                &mut err,
            );
            assert_eq!(code, 128i32 + 13i32, "words: {words:?}");
        }
    }
}
