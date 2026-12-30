extern crate alloc;

mod lock_stamp;
mod locks;
mod targets;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
mod wheel_imports;
mod wiring;

use alloc::collections::BTreeSet;
use core::ops::Range;
use dx_atomic_fs::path_io::read_if_exists;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::{
    Env, PhaseEffects, PhaseKind, PhaseRun, bazel_failure_code, check_stdout_write,
    emit_bazel_exit, emit_built, emit_event, kept_child, operational_output, pre_exec,
    report_dx_error, resolve_failed, run_bazel_output,
};
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, change_value, command_finished, command_started,
    notice_value,
};
use dx_path::state::GENERATE_CLEAN;
use dx_plan::args::{GenerateRequest, Invocation, stamp_options};
use dx_plan::finalize::{FinalizeError, FinalizeInput, GazelleStatus, finalize};
use dx_plan::generate::{ProjectedManifest, project, refused_lines, render_diff, text_lines};
use dx_plan::plan::{
    GENERATE_ENV_DEPENDENCY_SETS, GENERATE_ENV_DROP_DEPS, GENERATE_ENV_INTENDED,
    GENERATE_ENV_LIST_UNRESOLVED, GENERATE_ENV_MODE, GENERATE_ENV_SCOPE, GENERATE_LIST_NEXT_RUN,
    generate_scope_json, generate_scope_visits, intended_path, patch_path, plan_generate,
};
use dx_plan::resolve::{ResolveError, ResolvedScope, module_head, resolve_for_generate};
use dx_process::root_lock::require_workspace_registries_to_build;
use dx_source_stamp::{SourceStamp, WorkspaceStamp};
use dx_tool_resolve::Bazel as _;
use locks::{dependency_set_rows, lock_sets, resolver_sets, root_lock};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fs;
use std::io::Write;
use std::path::Path;
use targets::run_targets;
use wheel_imports::{Unread, map_imports};
use wiring::{Wiring, wire, wire_module};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Launch {
    Again,
    First,
    Unchanged,
}

const MAX_RUNS: usize = 10;
const CLEAN: &[u8] = b"clean\n";

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Recorded {
    after: Vec<String>,
    before: Vec<String>,
    host: BTreeSet<String>,
    #[serde(deserialize_with = "read_notices", serialize_with = "write_notices")]
    notices: Vec<NoticeEvent>,
}

fn read_notices<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<NoticeEvent>, D::Error> {
    Vec::<RecordedNotice>::deserialize(from)?
        .into_iter()
        .map(|notice| {
            notice
                .event()
                .ok_or_else(|| D::Error::custom("unknown notice code"))
        })
        .collect()
}

fn write_notices<S: Serializer>(notices: &[NoticeEvent], to: S) -> Result<S::Ok, S::Error> {
    to.collect_seq(notices.iter().map(RecordedNotice::from))
}

#[derive(Serialize, Deserialize)]
struct RecordedNotice {
    code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fix: Option<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    import: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    labels: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    related_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<Vec<String>>,
    severity: String,
}

impl From<&NoticeEvent> for RecordedNotice {
    fn from(notice: &NoticeEvent) -> Self {
        Self {
            code: notice.code.name().to_owned(),
            fix: notice.fix.clone(),
            import: notice.import.clone(),
            labels: notice.labels.clone(),
            language: notice.language.clone(),
            message: notice.message.clone(),
            path: notice.path.clone(),
            related_command: notice.related_command.clone(),
            scope: notice.scope.clone(),
            severity: notice.severity.clone(),
        }
    }
}

impl RecordedNotice {
    fn event(self) -> Option<NoticeEvent> {
        Some(NoticeEvent {
            code: NoticeCode::parse(&self.code)?,
            fix: self.fix,
            import: self.import,
            labels: self.labels,
            language: self.language,
            message: self.message,
            path: self.path,
            related_command: self.related_command,
            scope: self.scope,
            severity: self.severity,
        })
    }
}

struct Generated {
    bazel_code: i32,
    gazelle: GazelleStatus,
    projected: ProjectedManifest,
}

fn bazel_failed_message(code: i32) -> String {
    format!("Bazel generate failed with exit {code}; results are incomplete")
}

fn finish_incomplete_generate(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    code: i32,
) -> i32 {
    if output == OutputMode::Json {
        if code != 0i32
            && let Err(exit) = emit_bazel_exit(
                out,
                bazel_failure_code(code),
                &bazel_failed_message(code),
                code,
            )
        {
            return kept_child(err, code, exit);
        }
        let finished = command_finished(
            code,
            &FinishedCounts {
                results_complete: Some(false),
                ..FinishedCounts::default()
            },
        );
        if let Err(exit) = emit_event(out, &finished) {
            return kept_child(err, code, exit);
        }
    }
    code
}

#[inline]
#[must_use]
pub fn execute_generate(invocation: &Invocation, env: Env<'_>) -> i32 {
    let request = match invocation.generate_request() {
        Ok(request) => request,
        Err(message) => {
            let Env { out, err, .. } = env;
            return pre_exec(invocation.output, out, err, message.message());
        }
    };
    execute_generate_request(&request, env)
}

#[inline]
#[must_use]
pub fn execute_generate_request(request: &GenerateRequest, env: Env<'_>) -> i32 {
    run_generate_request(
        request,
        env,
        &mut PhaseKind::Selection,
        &mut PhaseEffects::default(),
    )
}

#[inline]
#[must_use]
pub fn execute_generate_phase(request: &GenerateRequest, env: Env<'_>) -> PhaseRun {
    let mut kind = PhaseKind::Selection;
    let mut effects = PhaseEffects::default();
    let code = run_generate_request(request, env, &mut kind, &mut effects);
    PhaseRun {
        code,
        kind,
        effects,
    }
}

fn run_generate_request(
    request: &GenerateRequest,
    mut env: Env<'_>,
    kind: &mut PhaseKind,
    effects: &mut PhaseEffects,
) -> i32 {
    let resolved = match resolve_for_generate(&request.targets, env.tree) {
        Ok(resolved) => resolved,
        Err(error) => return resolve_failed(request.common.output, env.out, env.err, &error),
    };
    if let Err(error) = dx_settings::load(env.workspace) {
        let invalid = ResolveError::Config(error);
        return resolve_failed(request.common.output, env.out, env.err, &invalid);
    }
    let apply = request.applies();
    if apply
        && let Err(error) = require_workspace_registries_to_build(
            env.workspace,
            &module_head(&request.bazel_options, request.bazel_head().startup),
            "build",
        )
    {
        return report_dx_error(
            request.common.output,
            env.out,
            env.err,
            ErrorCode::LockFailed,
            &DxError::new(error.kind(), error.to_string()),
        );
    }
    let workspace_stamp = (!apply).then(|| WorkspaceStamp::new(env.workspace));
    let clean_stamp = workspace_stamp
        .as_ref()
        .map(|stamp| clean_stamp(request, &env, &resolved, stamp));
    let recorded = clean_stamp
        .as_ref()
        .and_then(SourceStamp::read)
        .and_then(|body| recorded_run(&body))
        .filter(|run| {
            run.host
                .iter()
                .all(|input| dx_source_stamp::host_inputs::holds(input))
        });
    let unchanged = recorded.is_some();
    let committed_lock = if apply || unchanged {
        None
    } else {
        match read_if_exists(&env.workspace.join(dx_process::root_lock::ROOT_LOCK)) {
            Ok(found) => found,
            Err(error) => {
                return operational_output(
                    request.common.output,
                    env.out,
                    env.err,
                    ErrorCode::LockFailed,
                    &format!("{} not read: {error}", dx_process::root_lock::ROOT_LOCK),
                );
            }
        }
    };
    let (mut wiring, unlocked, after, notices) = if let Some(run) = recorded {
        (
            replay_notes(env.err, run.before),
            Some(Vec::new()),
            run.after,
            run.notices,
        )
    } else {
        let (wiring, unlocked) = wire_module(request, &mut env);
        (wiring, unlocked, Vec::new(), Vec::new())
    };
    let locks_from = wiring.notices.len();
    let sets = resolver_sets(
        &mut env,
        &mut wiring,
        unlocked.as_deref().unwrap_or_default(),
    );
    if (apply || !unchanged)
        && let (Some(manifests), Some(found)) = (unlocked.as_deref(), sets.as_deref())
    {
        lock_sets(request, &mut env, &mut wiring, found, manifests, &resolved);
    }
    wiring.record_accepted_locks();
    let locks = locks_from..wiring.notices.len();
    let declared = dependency_set_rows(env.tree);
    let launch = if unchanged {
        Launch::Unchanged
    } else {
        Launch::First
    };
    let said = wiring.notices.len();
    let Generated {
        bazel_code,
        mut projected,
        gazelle,
    } = match launch_generate(
        request,
        &mut env,
        kind,
        &resolved,
        launch,
        declared.as_deref(),
        &wiring.notices,
    )
    .and_then(|generated| {
        let mut again = |env_2: &mut Env<'_>, kind_2: &mut PhaseKind| {
            launch_generate(
                request,
                env_2,
                kind_2,
                &resolved,
                Launch::Again,
                declared.as_deref(),
                &[],
            )
        };
        if apply {
            settle(request, &mut env, &mut wiring, kind, generated, &mut again)
        } else {
            Ok(generated)
        }
    }) {
        Ok(generated) => generated,
        Err(exit) => return exit,
    };
    if unchanged {
        projected.notices = notices;
        for note in after {
            wiring.info(env.err, note);
        }
    } else {
        wire(
            env.workspace,
            apply,
            env.err,
            &mut wiring,
            "loaded rule sets",
            "a bazel_dep for each module the BUILD files use",
            dx_adopt::plan_loaded_deps(env.tree).map(|plan| (plan.notes, plan.edit)),
        );
    }
    let follows = if request.list_unresolved {
        let locking = wiring.notices.get(locks.clone()).unwrap_or_default();
        let left_out = leave_out_unplaced(&mut projected.notices, locking);
        (left_out > 0).then(|| {
            format!("{left_out} unresolved imports are not listed until every lock is written")
        })
    } else {
        let unresolved = projected
            .errors
            .iter()
            .filter(|error| error.kind.as_deref() == Some("unresolved_import"))
            .count();
        let wired = wiring.notices.get(..said).unwrap_or_default();
        (unresolved > 0 && wiring_failed(wired)).then(|| {
            format!("fix the failed step above first: {unresolved} unresolved imports may follow from it")
        })
    };
    if let Some(note) = follows {
        wiring.info(env.err, note);
    }
    let at_root = generate_scope_visits(&resolved, ".");
    if apply && at_root && matches!(gazelle, GazelleStatus::Completed) {
        run_targets(request, &mut env, &mut wiring);
    }
    if apply || !unchanged {
        root_lock(
            request,
            &mut env,
            &mut wiring,
            at_root,
            committed_lock.as_deref(),
        );
    }
    let mut code = projected.exit_code(match gazelle {
        GazelleStatus::Failed(failed) => failed,
        GazelleStatus::Completed => 0,
    });
    if code == 0i32 && wiring.dirty(apply) {
        code = 1i32;
    }
    if let Some(stamp) = clean_stamp.as_ref().filter(|_| !unchanged)
        && code == 0i32
        && matches!(gazelle, GazelleStatus::Completed)
        && projected.is_clean()
        && (!apply || wiring.notices.is_empty())
        && let Some(host) = recorded_host_inputs(request, &env)
    {
        stamp.write(&clean_body(&wiring, locks, &projected.notices, host));
    }
    let next_kind = generate_kind(code, gazelle, projected.results_complete);
    *effects = PhaseEffects {
        changes: u64::try_from(projected.files.len()).unwrap_or(u64::MAX),
        applied: projected.applied(),
        not_applied: projected.not_applied(),
    };
    if request.common.output == OutputMode::Json {
        let unsaid = wiring.notices.get(said..).unwrap_or_default();
        if let Err(exit) =
            emit_generate_events(request, &mut env, unsaid, &projected, gazelle, bazel_code)
        {
            return exit;
        }
        *kind = next_kind;
        let finished = command_finished(code, &projected.finished_counts());
        if let Err(exit) = emit_event(env.out, &finished) {
            return kept_child(env.err, bazel_code, exit);
        }
        return code;
    }
    if let Err(exit) = emit_generate_report(request, &mut env, &projected, bazel_code) {
        return exit;
    }
    *kind = next_kind;
    code
}

fn recorded_host_inputs(request: &GenerateRequest, env: &Env<'_>) -> Option<BTreeSet<String>> {
    let output_base = QueryBazel {
        query_runner: env.query_runner,
        startup: &request.bazel_startup_options,
        workspace: env.workspace,
    }
    .output_base()
    .ok()?;
    dx_source_stamp::host_inputs::recorded(env.workspace, Path::new(&output_base)).ok()
}

fn clean_body(
    wiring: &Wiring<'_>,
    locks: Range<usize>,
    notices: &[NoticeEvent],
    host: BTreeSet<String>,
) -> Vec<u8> {
    let messages = |events: &[NoticeEvent]| -> Vec<String> {
        events.iter().map(|notice| notice.message.clone()).collect()
    };
    let recorded = Recorded {
        after: messages(wiring.notices.get(locks.end..).unwrap_or_default()),
        before: messages(wiring.notices.get(..locks.start).unwrap_or_default()),
        host,
        notices: notices.to_vec(),
    };
    let mut body = CLEAN.to_vec();
    body.extend(serde_json::to_vec(&recorded).unwrap_or_default());
    body
}

fn recorded_run(body: &[u8]) -> Option<Recorded> {
    serde_json::from_slice(body.strip_prefix(CLEAN)?).ok()
}

fn replay_notes(err: &mut dyn Write, notes: Vec<String>) -> Wiring<'static> {
    let mut wiring = Wiring::default();
    for note in notes {
        wiring.info(err, note);
    }
    wiring
}

fn clean_stamp<'stamp>(
    request: &GenerateRequest,
    env: &Env<'_>,
    resolved: &ResolvedScope,
    stamp: &'stamp WorkspaceStamp,
) -> SourceStamp<'stamp> {
    let key = [
        GENERATE_CLEAN.to_owned(),
        generate_scope_json(resolved),
        stamp_options(&request.bazel_options).join("\0"),
        request.bazel_startup_options.join("\0"),
    ];
    SourceStamp::new(
        stamp,
        GENERATE_CLEAN,
        &key,
        &request.bazel_startup_options,
        &request.bazel_options,
        env.runner.vars(),
    )
}

type Relaunch<'run> = dyn FnMut(&mut Env<'_>, &mut PhaseKind) -> Result<Generated, i32> + 'run;

fn settle(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring<'_>,
    kind: &mut PhaseKind,
    first: Generated,
    again: &mut Relaunch<'_>,
) -> Result<Generated, i32> {
    let mut generated = first;
    let mut all = generated.projected.clone();
    let mut looked_up = Vec::new();
    for run in 1..=MAX_RUNS {
        if !generated.projected.is_clean() {
            wiring.wrote();
        }
        let mut imports = generated.projected.unresolved.clone();
        imports.retain(|import| !looked_up.contains(import));
        let unread = if generated.projected.errors.is_empty() {
            Unread::Warns
        } else {
            Unread::Fails
        };
        let mapped = map_imports(env, wiring, &imports, unread, &request.bazel_head());
        looked_up.extend(imports);
        if mapped {
            wiring.wrote();
        }
        let lists = run == 1 && request.list_unresolved && !generated.projected.errors.is_empty();
        if !mapped && !lists && generated.projected.applied() == 0 {
            generated.projected = all;
            return Ok(generated);
        }
        if run < MAX_RUNS {
            generated = again(env, kind)?;
            all = all.followed_by(generated.projected.clone());
        }
    }
    *kind = PhaseKind::NonConvergence;
    let paths: Vec<&str> = generated
        .projected
        .files
        .iter()
        .map(|file| file.change.path.as_str())
        .collect();
    Err(operational_output(
        request.common.output,
        env.out,
        env.err,
        ErrorCode::NotConverged,
        &format!(
            "{MAX_RUNS} runs of generate did not settle; the last one still changed {}",
            paths.join(", ")
        ),
    ))
}

fn launch_generate(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    resolved: &ResolvedScope,
    launch: Launch,
    dependency_sets: Option<&str>,
    known: &[NoticeEvent],
) -> Result<Generated, i32> {
    let apply = request.applies();
    let patch = patch_path(env.temp_dir, env.pid, env.nonce);
    let patch_arg = (!apply).then(|| patch.display().to_string());
    dx_atomic_fs::discard_file(&patch);
    let plan = match plan_generate(
        resolved,
        &request.bazel_options,
        !apply,
        &request.bazel_startup_options,
        patch_arg.as_deref(),
    ) {
        Ok(plan) => plan,
        Err(error) => {
            return Err(pre_exec(
                request.common.output,
                env.out,
                env.err,
                &format!("{error}"),
            ));
        }
    };
    *kind = PhaseKind::Tool;
    let mode = if apply { "default" } else { "check" };
    if launch == Launch::Again {
        dx_atomic_fs::discard_file(intended_path(env.temp_dir, env.pid, env.nonce));
    } else if request.common.output == OutputMode::Json {
        let requested = if request.applies() {
            "default"
        } else {
            "check"
        };
        emit_built(env.out, command_started("generate", requested))?;
        for notice in known {
            emit_built(env.out, Ok(notice_value(notice)))?;
        }
    } else if request.chatty() {
        check_stdout_write(writeln!(env.out, "{}", plan.summary))?;
    }
    if launch == Launch::Unchanged {
        return Ok(Generated {
            bazel_code: 0i32,
            gazelle: GazelleStatus::Completed,
            projected: ProjectedManifest::clean(),
        });
    }
    let intended = intended_path(env.temp_dir, env.pid, env.nonce);
    let intended_str = intended.display().to_string();
    let scope_json = generate_scope_json(resolved);
    let mut dispatch = vec![
        (GENERATE_ENV_INTENDED, intended_str.as_str()),
        (GENERATE_ENV_SCOPE, scope_json.as_str()),
        (GENERATE_ENV_MODE, mode),
    ];
    if request.drop_deps {
        dispatch.push((GENERATE_ENV_DROP_DEPS, "1"));
    }
    if request.list_unresolved {
        let run = if launch == Launch::Again {
            "1"
        } else {
            GENERATE_LIST_NEXT_RUN
        };
        dispatch.push((GENERATE_ENV_LIST_UNRESOLVED, run));
    }
    dispatch.extend(dependency_sets.map(|sets| (GENERATE_ENV_DEPENDENCY_SETS, sets)));
    let bazel_code = match run_bazel_output(
        request.common.output,
        env.out,
        env.err,
        env.workspace,
        env.runner,
        &plan.argv,
        &dispatch,
    ) {
        Ok(code) => code,
        Err(exit) => {
            dx_atomic_fs::discard_file(&intended);
            dx_atomic_fs::discard_file(&patch);
            *kind = PhaseKind::Host;
            return Err(exit);
        }
    };
    let patch_written = fs::metadata(&patch).is_ok_and(|meta| meta.len() > 0);
    dx_atomic_fs::discard_file(&patch);
    read_generated(request, env, kind, &intended, bazel_code, patch_written)
}

fn read_generated(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    intended: &Path,
    bazel_code: i32,
    patch_written: bool,
) -> Result<Generated, i32> {
    let apply = request.applies();
    let read = read_if_exists(intended).map_err(|error| error.to_string());
    let found = read.and_then(|bytes| {
        bytes.ok_or_else(|| "generate completed without a result manifest".to_owned())
    });
    let witness = match found {
        Ok(bytes) => bytes,
        Err(message) => {
            if bazel_code != 0i32 {
                *kind = PhaseKind::from_bazel_exit(bazel_code, false);
                return Err(finish_incomplete_generate(
                    request.common.output,
                    env.out,
                    env.err,
                    bazel_code,
                ));
            }
            *kind = PhaseKind::Incomplete;
            return Err(operational_output(
                request.common.output,
                env.out,
                env.err,
                ErrorCode::InvalidResult,
                &message,
            ));
        }
    };
    let finalized = finalize(&FinalizeInput {
        bazel_code,
        check: !apply,
        intended_json: &witness,
        patch_written,
        workspace: env.workspace,
    })
    .and_then(|finalized| {
        project(&finalized.manifest)
            .map(|projected| (projected, finalized.gazelle))
            .map_err(FinalizeError::Invalid)
    });
    let (projected, gazelle) = match finalized {
        Ok(result) => result,
        Err(FinalizeError::IncompleteCheck) => {
            *kind = if bazel_code == 0i32 {
                PhaseKind::Incomplete
            } else {
                failed_generate(PhaseKind::from_bazel_exit(bazel_code, false))
            };
            return Err(finish_incomplete_generate(
                request.common.output,
                env.out,
                env.err,
                bazel_code,
            ));
        }
        Err(error) => {
            *kind = PhaseKind::Incomplete;
            return Err(operational_output(
                request.common.output,
                env.out,
                env.err,
                ErrorCode::InvalidResult,
                &format!("invalid generation manifest: {error}"),
            ));
        }
    };
    Ok(Generated {
        bazel_code,
        gazelle,
        projected,
    })
}

fn wiring_failed(notices: &[NoticeEvent]) -> bool {
    notices
        .iter()
        .any(|notice| notice.code == NoticeCode::WiringFailed)
}

fn leave_out_unplaced(notices: &mut Vec<NoticeEvent>, locking: &[NoticeEvent]) -> usize {
    if !wiring_failed(locking) {
        return 0;
    }
    let listed = notices.len();
    notices.retain(|notice| notice.fix.is_none());
    listed - notices.len()
}

fn emit_generate_events(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring_notices: &[NoticeEvent],
    projected: &ProjectedManifest,
    gazelle: GazelleStatus,
    bazel_code: i32,
) -> Result<(), i32> {
    for file in projected.sorted_files() {
        let (effect, reason) = ProjectedManifest::effect_of(file);
        let change = change_value(&file.change, effect, reason, request.common.include_edits);
        if let Err(exit) = emit_event(env.out, &change) {
            return Err(kept_child(env.err, bazel_code, exit));
        }
    }
    for notice in wiring_notices.iter().chain(&projected.notices) {
        if let Err(exit) = emit_event(env.out, &notice_value(notice)) {
            return Err(kept_child(env.err, bazel_code, exit));
        }
    }
    for generation_error in &projected.errors {
        let package = generation_error
            .package
            .as_deref()
            .filter(|path| !path.is_empty());
        if let Err(exit) = emit_built(
            env.out,
            dx_output::generation_error_event(
                ErrorCode::GenerationFailed,
                &generation_error.message,
                package,
                Some("execute"),
                &dx_output::GenerationDetail {
                    language: &generation_error.language,
                    kind: generation_error.kind.as_deref(),
                    import: generation_error.import.as_deref(),
                    fix: generation_error
                        .fix
                        .as_ref()
                        .map(|fix| (fix.0.as_str(), fix.1.as_str())),
                },
            ),
        ) {
            return Err(kept_child(env.err, bazel_code, exit));
        }
    }
    if let (GazelleStatus::Failed(failed), true) = (gazelle, projected.errors.is_empty())
        && let Err(exit) = emit_bazel_exit(
            env.out,
            bazel_failure_code(failed),
            &bazel_failed_message(failed),
            failed,
        )
    {
        return Err(kept_child(env.err, bazel_code, exit));
    }
    Ok(())
}

fn emit_generate_report(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    projected: &ProjectedManifest,
    bazel_code: i32,
) -> Result<(), i32> {
    if request.common.output == OutputMode::Diff {
        match render_diff(projected) {
            Ok(patch) => {
                if let Err(exit) = check_stdout_write(env.out.write_all(patch.as_bytes())) {
                    return Err(kept_child(env.err, bazel_code, exit));
                }
            }
            Err(error) => {
                return Err(operational_output(
                    request.common.output,
                    env.out,
                    env.err,
                    ErrorCode::DiffFailed,
                    &format!("failed to render generate patch: {error}"),
                ));
            }
        }
    } else {
        for line in text_lines(projected) {
            if let Err(exit) = check_stdout_write(writeln!(env.out, "{line}")) {
                return Err(kept_child(env.err, bazel_code, exit));
            }
        }
        for line in refused_lines(projected) {
            dx_output::write_stderr(env.err, format_args!("{line}\n"));
        }
    }
    Ok(())
}

const fn failed_generate(kind: PhaseKind) -> PhaseKind {
    match kind {
        PhaseKind::Incomplete | PhaseKind::Tool => PhaseKind::GenerateFailed,
        other @ (PhaseKind::Clean
        | PhaseKind::Findings
        | PhaseKind::NonConvergence
        | PhaseKind::Selection
        | PhaseKind::Report
        | PhaseKind::Compile
        | PhaseKind::Host
        | PhaseKind::Cancelled
        | PhaseKind::GenerateFailed) => other,
    }
}

fn generate_kind(code: i32, gazelle: GazelleStatus, results_complete: bool) -> PhaseKind {
    if let GazelleStatus::Failed(failed) = gazelle {
        failed_generate(PhaseKind::from_bazel_exit(failed, false))
    } else if !results_complete {
        PhaseKind::GenerateFailed
    } else if code != 0 {
        PhaseKind::Findings
    } else {
        PhaseKind::Clean
    }
}
