use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use dx_error::code::ErrorCode;
use dx_error::{DxError, ErrorKind};
use dx_exec_core::common::{check_stdout_write, emit_built, emit_event, emit_started};
use dx_output::{
    FinishedCounts, NoticeEvent, StatusEvent, command_finished, command_started, notice_event,
    status_event, write_stderr,
};
use dx_plan::args::Invocation;
use dx_process::root_lock::{ROOT_LOCK, require_workspace_registries_to_build};
use dx_process::{Runner, operational_code};

use dx_output::OutputMode;

use super::config;
use super::init_files::Mode;
use super::pinned_lock::{
    pinned_bazel, read_lock, refresh_lock, refresh_with_pinned_bazel, restore,
};
use super::{AdoptEnv, from_adopt, init_files, summaries_suppressed};
use crate::release_override::Releases;
use dx_adopt::ownership;
use dx_adopt::user_patches;
use dx_adopt::{AdoptError, Applied};
use dx_atomic_fs::path_io::{self, if_exists, read_if_exists, read_to_string_if_exists};
use dx_error::notice::NoticeCode;
use dx_exec_core::failure::{Failure, report_failure};
use dx_generate::tools_gen::TOOL_CONFIGS;
use dx_merge::merge3::Merge3;
use dx_module_bazel::{ModuleFile, is_release_override, workspace_label};
use dx_process_core::capture;
use dx_process_core::capture::Captured;
use dx_process_core::capture::DEFAULT_TIMEOUT;
use dx_process_core::with_program;
use dx_update::discover::Fetch;
use dx_update::discover::bcr;
use dx_update::discover::bcr::DEFAULT_BASE;
use std::collections::BTreeSet;

const REFRESH: &str = "bazel mod deps --lockfile_mode=update";

struct Preview<'a> {
    edit: &'a dx_adopt::ModuleEdit,
    invocation: &'a Invocation,
    pin: &'a str,
    rerun: bool,
    to: &'a str,
    workspace: &'a Path,
}

enum Unwritten<'path> {
    Changed(DxError, Vec<&'path str>),
    Nothing(DxError),
}

#[derive(Default, Debug)]
struct Overrides {
    conflicts: usize,
    unmerged: Vec<String>,
    unwritten: Vec<(ErrorKind, String)>,
}

impl Overrides {
    fn problems(&self) -> Option<(String, i32)> {
        let conflicts = (self.conflicts > 0).then(|| {
            format!(
                "{} override(s) have merge conflicts; resolve the markers",
                self.conflicts
            )
        });
        let problems: Vec<String> = conflicts
            .into_iter()
            .chain(self.unmerged.iter().cloned())
            .chain(self.unwritten.iter().map(|(_, message)| message.clone()))
            .collect();
        let infra = self
            .unwritten
            .iter()
            .any(|&(kind, _)| kind == ErrorKind::Infra);
        let exit = if infra {
            ErrorKind::Infra.exit_code()
        } else {
            operational_code()
        };
        (!problems.is_empty()).then(|| (problems.join("; "), exit))
    }
}

struct StaleOverride {
    new_base: String,
    new_sha: String,
    sha: String,
    text: String,
}

fn json_pin(
    invocation: &Invocation,
    out: &mut dyn Write,
    mode: &str,
    detail: &str,
    notice: Option<&str>,
    notes: &[String],
) -> Result<(), i32> {
    emit_built(out, command_started(invocation.command.name(), mode))?;
    emit_notes(out, notes)?;
    if let Some(message) = notice {
        emit_built(
            out,
            notice_event(&NoticeEvent::warning(NoticeCode::IdeRefreshFailed, message)),
        )?;
    }
    emit_built(
        out,
        status_event(&StatusEvent {
            name: "pin".to_owned(),
            severity: "info".to_owned(),
            detail: detail.to_owned(),
            hint: "dx status".to_owned(),
        }),
    )?;
    emit_event(out, &command_finished(0, &FinishedCounts::default()))
}

fn emit_notes(out: &mut dyn Write, notes: &[String]) -> Result<(), i32> {
    for note in notes {
        emit_built(
            out,
            notice_event(&NoticeEvent::warning(NoticeCode::SkippedFile, note.clone())),
        )?;
    }
    Ok(())
}

fn fail(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    failure: &Failure,
) -> i32 {
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_started(invocation, out)
    {
        return exit;
    }
    report_failure(invocation.output, out, err, failure)
}

fn upgrade_failed(message: &str, exit: i32) -> Failure {
    Failure::new(ErrorCode::UpgradeFailed, message, exit)
}

fn module_lines(edit: &dx_adopt::ModuleEdit, to: &str) -> Vec<String> {
    vec![format!(
        "{}: rules_dx {} -> {to}",
        edit.path,
        current_version(&edit.old)
    )]
}

fn current_version(text: &str) -> String {
    ModuleFile::parse(text)
        .ok()
        .and_then(|file| {
            file.calls()
                .iter()
                .find(|call| call.name == "bazel_dep" && call.str("name") == Some("rules_dx"))
                .and_then(|call| call.str("version").map(str::to_owned))
        })
        .unwrap_or_else(|| "?".to_owned())
}

fn write_module<'edit>(
    invocation: &Invocation,
    workspace: &Path,
    runner: &dyn Runner,
    bazel: &str,
    edit: &'edit dx_adopt::ModuleEdit,
) -> Result<(), Unwritten<'edit>> {
    let lock = read_lock(workspace).map_err(Unwritten::Nothing)?;
    dx_adopt::write_module_edit(workspace, edit)
        .map_err(|error| Unwritten::Nothing(from_adopt("", &error)))?;
    refresh_lock(invocation, workspace, runner, bazel, lock.is_some()).map_err(|error| {
        let old = edit.old.as_bytes();
        let (error, left) = restore(workspace, &edit.path, old, lock.as_deref(), &error);
        if left.is_empty() {
            Unwritten::Nothing(error)
        } else {
            Unwritten::Changed(error, left)
        }
    })
}

fn left_changed(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &DxError,
    left: &[&str],
    retry: &str,
) -> i32 {
    let message = format!(
        "upgrade failed: {}; still changed: {}",
        error.message(),
        left.join(", ")
    );
    let next = format!(
        "restore with `git checkout -- {}`, then {retry}.",
        left.join(" ")
    );
    let failure = upgrade_failed(&message, error.exit_code())
        .with_location(error.location().cloned())
        .with_next(next);
    fail(invocation, out, err, &failure)
}

fn refresh_files(
    workspace: &Path,
    files: &[init_files::InitFile],
    patches: &[user_patches::Module],
    wrote: &mut Vec<String>,
    notes: &mut Vec<String>,
) -> Result<(), DxError> {
    let mut applied = Applied::default();
    let refreshed = init_files::apply(workspace, "", files, Mode::Refresh, &mut applied, notes);
    wrote.extend(applied.wrote);
    refreshed?;
    let plan =
        user_patches::plan_with(workspace, patches).map_err(|error| from_adopt("", &error))?;
    notes.extend(plan.notes.iter().cloned());
    user_patches::apply(workspace, &plan, wrote).map_err(|error| from_adopt("", &error))
}

fn hand_off(
    invocation: &Invocation,
    workspace: &Path,
    runner: &dyn Runner,
    bazel: &str,
    to: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let label = match workspace_label(workspace, dx_families::DX) {
        Ok(label) => label,
        Err(error) => {
            let message = format!("upgrade refused: {error}; rules_dx is at {to}");
            let failure = upgrade_failed(&message, ErrorKind::Infra.exit_code())
                .with_location(error.location().cloned());
            return fail(invocation, out, err, &failure);
        }
    };
    let mut build = with_program(bazel, invocation.bazel_head().argv("build"));
    build.push(label.clone());
    let mut argv = with_program(bazel, invocation.bazel_head().argv("run"));
    argv.extend([label.as_str(), "--", "upgrade", "--to", to, "--apply"].map(str::to_owned));
    if invocation.output == OutputMode::Json {
        argv.push("--output=json".to_owned());
    }
    let why = match runner.run(&build, workspace, &[]) {
        Ok(status) if status.code == Some(0i32) => match runner.run(&argv, workspace, &[]) {
            Ok(finished) => match finished.code {
                Some(code) => return code,
                None => "it was killed by a signal".to_owned(),
            },
            Err(error) => error.to_string(),
        },
        Ok(status) => match status.code {
            Some(code) => format!("`bazel build {label}` exited {code}"),
            None => format!("`bazel build {label}` was killed by a signal"),
        },
        Err(error) => error.to_string(),
    };
    let message =
        format!("upgrade refused: cannot finish with rules_dx {to} ({why}); rules_dx is at {to}");
    let next =
        format!("fix the error above and run `{bazel} run {label} -- upgrade --to {to} --apply`.");
    let failure = upgrade_failed(&message, ErrorKind::Infra.exit_code()).with_next(next);
    fail(invocation, out, err, &failure)
}

fn latest_release(fetch: &dyn Fetch) -> Result<String, DxError> {
    bcr::latest_stable("rules_dx", DEFAULT_BASE, fetch)
        .map_err(|error| DxError::infra(error.to_string()))
}

pub(crate) fn execute_upgrade(
    invocation: &Invocation,
    env: AdoptEnv<'_>,
    patches: &[user_patches::Module],
) -> i32 {
    let registry = env.registry;
    upgrade_with(invocation, env, patches, &|| latest_release(registry))
}

fn refuse(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &DxError,
) -> i32 {
    let message = format!("upgrade refused: {} (nothing was written)", error.message());
    fail(
        invocation,
        out,
        err,
        &upgrade_failed(&message, error.exit_code()).with_location(error.location().cloned()),
    )
}

fn preview_lines(preview: &Preview<'_>, files: &[init_files::InitFile]) -> (Vec<String>, usize) {
    let (workspace, to, edit) = (preview.workspace, preview.to, preview.edit);
    let edits_module = edit.old != edit.new;
    let mut lines = Vec::new();
    if edits_module {
        lines.extend(module_lines(edit, to));
    }
    let mut counted = 0;
    if dx_adopt::version_pin_matches_module(to, dx_adopt::MODULE_VERSION) {
        for entry in init_files::drift(workspace, "", files).stale {
            let path = entry.split(" (").next().unwrap_or(&entry);
            if files
                .iter()
                .any(|file| file.path == path && init_files::refreshable(workspace, file))
            {
                lines.push(format!("{entry}: refresh"));
                counted += 1;
            }
        }
    } else {
        for file in files
            .iter()
            .filter(|file| init_files::refreshable(workspace, file))
        {
            lines.push(format!("{}: refreshed by rules_dx {to}", file.path));
            counted += 1;
        }
    }
    if edits_module || (counted > 0 && workspace.join(ROOT_LOCK).is_file()) {
        lines.push(format!("then: {REFRESH}"));
    }
    (lines, counted)
}

fn preview_upgrade(preview: &Preview<'_>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let Preview {
        invocation,
        workspace,
        to,
        pin,
        rerun,
        edit,
    } = *preview;
    let is_json = invocation.output == OutputMode::Json;
    let edits_module = edit.old != edit.new;
    let files = match init_files::plan(workspace, "refresh", false, &[]) {
        Ok(files) => files,
        Err(error) => return refuse(invocation, out, err, &from_adopt("", &error)),
    };
    let (lines, counted) = preview_lines(preview, &files);
    if rerun && !edits_module && counted == 0 {
        if is_json {
            return json_pin(invocation, out, "check", to, None, &[])
                .map_or_else(|exit| exit, |()| 0i32);
        }
        if !summaries_suppressed(invocation)
            && let Err(exit) = check_stdout_write(writeln!(out, "upgrade current: {to}"))
        {
            return exit;
        }
        return 0;
    }
    let retry = dx_adopt::upgrade_retry(
        to,
        &dx_adopt::UpgradeIntent {
            apply: true,
            workspace: invocation.workspace.clone(),
        },
        cfg!(windows),
    );
    let mut message = if rerun && !edits_module {
        format!("pin {to} has stale files")
    } else if rerun {
        format!("rules_dx in {} can move to {to}", edit.path)
    } else {
        format!("pin {pin} can move to {to}")
    };
    if !lines.is_empty() {
        if is_json {
            message = format!("{message}; {}", lines.join("; "));
        } else if let Err(exit) = check_stdout_write(writeln!(out, "{}", lines.join("\n"))) {
            return exit;
        }
    }
    let failure = Failure::new(ErrorCode::UpgradePending, &message, operational_code())
        .with_next(format!("{retry}."));
    fail(invocation, out, err, &failure)
}

fn print_wrote(out: &mut dyn Write, wrote: &[String]) -> Result<(), i32> {
    for rel in wrote {
        let entry = match rel.strip_prefix("removed:") {
            Some(path) => format!("removed {path}"),
            None => format!("wrote {rel}"),
        };
        check_stdout_write(writeln!(out, "{entry}"))?;
    }
    Ok(())
}

fn show_wrote(invocation: &Invocation, out: &mut dyn Write, wrote: &[String]) -> Result<(), i32> {
    if invocation.output == OutputMode::Json || summaries_suppressed(invocation) {
        return Ok(());
    }
    print_wrote(out, wrote)
}

fn print_applied(
    out: &mut dyn Write,
    line: &str,
    wrote: &[String],
    bases: Vec<String>,
    quiet: bool,
) -> Result<(), i32> {
    check_stdout_write(writeln!(out, "{line}"))?;
    if quiet {
        return Ok(());
    }
    print_wrote(out, wrote)?;
    for base in bases {
        check_stdout_write(writeln!(out, "{base}"))?;
    }
    Ok(())
}

fn moved_release(
    text: &str,
    from: &str,
    to: &str,
    releases: Releases<'_>,
) -> Result<Option<String>, DxError> {
    let Ok(module) = ModuleFile::parse(text) else {
        return Ok(None);
    };
    let ours = module
        .calls()
        .iter()
        .any(|call| is_release_override(call, from, releases.base));
    if !ours {
        return Ok(None);
    }
    let Some(release) = releases.published(to)? else {
        return Err(DxError::failure(format!(
            "rules_dx {to} has no release: {} does not exist",
            releases.url(to)?
        )));
    };
    module
        .replace_release_override(from, releases.base, &release)
        .map_err(|error| DxError::failure(error.to_string()))
}

fn upgrade_with(
    invocation: &Invocation,
    env: AdoptEnv<'_>,
    patches: &[user_patches::Module],
    newest: &dyn Fn() -> Result<String, DxError>,
) -> i32 {
    let releases = Releases::of(&env);
    let AdoptEnv {
        err,
        host: _host,
        out,
        query_runner,
        refresh_ide,
        registry: _registry,
        release_base: _release_base,
        release_source: _release_source,
        runner,
        workspace,
    } = env;
    let latest;
    let to = match invocation.to.as_deref() {
        Some(to) => to,
        None => match newest() {
            Ok(version) => {
                latest = version;
                latest.as_str()
            }
            Err(error) => {
                let message = format!("cannot find the newest rules_dx: {}", error.message());
                let failure = upgrade_failed(&message, error.exit_code())
                    .with_next("pass `--to <version>`.".to_owned());
                return fail(invocation, out, err, &failure);
            }
        },
    };
    let intent = dx_adopt::UpgradeIntent {
        apply: invocation.applies(),
        workspace: invocation.workspace.clone(),
    };
    let pin = match dx_adopt::module_rules_dx_version(workspace)
        .and_then(|pin| pin.map_or_else(|| dx_adopt::read_version_pin(workspace), Ok))
    {
        Ok(pin) => pin,
        Err(AdoptError::MissingVersionPin { .. }) => {
            return refuse(
                invocation,
                out,
                err,
                &DxError::failure("no rules_dx bazel_dep; run `dx init --apply`"),
            );
        }
        Err(error) => return refuse(invocation, out, err, &from_adopt("", &error)),
    };
    let rerun = dx_adopt::version_pin_matches_module(&pin, to);
    let hands_off = !dx_adopt::version_pin_matches_module(to, dx_adopt::MODULE_VERSION);
    let mut edit = match dx_adopt::plan_rules_dx_version(workspace, to) {
        Ok(edit) => edit,
        Err(error) => return refuse(invocation, out, err, &from_adopt("", &error)),
    };
    if hands_off {
        edit.new = user_patches::without_include(&edit.new);
    }
    if !rerun {
        match moved_release(&edit.new, &pin, to, releases) {
            Ok(Some(moved)) => edit.new = moved,
            Ok(None) => {}
            Err(error) => return refuse(invocation, out, err, &error),
        }
    }
    let edits_module = edit.old != edit.new;
    let preview = Preview {
        invocation,
        workspace,
        to,
        pin: &pin,
        rerun,
        edit: &edit,
    };
    if !invocation.applies() {
        return preview_upgrade(&preview, out, err);
    }
    if (hands_off || workspace.join(ROOT_LOCK).exists())
        && let Err(error) =
            require_workspace_registries_to_build(workspace, &invocation.bazel_head(), "run")
    {
        let refusal = DxError::new(error.kind(), error.to_string());
        return refuse(invocation, out, err, &refusal);
    }
    let files = match init_files::plan(workspace, "refresh", false, &[]) {
        Ok(files) => files,
        Err(error) => return refuse(invocation, out, err, &from_adopt("", &error)),
    };
    let retry = dx_adopt::upgrade_retry(to, &intent, cfg!(windows));
    let landed =
        |stdout: &mut dyn Write, stderr: &mut dyn Write, wrote: &[String], what: &DxError| {
            let _closed = show_wrote(invocation, stdout, wrote);
            let message = format!("pinned {to} but {}", what.message());
            let failure = upgrade_failed(&message, what.exit_code())
                .with_location(what.location().cloned())
                .with_next(format!("fix the error above and {retry}."));
            fail(invocation, stdout, stderr, &failure)
        };
    let mut wrote = Vec::new();
    if edits_module || hands_off {
        let bazel = match pinned_bazel(workspace, runner, query_runner) {
            Ok(bazel) => bazel,
            Err(error) => return refuse(invocation, out, err, &error),
        };
        if edits_module {
            match write_module(invocation, workspace, runner, &bazel, &edit) {
                Ok(()) => {}
                Err(Unwritten::Nothing(error)) => return refuse(invocation, out, err, &error),
                Err(Unwritten::Changed(error, left)) => {
                    return left_changed(invocation, out, err, &error, &left, &retry);
                }
            }
            wrote.push(edit.path.clone());
            if workspace.join(ROOT_LOCK).is_file() {
                wrote.push(ROOT_LOCK.to_owned());
            }
        }
        if hands_off {
            if init_files::has_generated(workspace, &files)
                && let Err(error) = init_files::sync_generated(
                    workspace,
                    "",
                    &mut Applied::default(),
                    &mut Vec::new(),
                )
            {
                write_stderr(err, format_args!("dx: warning: {}\n", error.message()));
            }
            if let Err(exit) = show_wrote(invocation, out, &wrote) {
                return exit;
            }
            return hand_off(invocation, workspace, runner, &bazel, to, out, err);
        }
    }
    let before = match dx_snapshot(workspace) {
        Ok(before) => before,
        Err(what) => return landed(out, err, &wrote, &what),
    };
    if let Err(what) = keep_override_bases(workspace, &before) {
        return landed(out, err, &wrote, &what);
    }
    let mut notes = Vec::new();
    let refreshed = refresh_files(workspace, &files, patches, &mut wrote, &mut notes);
    if invocation.output != OutputMode::Json {
        for note in &notes {
            write_stderr(err, format_args!("dx: {note}\n"));
        }
    }
    if let Err(what) = refreshed {
        return landed(out, err, &wrote, &what);
    }
    let bases = match dx_snapshot(workspace) {
        Ok(after) => dx_adopt::base_changes(&before, &after),
        Err(what) => return landed(out, err, &wrote, &what),
    };
    let persist = dx_atomic_fs::write_user_file;
    let overrides = match merge_overrides(workspace, &before, &mut wrote, err, &persist) {
        Ok(overrides) => overrides,
        Err(what) => return landed(out, err, &wrote, &what),
    };
    let bazel =
        match refresh_with_pinned_bazel(invocation, workspace, runner, query_runner, &mut wrote) {
            Ok(bazel) => bazel,
            Err(what) => return landed(out, err, &wrote, &what),
        };
    let ide_warning = refresh_ide(&bazel).map(|error| error.message().to_owned());
    finish_upgrade(
        &preview,
        ide_warning.as_deref(),
        &Finished { notes, overrides },
        &wrote,
        bases,
        out,
        err,
    )
}

struct Finished {
    notes: Vec<String>,
    overrides: Overrides,
}

fn unfinished(
    invocation: &Invocation,
    to: &str,
    notes: &[String],
    (problems, exit): (String, i32),
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let failure = upgrade_failed(&format!("pinned {to} but {problems}"), exit);
    if invocation.output != OutputMode::Json {
        return fail(invocation, out, err, &failure);
    }
    if let Err(code) = emit_started(invocation, out).and_then(|()| emit_notes(out, notes)) {
        return code;
    }
    report_failure(invocation.output, out, err, &failure)
}

fn finish_upgrade(
    preview: &Preview<'_>,
    ide_warning: Option<&str>,
    finished: &Finished,
    wrote: &[String],
    bases: Vec<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Preview {
        invocation,
        to,
        pin,
        rerun,
        ..
    } = *preview;
    let Finished { notes, overrides } = finished;
    if invocation.output == OutputMode::Json {
        if let Some(problems) = overrides.problems() {
            return unfinished(invocation, to, notes, problems, out, err);
        }
        return json_pin(invocation, out, "default", to, ide_warning, notes)
            .map_or_else(|exit| exit, |()| 0i32);
    }
    if let Some(message) = ide_warning.as_ref() {
        write_stderr(
            err,
            format_args!("dx: {}: {message}\n", NoticeCode::IdeRefreshFailed.name()),
        );
    }
    let line = if rerun {
        format!("pinned {to} (upgrade current)")
    } else {
        format!("pinned {to} (upgrade from {pin})")
    };
    if let Err(exit) = print_applied(out, &line, wrote, bases, summaries_suppressed(invocation)) {
        return exit;
    }
    if let Some(problems) = overrides.problems() {
        return unfinished(invocation, to, notes, problems, out, err);
    }
    0
}

fn paths_in(dir: &Path) -> io::Result<Vec<PathBuf>> {
    Ok(if_exists(path_io::read_dir(dir).map_err(io::Error::from))?.unwrap_or_default())
}

fn dx_snapshot(workspace: &Path) -> Result<BTreeMap<String, Vec<u8>>, DxError> {
    let bases = dx_generate::bases_dir();
    let snapshot = || -> io::Result<BTreeMap<String, Vec<u8>>> {
        let mut files = BTreeMap::new();
        for entry in TOOL_CONFIGS.iter().flat_map(|config| config.shipped) {
            let path = format!("{bases}/{}", entry.0);
            if let Some(bytes) = read_if_exists(&workspace.join(&path))? {
                let _new = files.insert(path, bytes);
            }
        }
        for dir in paths_in(&workspace.join(&bases))? {
            for path in paths_in(&dir)? {
                let (Some(tool), Some(name)) = (dir.file_name(), path.file_name()) else {
                    continue;
                };
                let (tool, name) = (tool.to_string_lossy(), name.to_string_lossy());
                if name.starts_with("base.")
                    && let Some(bytes) = read_if_exists(&path)?
                {
                    let _replaced = files.insert(format!("{bases}/{tool}/{name}"), bytes);
                }
            }
        }
        Ok(files)
    };
    snapshot().map_err(|error| DxError::from_io(error.to_string(), &error))
}

fn git(workspace: &Path, args: &[&str], input: Option<&[u8]>) -> Option<Vec<u8>> {
    match capture::run_captured_with_input(
        capture::git(workspace).args(args),
        input,
        DEFAULT_TIMEOUT,
    )
    .and_then(Captured::into_success)
    {
        Ok(output) => Some(output.stdout),
        Err(error) => {
            tracing::info!(?args, %error, "git failed");
            None
        }
    }
}

fn old_base(workspace: &Path, base: &str, before: Option<&Vec<u8>>, sha: &str) -> Option<String> {
    let hashes_to_sha = |bytes: &Vec<u8>| {
        git(
            workspace,
            &["hash-object", "--stdin", "--path", base],
            Some(bytes),
        )
        .is_some_and(|out| String::from_utf8_lossy(&out).trim() == sha)
    };
    let kept = before.cloned().filter(hashes_to_sha).or_else(|| {
        let saved = config::saved_base(workspace, sha)?;
        std::fs::read(saved).ok().filter(hashes_to_sha)
    });
    let bytes = match kept {
        Some(bytes) => bytes,
        None if matches!(sha.len(), 40 | 64)
            && sha.bytes().all(|second| second.is_ascii_hexdigit()) =>
        {
            git(workspace, &["cat-file", "blob", sha], None)?
        }
        None => return None,
    };
    String::from_utf8(bytes).ok()
}

fn stale_override(
    workspace: &Path,
    root: &str,
    base: &str,
) -> Result<Option<StaleOverride>, String> {
    let Some(bytes) = read_if_exists(&workspace.join(root)).map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let Some(sha) = ownership::override_base(&String::from_utf8_lossy(&bytes)).map(str::to_owned)
    else {
        return Ok(None);
    };
    let Some(new_base) =
        read_to_string_if_exists(&workspace.join(base)).map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let new_sha = config::blob_sha(workspace, base)
        .map_err(|error| format!("cannot hash {base}: {}", error.message()))?;
    if sha == new_sha {
        return Ok(None);
    }
    let text =
        String::from_utf8(bytes).map_err(|error| format!("cannot read the file: {error}"))?;
    Ok(Some(StaleOverride {
        new_base,
        new_sha,
        sha,
        text,
    }))
}

fn keep_override_bases(
    workspace: &Path,
    before: &BTreeMap<String, Vec<u8>>,
) -> Result<(), DxError> {
    let roots = config::root_names(workspace)?;
    for tool in TOOL_CONFIGS {
        let (Some(base), Some(root)) = (
            dx_generate::base_path(tool),
            dx_generate::root_file(tool, &roots),
        ) else {
            continue;
        };
        let Ok(bytes) = read_if_exists(&workspace.join(root)) else {
            continue;
        };
        let text = String::from_utf8_lossy(bytes.as_deref().unwrap_or_default()).into_owned();
        let Some(sha) = ownership::override_base(&text) else {
            continue;
        };
        if let Some(old) = old_base(workspace, &base, before.get(&base), sha) {
            config::save_base(workspace, sha, old.as_bytes())?;
        }
    }
    Ok(())
}

fn merge_overrides(
    workspace: &Path,
    before: &BTreeMap<String, Vec<u8>>,
    wrote: &mut Vec<String>,
    err: &mut dyn Write,
    persist: &dyn Fn(&Path, &[u8]) -> io::Result<()>,
) -> Result<Overrides, DxError> {
    let roots = config::root_names(workspace)?;
    let mut done = BTreeSet::new();
    let mut overrides = Overrides::default();
    for config in TOOL_CONFIGS {
        let Some(base) = dx_generate::base_path(config) else {
            continue;
        };
        let Some(root) = dx_generate::root_file(config, &roots) else {
            continue;
        };
        if !done.insert(root.to_owned()) {
            continue;
        }
        let StaleOverride {
            new_base,
            new_sha,
            sha,
            text,
        } = match stale_override(workspace, root, &base) {
            Ok(Some(stale)) => stale,
            Ok(None) => continue,
            Err(reason) => {
                let note = format!("{root}: base change not merged: {reason}");
                write_stderr(err, format_args!("{note}\n"));
                overrides.unmerged.push(note);
                continue;
            }
        };
        let Some(ancestor) = old_base(workspace, &base, before.get(&base), &sha) else {
            let note = dx_adopt::override_missing_base_message(root, &sha, config.id);
            write_stderr(err, format_args!("{note}\n"));
            overrides.unmerged.push(note);
            continue;
        };
        let merged = dx_adopt::merge_override(&text, &ancestor, &new_base, &sha, &new_sha);
        let (merged, conflict) = match merged {
            Merge3::Merged(merged) => (merged, false),
            Merge3::Conflicts { text: marked, .. } => (marked, true),
        };
        let written = dx_atomic_fs::follow_link(workspace.join(root))
            .and_then(|path| persist(&path, merged.as_bytes()));
        if let Err(error) = written {
            let note = format!("{root}: cannot write the merge: {error}");
            write_stderr(err, format_args!("{note}\n"));
            overrides.unwritten.push((ErrorKind::of_io(&error), note));
            continue;
        }
        config::save_base(workspace, &new_sha, new_base.as_bytes())?;
        wrote.push(root.to_owned());
        if conflict {
            write_stderr(
                err,
                format_args!("{}\n", dx_adopt::override_conflict_message(root)),
            );
            overrides.conflicts += 1;
        }
    }
    Ok(overrides)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        APPLIED_LOCK, BAZEL_PIN, BAZELISK, Bazels, PATCHES, Recorder, STALE_BAZEL, env, event,
        event_kinds, invocation, json_events, run, run_shipped, run_with,
    };
    use dx_process::ChildStatus;
    use dx_testing::cli::{events_of_kind, next_steps, pasted_words, stderr_diagnostics};
    use dx_worktree::setup::HOOK_FILES;
    use std::fs;

    #[test]
    fn only_a_release_override_moves_with_the_pin() {
        let asset = |version: &str| {
            dx_module_bazel::release_url(
                dx_module_bazel::DEFAULT_RELEASE_BASE,
                version,
                &dx_module_bazel::source_archive_name(version),
            )
        };
        let pinned_to = |url: &str| {
            format!(
                "{}archive_override(module_name = \"rules_dx\", urls = [\"{url}\"])\n",
                dep("2.0.0")
            )
        };
        let next = asset("2.0.0");
        let published = move |_: &str| {
            Ok(Some(format!(
                "{{\"integrity\": \"sha256-new\", \"strip_prefix\": \"new\", \"url\": \"{next}\"}}"
            )))
        };
        let missing = |_: &str| Ok(None);
        let releases = |source| Releases { base: None, source };
        let current = pinned_to(&asset("1.0.0"));
        let moved = moved_release(&current, "1.0.0", "2.0.0", releases(&published))
            .expect("published")
            .expect("moved");
        assert!(moved.contains(&asset("2.0.0")), "{moved}");
        assert!(!moved.contains(&asset("1.0.0")), "{moved}");
        let own = pinned_to("https://example.invalid/fork.tar.gz");
        let kept = moved_release(&own, "1.0.0", "2.0.0", releases(&missing));
        assert_eq!(kept.expect("kept"), None);
        let error = moved_release(&current, "1.0.0", "2.0.0", releases(&missing))
            .expect_err("no such release");
        assert!(error.message().contains("has no release"), "{error:?}");
    }

    #[test]
    fn the_shown_upgrade_parses_to_the_same_workspace() {
        for workspace in ["-ws", "my repo", "$x", "%NAME%", "it's"] {
            for windows in [false, true] {
                let intent = dx_adopt::UpgradeIntent {
                    apply: true,
                    workspace: Some(workspace.to_owned()),
                };
                let shown = dx_adopt::upgrade_retry("2.0.0", &intent, windows);
                let command = shown.split('`').nth(1).expect("command");
                let words = pasted_words(command, windows);
                let words: Vec<&str> = words.iter().map(String::as_str).collect();
                let again = invocation(&words[1..]);
                assert_eq!(again.workspace.as_deref(), Some(workspace), "{shown}");
                assert!(again.apply, "{shown}");
            }
        }
    }

    const OLD: &str = "0.0.0-alpha.1";
    const STALE_AGENTS: &str = "# Mine\n<!-- dx:begin -->\n- old\n<!-- dx:end -->\nTail.\n";

    const TYPOS_BASE: &str = ".cache/dx/config/typos/base.toml";

    struct BlockModule {
        code: i32,
    }

    impl Runner for BlockModule {
        fn run(
            &self,
            _argv: &[String],
            cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<ChildStatus> {
            fs::remove_file(cwd.join("MODULE.bazel"))?;
            fs::create_dir_all(cwd.join("MODULE.bazel"))?;
            Ok(ChildStatus::exited(self.code))
        }
    }

    fn module() -> &'static str {
        dx_adopt::MODULE_VERSION
    }

    fn pinned(prefix: &str, pin: &str) -> (impl Sized, PathBuf) {
        let scratch = dx_test_scratch::tempdir(prefix);
        let root = scratch.path().to_path_buf();
        fs::write(root.join("MODULE.bazel"), dep(pin)).expect("module");
        fs::write(root.join("MODULE.bazel.lock"), "{}\n").expect("lock");
        dx_test_git::pin_git();
        (scratch, root)
    }

    fn dep(version: &str) -> String {
        format!("bazel_dep(name = \"rules_dx\", version = \"{version}\")\n")
    }

    fn module_text(root: &Path) -> String {
        fs::read_to_string(root.join("MODULE.bazel")).expect("module")
    }

    fn write_patches(root: &Path) {
        let plan = user_patches::plan_with(root, PATCHES).expect("plan");
        user_patches::apply(root, &plan, &mut Vec::new()).expect("patches");
    }

    fn set_module_version(root: &Path, version: &str) {
        fs::write(root.join("MODULE.bazel"), dep(version)).expect("module");
    }

    fn read_pin(root: &Path) -> String {
        dx_adopt::read_version_pin(root).expect("pin")
    }

    fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).expect("dir") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    files.push((path.clone(), fs::read(&path).expect("file")));
                }
            }
        }
        files.sort();
        files
    }

    fn wrote(out: &str) -> Vec<&str> {
        out.lines()
            .filter_map(|line| line.strip_prefix("wrote "))
            .collect()
    }

    fn failed(err: &str, message: &str) {
        assert_eq!(
            stderr_diagnostics(err),
            [("upgrade_failed", message)],
            "{err}"
        );
    }

    fn refused(err: &str, reason: &str) {
        failed(
            err,
            &format!("upgrade refused: {reason} (nothing was written)"),
        );
    }

    fn upgrade(extra: &[&str]) -> Invocation {
        let to = format!("--to={}", module());
        let mut words = vec!["upgrade", to.as_str()];
        words.extend_from_slice(extra);
        invocation(&words)
    }

    #[test]
    fn upgrade_moves_the_pin_and_refreshes_existing_files() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-hint-", OLD);
        set_module_version(&root, OLD);
        write_patches(&root);
        fs::write(root.join("AGENTS.md"), STALE_AGENTS).expect("agents");
        let inv = invocation(&["upgrade", "--to", module(), "--apply"]);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            out,
            format!(
                "pinned {} (upgrade from {OLD})\nwrote MODULE.bazel\nwrote MODULE.bazel.lock\nwrote AGENTS.md\n",
                module()
            )
        );
        assert_eq!(read_pin(&root), module());
        let agents = fs::read_to_string(root.join("AGENTS.md")).expect("agents");
        assert_ne!(agents, STALE_AGENTS);
        assert!(agents.starts_with("# Mine\n") && agents.ends_with("Tail.\n"));
        assert!(!root.join("dx").exists(), "launcher created");
    }

    #[test]
    fn upgrade_creates_no_launcher_or_agents_md() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-absent-", OLD);
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(!root.join("tools").exists());
        assert!(!root.join("AGENTS.md").exists());
        assert!(!root.join(".vscode").exists());
        assert!(!root.join(".github").exists());
        assert!(!root.join("CLAUDE.md").exists());
        assert!(!root.join(".dx/bazelrc").exists());
    }

    #[test]
    fn upgrade_refreshes_a_stale_preset_hooks_and_claude_md() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-kinds-", module());
        let plan =
            init_files::plan(&root, "refresh", false, &dx_plan::args::Agent::ALL).expect("plan");
        let mut applied = Applied::default();
        init_files::apply(
            &root,
            "",
            &plan,
            Mode::Create(&dx_adopt::UserPatches::default()),
            &mut applied,
            &mut Vec::new(),
        )
        .expect("init");
        fs::write(root.join("MODULE.bazel"), dep(OLD)).expect("module");
        let stale = [
            (".dx/bazelrc", "old\n".to_owned()),
            (HOOK_FILES[0].path, "{}".to_owned()),
            ("CLAUDE.md", "# Mine\n".to_owned()),
            (BAZEL_PIN, STALE_BAZEL.to_owned()),
        ];
        for entry in &stale {
            let (path, text) = (&entry.0, &entry.1);
            fs::write(root.join(path), text).expect("stale");
        }
        let (code, out, err) = apply_with(&root, &Bazels::only("bazel"));
        assert_eq!(code, 0i32, "{out}{err}");
        for entry in &stale {
            let (path, text) = (&entry.0, &entry.1);
            assert_ne!(&fs::read_to_string(root.join(path)).expect("read"), text);
            assert!(wrote(&out).contains(path), "{path}: {out}");
        }
        let (code_2, out_2, err_2) = run(&upgrade(&[]), &root);
        assert_eq!(code_2, 0i32, "{out_2}{err_2}");
        assert_eq!(out_2, format!("upgrade current: {}\n", module()));
    }

    fn synced(prefix: &str, source: &str) -> (impl Sized, PathBuf) {
        let (scratch, root) = pinned(prefix, OLD);
        dx_test_scratch::write(&root, source, "").unwrap();
        let _unused = dx_generate::sync(&root, dx_shipped_configs::SHIPPED_CONFIGS, &mut || {
            dx_adopt::detected(&dx_adopt::SourceTree::changing(&root))
        })
        .expect("sync");
        (scratch, root)
    }

    #[test]
    fn upgrade_refreshes_a_stale_base_and_keeps_the_root_ruff_edit() {
        let (_scratch, root) = synced("dx-adopt-upgrade-ruff-", "pkg/a.py");
        let base = root.join(".cache/dx/config/ruff/base.toml");
        let fresh = fs::read(&base).expect("base");
        fs::write(&base, "old\n").expect("stale base");
        let ruff = "[lint]\nignore = [\"E501\"]\n";
        fs::write(root.join("ruff.toml"), ruff).expect("ruff.toml");
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            fs::read_to_string(root.join("ruff.toml")).expect("ruff.toml"),
            ruff
        );
        assert_eq!(fs::read(&base).expect("base"), fresh);
        assert!(
            out.lines()
                .any(|line| line == "ruff: base changed (.cache/dx/config/ruff/base.toml)"),
            "{out}"
        );
    }

    fn blob(root: &Path, path: &str) -> String {
        dx_test_git::git_ok(root, root, &["hash-object", "--", path])
    }

    fn stale_typos(prefix: &str) -> (impl Sized, PathBuf, String, String) {
        let (scratch, root) = synced(prefix, "b.hs");
        let fresh = fs::read_to_string(root.join(TYPOS_BASE)).expect("base");
        let stale = format!("{fresh}# old\n");
        fs::write(root.join(TYPOS_BASE), &stale).expect("stale base");
        (scratch, root, fresh, stale)
    }

    #[test]
    fn upgrade_merges_a_base_change_into_an_override_copy() {
        for base_only_in_git in [false, true] {
            let (_scratch, root, fresh, stale) = stale_typos("dx-adopt-upgrade-merge-");
            dx_test_git::init_main(&root, &root);
            let old = dx_test_git::git_ok(&root, &root, &["hash-object", "-w", "--", TYPOS_BASE]);
            if base_only_in_git {
                fs::write(root.join(TYPOS_BASE), "another base\n").expect("later base");
            }
            let mine = "# mine\n";
            let text = format!("# dx: override of base {old}\n{mine}{stale}");
            fs::write(root.join("typos.toml"), text).expect("root");
            let (code, out, err) = run(&upgrade(&["--apply"]), &root);
            assert_eq!(code, 0i32, "{out}{err}");
            let new = blob(&root, TYPOS_BASE);
            assert_eq!(
                fs::read_to_string(root.join("typos.toml")).expect("root"),
                format!("# dx: override of base {new}\n{mine}{fresh}")
            );
            assert!(wrote(&out).contains(&"typos.toml"), "{out}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn upgrade_merges_through_a_symlinked_override() {
        let (_scratch, root, fresh, stale) = stale_typos("dx-adopt-upgrade-linked-");
        let old = blob(&root, TYPOS_BASE);
        let text = format!("# dx: override of base {old}\n{stale}");
        fs::write(root.join("shared.toml"), text).expect("shared");
        std::os::unix::fs::symlink("shared.toml", root.join("typos.toml")).expect("link");
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        let link = fs::symlink_metadata(root.join("typos.toml")).expect("meta");
        assert!(link.is_symlink(), "{out}{err}");
        let new = blob(&root, TYPOS_BASE);
        assert_eq!(
            fs::read_to_string(root.join("shared.toml")).expect("shared"),
            format!("# dx: override of base {new}\n{fresh}")
        );
    }

    #[test]
    fn upgrade_leaves_markers_and_fails_on_an_override_conflict() {
        for json in [false, true] {
            let (_scratch, root, _fresh, stale) = stale_typos("dx-adopt-upgrade-conflict-");
            let old = blob(&root, TYPOS_BASE);
            let edited = stale.replace("# old\n", "# edited\n");
            let text = format!("# dx: override of base {old}\n{edited}");
            fs::write(root.join("typos.toml"), text).expect("root");
            let args: &[&str] = if json {
                &["--apply", "--output=json"]
            } else {
                &["--apply"]
            };
            let (code, out, err) = run(&upgrade(args), &root);
            assert_ne!(code, 0i32, "{out}{err}");
            let merged = fs::read_to_string(root.join("typos.toml")).expect("root");
            assert!(
                merged.lines().any(|line| line == "<<<<<<< your file"),
                "{merged}"
            );
            assert_eq!(
                err.lines().next(),
                Some("typos.toml: merge conflict, resolve the markers"),
                "{err}"
            );
            let message = format!(
                "pinned {} but 1 override(s) have merge conflicts; resolve the markers",
                module()
            );
            if json {
                assert_eq!(event(&json_events(&out), "error")["message"], message);
            } else {
                failed(&err, &message);
            }
        }
    }

    #[test]
    fn upgrade_notes_an_override_whose_base_is_not_in_history() {
        let (_scratch, root, _fresh, stale) = stale_typos("dx-adopt-upgrade-missing-");
        let sha = "d".repeat(40);
        let text = format!("# dx: override of base {sha}\n{stale}");
        fs::write(root.join("typos.toml"), &text).expect("root");
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 1i32, "{out}{err}");
        let note =
            format!("typos.toml: base {sha} not in history; compare with dx config diff typos");
        assert_eq!(err.lines().next(), Some(note.as_str()), "{err}");
        failed(&err, &format!("pinned {} but {note}", module()));
        assert_eq!(
            fs::read_to_string(root.join("typos.toml")).expect("root"),
            text
        );
    }

    #[test]
    fn a_base_that_cannot_be_read_is_an_error_and_a_missing_one_is_not() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-upgrade-snapshot-");
        let root = scratch.path();
        assert_eq!(dx_snapshot(root), Ok(BTreeMap::new()));
        let base = root.join(TYPOS_BASE);
        fs::create_dir_all(&base).expect("a directory as the base");
        let message = dx_snapshot(root).expect_err("unreadable").to_string();
        assert!(
            dx_path::posix_str(&message)
                .starts_with(&format!("cannot read {}: ", dx_path::posix(&base))),
            "{message}"
        );
    }

    #[test]
    fn a_root_that_cannot_be_listed_stops_the_override_merge() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-upgrade-unlisted-");
        let gone = scratch.path().join("gone");
        let mut err = Vec::new();
        let persist = dx_atomic_fs::write_user_file;
        let message = merge_overrides(&gone, &BTreeMap::new(), &mut Vec::new(), &mut err, &persist)
            .expect_err("no root to list")
            .to_string();
        assert!(
            message.starts_with(&format!("cannot list {}: ", gone.display())),
            "{message}"
        );
        assert!(err.is_empty(), "{err:?}");
    }

    #[test]
    fn upgrade_notes_an_override_it_cannot_read() {
        for noted in [true, false] {
            let (_scratch, root, _fresh, stale) = stale_typos("dx-adopt-upgrade-latin1-");
            let marker = if noted { "override of" } else { "copied from" };
            let head = format!("# dx: {marker} base {}\n", blob(&root, TYPOS_BASE));
            let bytes = [head.as_bytes(), b"# caf\xe9\n", stale.as_bytes()].concat();
            fs::write(root.join("typos.toml"), &bytes).expect("root");
            let (code, out, err) = run(&upgrade(&["--apply"]), &root);
            assert_eq!(code, i32::from(noted), "{out}{err}");
            assert_eq!(
                err.starts_with("typos.toml: base change not merged: cannot read the file: "),
                noted,
                "{err}"
            );
            assert_eq!(fs::read(root.join("typos.toml")).expect("root"), bytes);
        }
    }

    #[test]
    fn a_merge_that_cannot_be_written_is_reported_as_unfinished() {
        dx_test_git::pin_git();
        let (_scratch, root, fresh, stale) = stale_typos("dx-adopt-upgrade-unwritten-");
        let sha = blob(&root, TYPOS_BASE);
        let text = format!("# dx: override of base {sha}\n{stale}");
        fs::write(root.join("typos.toml"), text).expect("root");
        let before = dx_snapshot(&root).expect("snapshot");
        fs::write(root.join(TYPOS_BASE), &fresh).expect("new base");
        let (mut wrote, mut err) = (Vec::new(), Vec::new());
        let overrides = merge_overrides(&root, &before, &mut wrote, &mut err, &|_, _| {
            Err(io::Error::other("disk full"))
        })
        .expect("merge");
        let (problems, _exit) = overrides.problems().expect("unfinished");
        assert_eq!(problems, "typos.toml: cannot write the merge: disk full");
        assert_eq!(wrote, Vec::<String>::new());
    }

    #[test]
    fn a_json_upgrade_reports_an_override_it_could_not_merge() {
        let (_scratch, root, _fresh, stale) = stale_typos("dx-adopt-upgrade-missing-json-");
        let sha = "d".repeat(40);
        let text = format!("# dx: override of base {sha}\n{stale}");
        fs::write(root.join("typos.toml"), text).expect("root");
        let (code, out, err) = run(&upgrade(&["--apply", "--output=json"]), &root);
        assert_eq!(code, 1i32, "{out}{err}");
        let events = json_events(&out);
        let message = event(&events, "error")["message"].as_str().unwrap();
        assert!(message.contains("typos.toml: base "), "{message}");
    }

    #[test]
    fn a_rerun_after_the_new_bases_landed_still_merges_the_override() {
        let (_scratch, root, fresh, stale) = stale_typos("dx-adopt-upgrade-rerun-");
        let sha = blob(&root, TYPOS_BASE);
        let text = format!("# dx: override of base {sha}\n{stale}");
        fs::write(root.join("typos.toml"), text).expect("root");
        let before = dx_snapshot(&root).expect("snapshot");
        keep_override_bases(&root, &before).expect("kept");
        fs::write(root.join(TYPOS_BASE), &fresh).expect("new base");
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        let merged = fs::read_to_string(root.join("typos.toml")).expect("root");
        let new_sha = blob(&root, TYPOS_BASE);
        assert_eq!(merged, format!("# dx: override of base {new_sha}\n{fresh}"));
    }

    #[test]
    fn upgrade_says_which_files_it_could_not_refresh() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-notes-", OLD);
        dx_test_scratch::write(&root, ".devcontainer/devcontainer.json", "{ \"image\": \n")
            .unwrap();
        dx_test_scratch::write(&root, HOOK_FILES[0].path, "[]\n").unwrap();
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        for path in [".devcontainer/devcontainer.json", HOOK_FILES[0].path] {
            assert!(err.contains(path), "{path}: {err}");
        }
        let (json_code, events, stderr) = run(&upgrade(&["--apply", "--output=json"]), &root);
        assert_eq!(json_code, 0i32, "{events}{stderr}");
        let notices = events_of_kind(&json_events(&events), "notice").len();
        assert!(notices >= 2, "{events}");
    }

    #[test]
    fn upgrade_rewrites_an_old_pin_in_an_existing_ci_file() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-ci-", OLD);
        let ci = root.join(".github/workflows/ci.yml");
        fs::create_dir_all(ci.parent().expect("parent")).expect("dir");
        let fresh = dx_adopt::render_consumer_caller();
        let stale = fresh.replace(dx_adopt::CONSUMER_WORKFLOW_PIN, "0.0.1");
        fs::write(&ci, &stale).expect("stale");
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(wrote(&out).contains(&".github/workflows/ci.yml"), "{out}");
        assert_eq!(fs::read_to_string(&ci).expect("read"), fresh);
    }

    #[test]
    fn upgrade_refreshes_only_what_exists_from_the_init_plan() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-plan-", module());
        let (code, _out, err) = run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            &root,
        );
        assert_eq!(code, 0i32, "{err}");
        let plan =
            init_files::plan(&root, "refresh", false, &dx_plan::args::Agent::ALL).expect("plan");
        set_module_version(&root, OLD);
        write_patches(&root);
        let ci = root.join(".github/workflows/ci.yml");
        let fresh = dx_adopt::render_consumer_caller();
        fs::write(&ci, fresh.replace(dx_adopt::CONSUMER_WORKFLOW_PIN, "0.0.1")).expect("stale");
        let mut gone = vec![
            ".vscode/settings.json".to_owned(),
            "AGENTS.md".to_owned(),
            "CLAUDE.md".to_owned(),
            HOOK_FILES[0].path.to_owned(),
        ];
        for path in &gone {
            fs::remove_file(root.join(path)).expect("remove");
        }
        let existed: Vec<&str> = plan
            .iter()
            .map(|file| file.path.as_str())
            .filter(|path| root.join(path).exists())
            .collect();
        let (code_3, out, err_3) = apply_with(&root, &Bazels::only("bazel"));
        assert_eq!(code_3, 0i32, "{out}{err_3}");
        let known: Vec<&str> = plan.iter().map(|file| file.path.as_str()).collect();
        let written = wrote(&out);
        let refreshed = written
            .strip_prefix(&["MODULE.bazel", "MODULE.bazel.lock"])
            .unwrap_or_else(|| panic!("{out}"));
        for path in refreshed {
            assert!(known.contains(path), "{path} is not in the plan");
            assert!(existed.contains(path), "{path} did not exist before");
        }
        assert!(refreshed.contains(&".github/workflows/ci.yml"), "{out}");
        gone.retain(|path| root.join(path).exists());
        assert!(gone.is_empty(), "recreated {gone:?}");
    }

    #[test]
    fn check_mode_writes_nothing_and_reports_pending_or_current() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-check-", OLD);
        set_module_version(&root, OLD);
        fs::write(root.join("AGENTS.md"), STALE_AGENTS).expect("agents");
        let before = snapshot(&root);
        let (code, _out, err) = run(&upgrade(&[]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(
            stderr_diagnostics(&err),
            [(
                "upgrade_pending",
                format!("pin {OLD} can move to {}", module()).as_str()
            )],
            "{err}"
        );
        assert_eq!(
            next_steps(&err),
            [format!("run `dx upgrade --to {} --apply`.", module())],
            "{err}"
        );
        assert_eq!(snapshot(&root), before, "check must not write");
        let (_scratch_2, root_2) = pinned("dx-adopt-upgrade-current-", module());
        let (code_4, out, err_4) = run(&upgrade(&[]), &root_2);
        assert_eq!(code_4, 0i32, "{err_4}");
        assert_eq!(out, format!("upgrade current: {}\n", module()));
    }

    #[test]
    fn check_mode_lists_the_stale_files_apply_would_touch() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-preview-", OLD);
        set_module_version(&root, OLD);
        let (code, out, err) = run(&upgrade(&[]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(
            out.lines().next(),
            Some(format!("MODULE.bazel: rules_dx {OLD} -> {}", module()).as_str()),
            "{out}"
        );
    }

    #[test]
    fn check_lists_the_module_change_then_stale_files_then_the_lock_refresh() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-order-", OLD);
        fs::write(root.join("AGENTS.md"), STALE_AGENTS).expect("agents");
        let (code, out, err) = run(&upgrade(&[]), &root);
        assert_eq!(code, 1i32, "{err}");
        let lines: Vec<&str> = out.lines().collect();
        let at = |line: &str| {
            lines
                .iter()
                .position(|got| *got == line)
                .unwrap_or_else(|| panic!("no {line:?} line: {out}"))
        };
        let module_at = at(&format!("MODULE.bazel: rules_dx {OLD} -> {}", module()));
        let refresh_at = at("AGENTS.md: refresh");
        let then_at = at("then: bazel mod deps --lockfile_mode=update");
        assert!(module_at < refresh_at && refresh_at < then_at, "{out}");
        assert_eq!(
            stderr_diagnostics(&err),
            [(
                "upgrade_pending",
                format!("pin {OLD} can move to {}", module()).as_str()
            )],
            "{err}"
        );
    }

    #[test]
    fn check_for_another_binary_lists_existing_refreshable_files() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-other-", module());
        let before = snapshot(&root);
        let (code, out, err) = run(&upgrade(&["--to=9.9.9"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(
            out,
            format!(
                "MODULE.bazel: rules_dx {} -> 9.9.9\nthen: bazel mod deps --lockfile_mode=update\n",
                module()
            )
        );
        assert_eq!(snapshot(&root), before);
    }

    #[test]
    fn apply_adds_what_an_existing_repo_bazel_lacks() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-ignore-", module());
        fs::write(
            root.join("REPO.bazel"),
            "ignore_directories([\"vendor\"])\n",
        )
        .expect("ignore");
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        let ignored = dx_module_bazel::IgnoredDirs::read(&root).expect("reads");
        assert!(ignored.ignores(".cache/dx") && ignored.ignores("vendor"));
    }

    #[test]
    fn upgrade_moves_a_newer_pin_back() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-down-", "9.9.9");
        set_module_version(&root, "9.9.9");
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            out.lines().next(),
            Some(format!("pinned {} (upgrade from 9.9.9)", module()).as_str()),
            "{out}"
        );
        assert_eq!(read_pin(&root), module());
    }

    #[test]
    fn upgrade_changes_only_the_module_once_files_are_current() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-static-", OLD);
        write_patches(&root);
        let before = snapshot(&root);
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(wrote(&out), ["MODULE.bazel", "MODULE.bazel.lock"], "{out}");
        let changed: Vec<PathBuf> = snapshot(&root)
            .into_iter()
            .filter(|entry| !before.contains(entry))
            .map(|(path, _)| path)
            .collect();
        assert_eq!(changed, vec![root.join("MODULE.bazel")]);
    }

    #[test]
    fn upgrade_moves_forward_and_back() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-round-", OLD);
        assert_eq!(run(&upgrade(&["--apply"]), &root).0, 0i32);
        assert_eq!(read_pin(&root), module());
        set_module_version(&root, "9.9.9");
        let (code, out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(read_pin(&root), module());
    }

    #[test]
    fn the_pin_rewrite_hint_moves_an_empty_or_invalid_pin() {
        let hint = dx_adopt::pin_rewrite_hint();
        let mut words: Vec<&str> = hint.split(' ').skip(1).collect();
        words.push("--apply");
        for pin in ["", "v1"] {
            let (_scratch, root) = pinned("dx-adopt-upgrade-invalid-", pin);
            let (code, out, err) = run(&invocation(&words), &root);
            assert_eq!(code, 0i32, "{pin:?}: {out}{err}");
            assert_eq!(read_pin(&root), module());
        }
    }

    #[test]
    fn a_module_file_dx_cannot_read_is_not_a_missing_pin() {
        for (is_dir, reason) in [
            (true, "read MODULE.bazel: "),
            (false, "MODULE.bazel or its includes: "),
        ] {
            for words in [
                &["init"][..],
                &["init", "--apply"],
                &["upgrade", "--to=9.9.9"],
                &["upgrade", "--to=9.9.9", "--apply"],
            ] {
                let scratch = dx_test_scratch::tempdir("dx-adopt-unread-module-");
                let root = scratch.path().to_path_buf();
                let module = root.join("MODULE.bazel");
                if is_dir {
                    fs::create_dir_all(&module).expect("a directory as the module file");
                } else {
                    fs::write(&module, "bazel_dep(name = \"rules_dx\"").expect("module");
                }
                let before = snapshot(&root);
                let (code, out, err) = run(&invocation(words), &root);
                assert_ne!(code, 0i32, "{words:?}: {out}{err}");
                assert!(err.contains("MODULE.bazel"), "{words:?}: {err}");
                assert!(!err.contains("no rules_dx bazel_dep"), "{words:?}: {err}");
                if words[0] == "upgrade" {
                    assert!(err.contains(reason), "{words:?}: {err}");
                }
                assert_eq!(snapshot(&root), before, "{words:?}");
            }
        }
    }

    #[test]
    fn a_missing_pin_points_at_init() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-upgrade-nopin-");
        let root = scratch.path().to_path_buf();
        let (code, _out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 1i32, "{err}");
        refused(&err, "no rules_dx bazel_dep; run `dx init --apply`");
        assert!(!root.join(".dx").exists());
    }

    #[test]
    fn another_version_edits_the_dep_refreshes_and_hands_off() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-to-", "1.2.3");
        let runner = Recorder::default();
        let inv = invocation(&["upgrade", "--apply", "--to=2.0.0"]);
        let (code, out, err) = run_with(&inv, &root, &runner);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(module_text(&root), dep("2.0.0"));
        assert_eq!(out, "wrote MODULE.bazel\nwrote MODULE.bazel.lock\n");
        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 3, "{calls:?}");
        assert!(calls[1].contains(&"build".to_owned()), "{calls:?}");
        assert_eq!(
            calls[0]
                .iter()
                .skip_while(|arg| *arg != "mod")
                .collect::<Vec<_>>(),
            ["mod", "deps", "--lockfile_mode=update"],
            "{calls:?}"
        );
        assert!(
            !calls[0].iter().any(|arg| arg.starts_with("--config=")),
            "{calls:?}"
        );
        assert!(calls[2].contains(&"run".to_owned()), "{calls:?}");
        assert!(
            calls[2].ends_with(
                &[
                    "@rules_dx//dx/launch:dx",
                    "--",
                    "upgrade",
                    "--to",
                    "2.0.0",
                    "--apply"
                ]
                .map(str::to_owned)
            )
        );
    }

    #[test]
    fn a_dep_over_several_lines_moves_and_hands_off_under_its_repo_name() {
        for (extra, repo) in [("", "rules_dx"), ("    repo_name = \"my_dx\",\n", "my_dx")] {
            let (_scratch, root) = pinned("dx-adopt-upgrade-lines-", OLD);
            let text = |version: &str| {
                format!(
                    "bazel_dep(\n    name = \"rules_dx\",\n    version = \"{version}\",\n{extra})\n"
                )
            };
            fs::write(root.join("MODULE.bazel"), text(OLD)).expect("module");
            let runner = Recorder::default();
            let inv = invocation(&["upgrade", "--apply", "--to=2.0.0"]);
            let (code, out, err) = run_with(&inv, &root, &runner);
            assert_eq!(code, 0i32, "{out}{err}");
            assert_eq!(module_text(&root), text("2.0.0"));
            let calls = runner.calls.borrow();
            assert!(
                calls[1].contains(&format!("@{repo}//dx/launch:dx")),
                "{calls:?}"
            );
        }
    }

    #[test]
    fn a_handoff_stops_at_a_module_file_it_cannot_read() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-handoff-unreadable-", "1.2.3");
        let inv = invocation(&["upgrade", "--apply", "--to=2.0.0"]);
        let (code, out, err) = run_with(&inv, &root, &BlockModule { code: 0i32 });
        assert_eq!(code, ErrorKind::Infra.exit_code(), "{err}");
        assert_eq!(out, "wrote MODULE.bazel\nwrote MODULE.bazel.lock\n");
        let module = root.join("MODULE.bazel");
        let blocked = fs::read(&module).expect_err("a directory");
        failed(
            &err,
            &format!(
                "upgrade refused: cannot read {}: {blocked}; rename or remove the folder with this name; rules_dx is at 2.0.0",
                module.display()
            ),
        );
    }

    #[test]
    fn a_handoff_leaves_the_old_bases_for_the_new_version_to_merge() {
        let (_scratch, root) = synced("dx-adopt-upgrade-handoff-base-", "b.hs");
        let base = root.join(TYPOS_BASE);
        let old = fs::read(&base).expect("base");
        fs::remove_file(&base).expect("fresh clone");
        let inv = invocation(&["upgrade", "--apply", "--to=2.0.0"]);
        let (code, out, err) = run_with(&inv, &root, &Recorder::default());
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(fs::read(&base).expect("base"), old);
        assert!(!wrote(&out).contains(&TYPOS_BASE), "{out}");
    }

    #[test]
    fn a_handoff_drops_the_patch_include_and_the_same_version_writes_it() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-patches-", "1.2.3");
        let include = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";
        write_patches(&root);
        assert!(
            module_text(&root)
                .lines()
                .any(|line| format!("{line}\n") == include)
        );
        let runner = Recorder::default();
        let inv = invocation(&["upgrade", "--apply", "--to=2.0.0"]);
        let (code, out, err) = run_with(&inv, &root, &runner);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(module_text(&root), dep("2.0.0"));
        set_module_version(&root, module());
        let (code_5, out_3, err_5) = run_shipped(&upgrade(&["--apply"]), &root);
        assert_eq!(code_5, 0i32, "{out_3}{err_5}");
        assert!(
            module_text(&root)
                .lines()
                .any(|line| format!("{line}\n") == include),
            "{}",
            module_text(&root)
        );
        let left = dx_adopt::plan_user_patches(&root).expect("plan");
        assert!(left.edits.is_empty(), "{:?}", left.edits);
    }

    #[test]
    fn a_json_handoff_writes_nothing_first_and_returns_its_code() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-hand-json-", "1.2.3");
        let runner = Recorder::scripted(&[0i32, 0i32, 7i32]);
        let inv = invocation(&["upgrade", "--apply", "--to=2.0.0", "--output=json"]);
        let (code, out, _err) = run_with(&inv, &root, &runner);
        assert_eq!(code, 7i32);
        assert_eq!(out, "");
        let calls = runner.calls.borrow();
        assert_eq!(calls[2].last().map(String::as_str), Some("--output=json"));
    }

    struct HandOff {
        build: Option<i32>,
        run: Option<i32>,
    }

    impl Runner for HandOff {
        fn run(
            &self,
            argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<ChildStatus> {
            let code = if argv.iter().any(|arg| arg == "build") {
                self.build
            } else if argv.iter().any(|arg| arg == "run") {
                self.run
            } else {
                Some(0)
            };
            Ok(code.map_or_else(|| ChildStatus::signalled(Some(9)), ChildStatus::exited))
        }
    }

    #[test]
    fn a_new_dx_that_bazel_cannot_build_or_that_is_killed_says_where_the_pin_stands() {
        for (build, run_code, why) in [
            (
                Some(1),
                Some(0),
                "`bazel build @rules_dx//dx/launch:dx` exited 1",
            ),
            (
                None,
                Some(0),
                "`bazel build @rules_dx//dx/launch:dx` was killed by a signal",
            ),
            (Some(0), None, "it was killed by a signal"),
        ] {
            let (_scratch, root) = pinned("dx-adopt-upgrade-hand-off-fails-", "1.2.3");
            let inv = invocation(&["upgrade", "--apply", "--to=2.0.0"]);
            let runner = HandOff {
                build,
                run: run_code,
            };
            let (code, out, err) = run_with(&inv, &root, &runner);
            assert_eq!(code, ErrorKind::Infra.exit_code(), "{out}{err}");
            failed(
                &err,
                &format!(
                    "upgrade refused: cannot finish with rules_dx 2.0.0 ({why}); rules_dx is at 2.0.0"
                ),
            );
            assert_eq!(next_steps(&err).len(), 1, "{err}");
        }
    }

    #[test]
    fn this_dx_with_an_older_dep_edits_refreshes_and_moves_the_pin() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-older-dep-", OLD);
        fs::write(root.join("MODULE.bazel"), dep("0.0.0")).expect("module");
        let runner = Recorder::default();
        let (code, out, err) = run_with(&upgrade(&["--apply"]), &root, &runner);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            user_patches::without_include(&module_text(&root)),
            dep(module())
        );
        assert_eq!(read_pin(&root), module());
        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert_eq!(calls[0], calls[1]);
        assert!(
            wrote(&out).starts_with(&["MODULE.bazel", "MODULE.bazel.lock"]),
            "{out}"
        );
    }

    #[test]
    fn a_failed_refresh_puts_every_file_back() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-refresh-fails-", OLD);
        fs::write(root.join("MODULE.bazel"), dep(OLD)).expect("module");
        let before = snapshot(&root);
        let runner = Recorder::scripted(&[1i32]);
        let (code, _out, err) = run_with(&upgrade(&["--apply"]), &root, &runner);
        assert_eq!(code, 1i32, "{err}");
        refused(
            &err,
            "refreshing MODULE.bazel.lock failed (exit 1); MODULE.bazel restored",
        );
        assert_eq!(snapshot(&root), before);
        assert_eq!(runner.calls.borrow().len(), 1);
    }

    #[test]
    fn a_host_dependent_lock_puts_every_file_back() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-host-lock-", OLD);
        fs::write(root.join("MODULE.bazel"), dep(OLD)).expect("module");
        fs::write(
            root.join("MODULE.bazel.lock"),
            r#"{"moduleExtensions": {"@@rules_go+//go:extensions.bzl%go_sdk": {"os:linux,arch:amd64": {}}}}"#,
        )
        .expect("lock");
        let before = snapshot(&root);
        let runner = Recorder::default();
        let (code, _out, err) = run_with(&upgrade(&["--apply"]), &root, &runner);
        assert_eq!(code, 1i32, "{err}");
        refused(
            &err,
            &format!(
                "refreshing MODULE.bazel.lock failed ({} locks @@rules_go+//go:extensions.bzl%go_sdk (os:linux,arch:amd64) per host; every module extension must keep one `general` entry, so read the host in a repository rule, not in the extension); MODULE.bazel restored",
                root.join("MODULE.bazel.lock").display()
            ),
        );
        assert_eq!(snapshot(&root), before);
    }

    #[test]
    fn a_dep_in_an_included_file_is_refused() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-include-", OLD);
        fs::write(
            root.join("MODULE.bazel"),
            "include(\"//:deps.MODULE.bazel\")\n",
        )
        .expect("module");
        fs::write(root.join("deps.MODULE.bazel"), dep(OLD)).expect("include");
        let (code, _out, err) = run_with(&upgrade(&["--apply"]), &root, &Recorder::default());
        assert_eq!(code, 1i32, "{err}");
        refused(
            &err,
            "deps.MODULE.bazel: the rules_dx bazel_dep must be in MODULE.bazel itself, not an included file; move it there",
        );
    }

    #[test]
    fn no_rules_dx_dep_is_refused_without_a_runner_call() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-no-dep-", OLD);
        fs::write(root.join("MODULE.bazel"), "module(name = \"x\")\n").expect("module");
        let before = snapshot(&root);
        let runner = Recorder::default();
        let (code, _out, err) = run_with(&upgrade(&["--apply"]), &root, &runner);
        assert_eq!(code, 1i32, "{err}");
        refused(&err, "no rules_dx bazel_dep; run `dx init --apply`");
        assert_eq!(snapshot(&root), before);
        assert!(runner.calls.borrow().is_empty());
    }

    #[test]
    fn an_unreadable_lockfile_is_refused_before_the_edit() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-lock-dir-", OLD);
        fs::write(root.join("MODULE.bazel"), dep(OLD)).expect("module");
        fs::remove_file(root.join("MODULE.bazel.lock")).expect("lock");
        fs::create_dir_all(root.join("MODULE.bazel.lock")).expect("lock dir");
        let runner = Recorder::default();
        let (code, _out, err) = run_with(&upgrade(&["--apply"]), &root, &runner);
        assert_eq!(code, 36i32, "{err}");
        let unreadable =
            fs::read_to_string(root.join("MODULE.bazel.lock")).expect_err("a directory");
        refused(
            &err,
            &format!(
                "cannot read {}: {unreadable}; rename or remove the folder with this name",
                root.join("MODULE.bazel.lock").display()
            ),
        );
        assert_eq!(module_text(&root), dep(OLD));
        assert!(runner.calls.borrow().is_empty());
    }

    #[test]
    fn a_failed_restore_is_reported_not_claimed() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-restore-fails-", OLD);
        fs::write(root.join("MODULE.bazel"), dep(OLD)).expect("module");
        let (code, _out, err) =
            run_with(&upgrade(&["--apply"]), &root, &BlockModule { code: 1i32 });
        assert_eq!(code, 1i32, "{err}");
        let blocked = fs::write(root.join("MODULE.bazel"), "").expect_err("a directory");
        failed(
            &err,
            &format!(
                "upgrade failed: refreshing MODULE.bazel.lock failed (exit 1); restoring MODULE.bazel failed: {blocked}; still changed: MODULE.bazel"
            ),
        );
        assert!(
            next_steps(&err)[0].contains("git checkout -- MODULE.bazel"),
            "{err}"
        );
    }

    #[test]
    fn check_mode_names_the_planned_module_change_and_runs_nothing() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-plan-", module());
        fs::write(root.join("MODULE.bazel"), dep(OLD)).expect("module");
        let before = snapshot(&root);
        let runner = Recorder::default();
        let (code, out, err) = run_with(&upgrade(&[]), &root, &runner);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(
            out,
            format!(
                "MODULE.bazel: rules_dx {OLD} -> {}\nthen: bazel mod deps --lockfile_mode=update\n",
                module()
            )
        );
        assert_eq!(snapshot(&root), before);
        assert!(runner.calls.borrow().is_empty());
    }

    #[test]
    fn no_lockfile_checks_resolution_without_writing_one() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-no-lock-", OLD);
        fs::write(root.join("MODULE.bazel"), dep(OLD)).expect("module");
        fs::remove_file(root.join("MODULE.bazel.lock")).expect("lock");
        let runner = Recorder::default();
        let (code, out, err) = run_with(&upgrade(&["--apply"]), &root, &runner);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            user_patches::without_include(&module_text(&root)),
            dep(module())
        );
        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(calls[0].ends_with(&["deps".to_owned(), "--lockfile_mode=off".to_owned()]));
    }

    #[test]
    fn no_lockfile_and_a_failed_resolution_restores_the_module() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-no-lock-fails-", "1.2.3");
        fs::remove_file(root.join("MODULE.bazel.lock")).expect("lock");
        let before = snapshot(&root);
        let runner = Recorder::scripted(&[1i32]);
        let inv = invocation(&["upgrade", "--apply", "--to=9.9.9"]);
        let (code, _out, err) = run_with(&inv, &root, &runner);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(snapshot(&root), before);
        assert_eq!(runner.calls.borrow().len(), 1);
    }

    #[test]
    fn a_rerun_after_apply_succeeds() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-rerun-", OLD);
        let apply = upgrade(&["--apply"]);
        assert_eq!(run(&apply, &root).0, 0i32);
        let (code, out, err) = run(&apply, &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(out, format!("pinned {} (upgrade current)\n", module()));
    }

    #[test]
    fn a_workspace_without_a_rules_dx_dep_is_refused() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-nodep-", module());
        fs::write(root.join("MODULE.bazel"), "module(name = \"x\")\n").expect("module");
        let (code, _out, err) = run(&upgrade(&["--apply"]), &root);
        assert_eq!(code, 1i32, "{err}");
        refused(&err, "no rules_dx bazel_dep; run `dx init --apply`");
    }

    #[test]
    fn upgrade_json_streams_the_status_envelope() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-json-", OLD);
        let (code, out, _err) = run(&upgrade(&["--apply", "--output=json"]), &root);
        assert_eq!(code, 0i32, "{out}");
        let events = json_events(&out);
        assert_eq!(
            event_kinds(&events),
            vec!["command_started", "status", "command_finished"]
        );
        assert_eq!(events[1]["name"], "pin");
        let (_scratch_3, root_3) = pinned("dx-adopt-upgrade-json-refused-", OLD);
        fs::remove_file(root_3.join("MODULE.bazel")).expect("module");
        let inv = upgrade(&["--apply", "--output=json"]);
        let (code_6, out_4, _err_2) = run(&inv, &root_3);
        assert_eq!(code_6, 1i32);
        let events_2 = json_events(&out_4);
        assert_eq!(
            event_kinds(&events_2),
            vec!["command_started", "error", "command_finished"]
        );
        assert_eq!(event(&events_2, "error")["code"], "upgrade_failed");
    }

    #[test]
    fn an_orphaned_agents_marker_after_the_pin_lands_names_recovery() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-orphan-", OLD);
        fs::write(root.join("AGENTS.md"), "# Mine\n<!-- dx:begin -->\n").expect("agents");
        let apply = upgrade(&["--apply"]);
        let (code, _out, err) = run(&apply, &root);
        assert_eq!(code, 1i32, "{err}");
        failed(
            &err,
            &format!(
                "pinned {} but AGENTS.md not refreshed: AGENTS.md has <!-- dx:begin --> without <!-- dx:end -->; add the end marker or remove the begin marker",
                module()
            ),
        );
        assert_eq!(
            next_steps(&err),
            [format!(
                "fix the error above and run `dx upgrade --to {} --apply`.",
                module()
            )],
            "{err}"
        );
        assert_eq!(read_pin(&root), module());
        fs::write(root.join("AGENTS.md"), STALE_AGENTS).expect("fix");
        let (code_7, out, err_6) = run(&apply, &root);
        assert_eq!(code_7, 0i32, "{out}{err_6}");
        assert_eq!(wrote(&out).first(), Some(&"AGENTS.md"), "{out}");
    }

    fn run_latest(
        newest: &dyn Fn() -> Result<String, DxError>,
        root: &Path,
    ) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = upgrade_with(
            &invocation(&["upgrade"]),
            env(root, &mut out, &mut err),
            PATCHES,
            newest,
        );
        (
            code,
            String::from_utf8(out).expect("out"),
            String::from_utf8(err).expect("err"),
        )
    }

    fn apply_to(to: &str, root: &Path, bazels: &Bazels) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let env = AdoptEnv {
            query_runner: bazels,
            refresh_ide: &|bazel: &str| {
                bazels.ide.borrow_mut().push(bazel.to_owned());
                None
            },
            runner: bazels,
            ..env(root, &mut out, &mut err)
        };
        let code = execute_upgrade(
            &invocation(&["upgrade", "--apply", "--to", to]),
            env,
            PATCHES,
        );
        (
            code,
            String::from_utf8(out).expect("out"),
            String::from_utf8(err).expect("err"),
        )
    }

    fn apply_with(root: &Path, bazels: &Bazels) -> (i32, String, String) {
        apply_to(module(), root, bazels)
    }

    fn bazel_pinned(prefix: &str, bazel: &str) -> (impl Sized, PathBuf) {
        rules_and_bazel_pinned(prefix, module(), bazel)
    }

    fn rules_and_bazel_pinned(prefix: &str, rules: &str, bazel: &str) -> (impl Sized, PathBuf) {
        let (scratch, root) = pinned(prefix, rules);
        write_patches(&root);
        fs::write(root.join(BAZEL_PIN), bazel).expect("bazel pin");
        (scratch, root)
    }

    fn lock_text(root: &Path) -> String {
        fs::read_to_string(root.join(ROOT_LOCK)).expect("lock")
    }

    #[test]
    fn a_moved_bazel_pin_refreshes_the_lock_with_the_pinned_bazel() {
        let bin = dx_test_scratch::tempdir("dx-adopt-upgrade-bin-");
        let dirs = ["old", "new"].map(|dir| bin.path().join(dir));
        for dir in &dirs {
            fs::create_dir_all(dir).expect("dir");
            fs::write(dir.join("bazel"), "").expect("bazel");
        }
        let later = dirs[1].join("bazel").display().to_string();
        for program in ["bazel", BAZELISK, later.as_str()] {
            let (_scratch, root) = bazel_pinned("dx-adopt-upgrade-bazel-", STALE_BAZEL);
            let bazels = Bazels {
                path: std::env::join_paths(&dirs).expect("path"),
                ..Bazels::only(program)
            };
            let (code, out, err) = apply_with(&root, &bazels);
            assert_eq!(code, 0i32, "{program}: {out}{err}");
            assert_eq!(wrote(&out), [BAZEL_PIN, ROOT_LOCK], "{out}");
            let refreshes = bazels.refreshes.borrow();
            let &[(ref argv, ref pin)] = refreshes.as_slice() else {
                panic!("{refreshes:?}");
            };
            assert_eq!(argv.first().map(String::as_str), Some(program));
            assert!(
                argv.ends_with(&["mod", "deps", "--lockfile_mode=update"].map(str::to_owned)),
                "{argv:?}"
            );
            assert_ne!(pin, STALE_BAZEL);
        }
    }

    #[test]
    fn a_rerun_refreshes_the_lock_an_interrupted_run_left() {
        for bazel in ["", "8.4.0\n", STALE_BAZEL] {
            let (_scratch, root) = bazel_pinned("dx-adopt-upgrade-interrupted-", bazel);
            let bazels = Bazels::only("bazel");
            let (code, out, err) = apply_with(&root, &bazels);
            assert_eq!(code, 0i32, "{bazel:?}: {out}{err}");
            fs::write(root.join(ROOT_LOCK), "{}\n").expect("old lock");
            let (code_2, out_2, err_2) = apply_with(&root, &bazels);
            assert_eq!(code_2, 0i32, "{bazel:?}: {out_2}{err_2}");
            assert_eq!(wrote(&out_2), [ROOT_LOCK], "{bazel:?}: {out_2}");
            assert_eq!(lock_text(&root), APPLIED_LOCK);
            let (_code, out_3, err_3) = apply_with(&root, &bazels);
            assert!(wrote(&out_3).is_empty(), "{bazel:?}: {out_3}{err_3}");
        }
    }

    #[test]
    fn every_step_runs_the_bazel_that_the_workspace_pins() {
        for (from, to, bazel, want) in [
            (
                module(),
                module(),
                "8.4.0\n",
                &[(BAZELISK, "mod"), (BAZELISK, "ide")][..],
            ),
            (
                OLD,
                module(),
                "8.4.0\n",
                &[(BAZELISK, "mod"), (BAZELISK, "mod"), (BAZELISK, "ide")],
            ),
            (
                OLD,
                module(),
                STALE_BAZEL,
                &[("bazel", "mod"), (BAZELISK, "mod"), (BAZELISK, "ide")],
            ),
            (
                OLD,
                "9.9.9",
                "8.4.0\n",
                &[(BAZELISK, "mod"), (BAZELISK, "build"), (BAZELISK, "run")],
            ),
        ] {
            let (_scratch, root) =
                rules_and_bazel_pinned("dx-adopt-upgrade-bazel-steps-", from, bazel);
            let bazels = Bazels::only(BAZELISK);
            let (code, out, err) = apply_to(to, &root, &bazels);
            assert_eq!(code, 0i32, "{from} {to} {bazel:?}: {out}{err}");
            let refreshes = bazels.refreshes.borrow();
            let ide = bazels.ide.borrow();
            let ran: Vec<(&str, &str)> = refreshes
                .iter()
                .map(|entry| {
                    let verb = entry.0.iter().skip(1).find(|arg| !arg.starts_with('-'));
                    (entry.0[0].as_str(), verb.expect("verb").as_str())
                })
                .chain(ide.iter().map(|program| (program.as_str(), "ide")))
                .collect();
            assert_eq!(ran, want, "{from} {to} {bazel:?}");
        }
    }

    #[test]
    fn a_bazel_that_is_not_the_pinned_one_never_writes_the_lock() {
        let wrong = || Bazels::only("missing");
        for (pin, bazels, reason) in [
            (
                "8.4.0\n",
                wrong(),
                "the workspace pins Bazel 8.4.0, but `bazel` is 0.0.1-dx1; put Bazelisk on PATH as `bazel`",
            ),
            (
                "8.x\n",
                wrong(),
                "the workspace pins Bazel 8.x, but `bazel` is 0.0.1-dx1; put Bazelisk on PATH as `bazel`",
            ),
            (
                "8.4.0\n",
                Bazels {
                    absent: BAZELISK,
                    ..wrong()
                },
                "the workspace pins Bazel 8.4.0, but `bazel` is 0.0.1-dx1; put Bazelisk on PATH as `bazel`",
            ),
            (
                "8.4.0\n",
                Bazels {
                    absent: "bazel",
                    ..wrong()
                },
                "the workspace pins Bazel 8.4.0, but `/opt/bazelisk` is 0.0.1-dx1; put Bazelisk on PATH as `bazel`",
            ),
            (
                "8.4.0\n",
                Bazels {
                    version_env: "0.0.1-dx1",
                    ..wrong()
                },
                "the workspace pins Bazel 8.4.0, but `bazel` is 0.0.1-dx1; unset USE_BAZEL_VERSION and put Bazelisk on PATH as `bazel`",
            ),
            (
                "8.4.0\n",
                Bazels {
                    other: "",
                    ..wrong()
                },
                "`bazel --version`: no version (could not download Bazel)",
            ),
        ] {
            for (from, to) in [(module(), module()), (OLD, module()), (OLD, "9.9.9")] {
                let case = format!("{from} {to}: {reason}");
                let (_scratch, root) =
                    rules_and_bazel_pinned("dx-adopt-upgrade-bazel-wrong-", from, pin);
                let before = snapshot(&root);
                let (code, _out, err) = apply_to(to, &root, &bazels);
                assert_eq!(code, 1i32, "{case}: {err}");
                if from == to {
                    failed(
                        &err,
                        &format!("pinned {to} but MODULE.bazel.lock not refreshed: {reason}"),
                    );
                    assert_eq!(
                        next_steps(&err),
                        [format!(
                            "fix the error above and run `dx upgrade --to {to} --apply`."
                        )],
                        "{err}"
                    );
                } else {
                    refused(&err, reason);
                    assert_eq!(snapshot(&root), before, "{case}");
                }
                assert!(bazels.refreshes.borrow().is_empty(), "{case}");
                assert!(bazels.ide.borrow().is_empty(), "{case}");
                assert_eq!(lock_text(&root), "{}\n", "{case}");
                let (code_2, out_2, err_2) = apply_to(to, &root, &Bazels::only("bazel"));
                assert_eq!(code_2, 0i32, "{case}: {out_2}{err_2}");
                assert!(wrote(&out_2).contains(&ROOT_LOCK), "{case}: {out_2}");
                assert_eq!(lock_text(&root), APPLIED_LOCK, "{case}");
            }
        }
    }

    #[test]
    fn a_failed_refresh_keeps_the_new_bazel_pin_and_a_rerun_refreshes_again() {
        let (_scratch, root) = bazel_pinned("dx-adopt-upgrade-bazel-fails-", STALE_BAZEL);
        let failing = Bazels {
            exit: 1,
            ..Bazels::only("bazel")
        };
        let (code, _out, err) = apply_with(&root, &failing);
        assert_eq!(code, 1i32, "{err}");
        failed(
            &err,
            &format!(
                "pinned {} but refreshing MODULE.bazel.lock failed (exit 1); MODULE.bazel.lock restored",
                module()
            ),
        );
        assert_eq!(lock_text(&root), "{}\n");
        let (code_2, out, err_2) = apply_with(&root, &Bazels::only("bazel"));
        assert_eq!(code_2, 0i32, "{out}{err_2}");
        assert_eq!(wrote(&out), [ROOT_LOCK], "{out}");
    }

    #[cfg(unix)]
    #[test]
    fn a_blocked_refresh_lists_the_files_it_changed_and_a_rerun_finishes() {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = |dir: &Path, bits: u32| {
            fs::set_permissions(dir, fs::Permissions::from_mode(bits)).expect("chmod");
        };
        let [claude, codex] = [HOOK_FILES[0].path, HOOK_FILES[1].path];
        dx_test_scratch::obey_permissions();
        for (blocked, stale, changed, left) in [
            (
                ".codex",
                [claude, codex],
                format!("wrote {claude}"),
                format!("wrote {codex}"),
            ),
            (
                ".cache/dx/config/stray",
                [".dx/stray", ".cache/dx/config/stray/old"],
                "removed .dx/stray".to_owned(),
                "removed .cache/dx/config/stray/old".to_owned(),
            ),
        ] {
            let (_scratch, root) = pinned("dx-adopt-upgrade-blocked-", module());
            let init = invocation(&["init", "--apply", "--agents=claude,codex"]);
            let (adopted, _, init_err) = run(&init, &root);
            assert_eq!(adopted, 0i32, "{init_err}");
            let old = module_text(&root).replacen(module(), OLD, 1);
            fs::write(root.join("MODULE.bazel"), old).expect("old pin");
            for path in stale {
                dx_testing::write(&root.join(path), "{}\n");
            }
            mode(&root.join(blocked), 0o500);
            let (code, out, err) = apply_with(&root, &Bazels::only("bazel"));
            assert_ne!(code, 0i32, "{blocked}: {out}");
            let diagnostics = stderr_diagnostics(&err);
            assert_eq!(diagnostics.len(), 1, "{blocked}: {err}");
            assert_eq!(diagnostics[0].0, "upgrade_failed", "{blocked}: {err}");
            assert_eq!(
                out.lines().collect::<Vec<_>>(),
                ["wrote MODULE.bazel", "wrote MODULE.bazel.lock", &changed],
                "{blocked}: {err}"
            );
            mode(&root.join(blocked), 0o755);
            let (rerun, rerun_out, rerun_err) = apply_with(&root, &Bazels::only("bazel"));
            assert_eq!(rerun, 0i32, "{blocked}: {rerun_out}{rerun_err}");
            assert!(
                rerun_out.lines().any(|line| line == left),
                "{blocked}: {rerun_out}"
            );
        }
    }

    #[test]
    fn only_an_existing_lock_is_refreshed() {
        for locked in [true, false] {
            let (_scratch, root) = bazel_pinned("dx-adopt-upgrade-bazel-lock-", STALE_BAZEL);
            if !locked {
                fs::remove_file(root.join(ROOT_LOCK)).expect("lock");
            }
            let (_code, out, err) = run(&upgrade(&[]), &root);
            assert_eq!(
                out.lines().skip(1).collect::<Vec<_>>(),
                vec!["then: bazel mod deps --lockfile_mode=update"; usize::from(locked)],
                "{out}{err}"
            );
            let bazels = Bazels::only("bazel");
            let (code_2, out_2, err_2) = apply_with(&root, &bazels);
            assert_eq!(code_2, 0i32, "{out_2}{err_2}");
            assert_eq!(bazels.refreshes.borrow().len(), usize::from(locked));
            assert_eq!(root.join(ROOT_LOCK).exists(), locked);
        }
    }

    #[test]
    fn upgrade_without_to_checks_against_the_newest_release() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-latest-", OLD);
        let before = snapshot(&root);
        let (code, out, err) = run_latest(&|| Ok("9.9.9".to_owned()), &root);
        assert_eq!(code, 1i32, "{out}{err}");
        assert_eq!(
            out,
            format!(
                "MODULE.bazel: rules_dx {OLD} -> 9.9.9\nthen: bazel mod deps --lockfile_mode=update\n"
            )
        );
        assert_eq!(
            stderr_diagnostics(&err),
            [(
                "upgrade_pending",
                format!("pin {OLD} can move to 9.9.9").as_str()
            )],
            "{err}"
        );
        assert_eq!(
            next_steps(&err),
            ["run `dx upgrade --to 9.9.9 --apply`."],
            "{err}"
        );
        assert_eq!(snapshot(&root), before);
    }

    #[test]
    fn upgrade_without_to_says_why_the_newest_release_is_unknown() {
        let (_scratch, root) = pinned("dx-adopt-upgrade-offline-", OLD);
        let (code, out, err) = run_latest(&|| Err(DxError::infra("offline")), &root);
        assert_eq!(code, ErrorKind::Infra.exit_code(), "{out}{err}");
        failed(&err, "cannot find the newest rules_dx: offline");
        assert_eq!(next_steps(&err), ["pass `--to <version>`."], "{err}");
    }

    #[test]
    fn latest_release_reads_registry_metadata() {
        let fetch = |url: &str| {
            assert_eq!(
                url,
                "https://bcr.bazel.build/modules/rules_dx/metadata.json"
            );
            Ok(r#"{"versions":["1.0.0","1.2.0","2.0.0-rc1"],"yanked_versions":{}}"#.to_owned())
        };
        assert_eq!(latest_release(&fetch).as_deref(), Ok("1.2.0"));
    }
}
