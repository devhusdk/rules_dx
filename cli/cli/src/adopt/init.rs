use std::ffi::OsString;
use std::io::Write;

use dx_exec_core::common::{check_stdout_write, emit_built, emit_event, refusal, report_dx_error};
use dx_exec_core::notice_codes::{CODE_INIT_ABSENT, CODE_INIT_PLAN_PARTIAL};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, PlanFindingEvent, command_finished, command_started,
    init_plan_event, notice_event, write_stderr,
};
use dx_plan::args::{Agent, Invocation};

use dx_error::ErrorKind;

use super::init_files;
use super::init_files::InitFile;
use super::init_files::Mode;
use super::wiring;
use super::{from_adopt, operational, summaries_suppressed};
use alloc::collections::BTreeMap;
use alloc::collections::BTreeSet;
use dx_adopt::AdoptError;
use dx_adopt::Applied;
use dx_error::DxError;
use dx_path::lookup;
use dx_plan::args::Ci;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

pub(crate) const CODE_INIT_FAILED: &str = "init_failed";

fn invalid_module_code(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &AdoptError,
) -> i32 {
    let failure = from_adopt("", error);
    if failure.kind() == ErrorKind::Usage {
        return refusal(invocation.output, out, err, failure.message());
    }
    report_dx_error(invocation.output, out, err, CODE_INIT_FAILED, &failure)
}

struct Target {
    agents: Vec<Agent>,
    blocker: Option<String>,
    ci: Option<Ci>,
    dir: String,
    module: String,
    prefix: String,
    root: PathBuf,
}

impl Target {
    fn apply_command(&self) -> String {
        let mut command = "dx init".to_owned();
        if !self.dir.is_empty() {
            command.push(' ');
            command.push_str(&self.dir);
        }
        command.push_str(" --apply");
        if let Some(ci) = self.ci {
            command.push_str(" --ci=");
            command.push_str(ci_name(ci));
        }
        if !self.agents.is_empty() {
            let names: Vec<&str> = self.agents.iter().map(|agent| agent.name()).collect();
            command.push_str(" --agents=");
            command.push_str(&names.join(","));
        }
        command
    }

    fn plan(&self) -> Result<Vec<InitFile>, AdoptError> {
        init_files::plan_for(
            &self.root,
            &self.module,
            self.blocker.is_none() || !self.root.join("MODULE.bazel").exists(),
            &self.agents,
            self.ci,
        )
    }

    fn resolve(invocation: &Invocation, workspace: &Path) -> Result<Self, AdoptError> {
        let given = invocation.targets.first().map_or("", String::as_str);
        let dir = dx_adopt::validate_init_dir(given)?;
        let module = dx_adopt::init_dir_module(&dir);
        if module.is_empty() {
            return Err(AdoptError::InitInvalidModule {
                module: given.to_owned(),
                reason: "the directory name holds no [a-z] letter to name the module".to_owned(),
            });
        }
        let root = if dir.is_empty() {
            workspace.to_path_buf()
        } else {
            workspace.join(&dir)
        };
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let blocker = dx_adopt::fresh_blocker(&root);
        Ok(Self {
            agents: invocation.agents.clone(),
            blocker,
            ci: invocation.ci,
            dir,
            module,
            prefix,
            root,
        })
    }
}

const fn ci_name(ci: Ci) -> &'static str {
    match ci {
        Ci::Github => "github",
        Ci::Gitlab => "gitlab",
        Ci::None => "none",
    }
}

fn license_ids(
    given: &[String],
    root: &Path,
    platform: Option<&str>,
) -> Result<BTreeSet<String>, String> {
    let module = fs::read_to_string(root.join("MODULE.bazel")).unwrap_or_default();
    let accepted = dx_adopt::accepted_license_ids(&module);
    let given_ids: BTreeSet<String> = given.iter().cloned().collect();
    let missing: Vec<String> = platform
        .map(|platform| dx_adopt::needed_licenses(root, platform))
        .unwrap_or_default()
        .into_iter()
        .filter(|needed| !given_ids.contains(&needed.id) && !accepted.contains(&needed.id))
        .map(|needed| {
            format!(
                "{} needs license {}; accept it with --accept-license {}",
                needed.language, needed.id, needed.id
            )
        })
        .collect();
    if !missing.is_empty() {
        return Err(missing.join("; "));
    }
    Ok(given_ids.difference(&accepted).cloned().collect())
}

fn write_license_accept(root: &Path, ids: &BTreeSet<String>) -> Result<bool, AdoptError> {
    if ids.is_empty() {
        return Ok(false);
    }
    let old = fs::read_to_string(root.join("MODULE.bazel")).unwrap_or_default();
    let mut new = old.clone();
    if !new.is_empty() && !new.ends_with('\n') {
        new.push('\n');
    }
    new.push_str(&dx_adopt::render_license_accept(&old, ids));
    dx_adopt::write_edit_or_create(
        root,
        &dx_adopt::ModuleEdit {
            new,
            old,
            path: "MODULE.bazel".to_owned(),
        },
    )?;
    Ok(true)
}

fn prefixed(prefix: &str, paths: Vec<String>) -> impl Iterator<Item = String> + '_ {
    paths.into_iter().map(move |path| format!("{prefix}{path}"))
}

fn validate_init_args(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Option<i32> {
    if invocation.applies() && invocation.output == OutputMode::Json {
        return Some(refusal(
            invocation.output,
            out,
            err,
            "dx init --apply has no JSON output; drop --output=json",
        ));
    }
    if !invocation.accept_license.is_empty() && !invocation.applies() {
        return Some(refusal(
            invocation.output,
            out,
            err,
            "dx init --accept-license writes MODULE.bazel; add --apply",
        ));
    }
    let known = dx_adopt::known_license_ids();
    let unknown = invocation
        .accept_license
        .iter()
        .find(|id| !known.contains(*id))?;
    let ids: Vec<&str> = known.iter().map(String::as_str).collect();
    Some(refusal(
        invocation.output,
        out,
        err,
        &format!(
            "dx init: unknown license id {unknown}; the ids are {}",
            ids.join(", ")
        ),
    ))
}

fn collect_init_notes(
    invocation: &Invocation,
    target: &Target,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Vec<String>, i32> {
    let root = target.root.as_path();
    let mut notes = Vec::new();
    notes
        .extend(dx_adopt::workspace_finding(root).map(|file_item| {
            format!("{} ({}:{})", file_item.hint, file_item.file, file_item.line)
        }));
    let plan = dx_adopt::preflight(root, &dx_adopt::render_consumer_module_setup());
    if plan.applicable {
        let hard: Vec<&str> = plan.hard().map(|file| file.subject.as_str()).collect();
        if !hard.is_empty() {
            write_stderr(
                err,
                format_args!(
                    "{}",
                    dx_adopt::render_plan_text(&target.module, &target.apply_command(), &plan)
                ),
            );
            return Err(operational(
                invocation,
                out,
                err,
                CODE_INIT_FAILED,
                &format!(
                    "init plan: {} hard conflicts ({}); next: resolve {} hard conflict(s), then run `{}`",
                    hard.len(),
                    hard.join(", "),
                    hard.len(),
                    target.apply_command()
                ),
            ));
        }
        notes.extend(plan.findings.iter().map(|file_item| {
            format!("{} ({}:{})", file_item.hint, file_item.file, file_item.line)
        }));
    }
    Ok(notes)
}

pub(crate) fn execute_init(
    invocation: &Invocation,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let target = match Target::resolve(invocation, workspace) {
        Ok(target) => target,
        Err(error) => return invalid_module_code(invocation, out, err, &error),
    };
    let root = target.root.as_path();
    if let Some(code) = validate_init_args(invocation, out, err) {
        return code;
    }
    if !invocation.applies() {
        return check_init(invocation, &target, out, err);
    }
    let licenses = match license_ids(&invocation.accept_license, root, dx_adopt::host_platform()) {
        Ok(ids) => ids,
        Err(message) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                CODE_INIT_FAILED,
                &DxError::failure(format!("dx init: {message}")),
            );
        }
    };
    let planned = match target.plan() {
        Ok(files) => files,
        Err(error) => return invalid_module_code(invocation, out, err, &error),
    };
    if let Err(error) = init_files::preflight(root, &target.prefix, &planned) {
        return report_dx_error(invocation.output, out, err, CODE_INIT_FAILED, &error);
    }
    let mut notes = match collect_init_notes(invocation, &target, out, err) {
        Ok(notes) => notes,
        Err(code) => return code,
    };
    let mut applied = Applied::default();
    let result = init_files::apply(
        root,
        &target.prefix,
        &planned,
        Mode::Create,
        &mut applied,
        &mut notes,
    )
    .and_then(|()| {
        let module = format!("{}MODULE.bazel", target.prefix);
        let wrote = write_license_accept(root, &licenses)
            .map_err(|error| from_adopt(&target.prefix, &error))?;
        if wrote && !applied.wrote.contains(&module) {
            applied.wrote.push(module);
        }
        Ok(())
    });
    let runner = host_runner();
    if result.is_ok() {
        notes.push(sync_note(
            runner,
            applied
                .refused
                .contains(&format!("{}.envrc", target.prefix)),
        ));
    }
    if result.is_ok() {
        notes.extend(github_notes(&planned));
    }
    let code = wiring::report(
        invocation,
        &applied,
        &notes,
        result,
        CODE_INIT_FAILED,
        out,
        err,
    );
    if code == 0i32
        && !summaries_suppressed(invocation)
        && let Err(exit) = check_stdout_write(write!(
            out,
            "{}",
            next_steps(runner, target.blocker.is_some())
        ))
    {
        return exit;
    }
    code
}

fn dx_on_path(path: Option<OsString>) -> bool {
    path.is_some_and(|found| lookup::find_command_in(&found, "dx").is_some())
}

const fn dx_runner(on_path: bool) -> &'static str {
    if on_path { "dx" } else { "tools/dx" }
}

fn host_runner() -> &'static str {
    dx_runner(dx_on_path(std::env::var_os("PATH")))
}

fn sync_note(runner: &str, envrc_refused: bool) -> String {
    if envrc_refused {
        format!(
            "next: run `{runner} sync` to fill .dx/local; .envrc already exists, so add these lines to it, then `direnv allow`: PATH_add .dx/local/bin and watch_file .dx/local/current"
        )
    } else {
        format!("next: run `{runner} sync` to fill .dx/local, then `direnv allow`")
    }
}

fn github_notes(planned: &[InitFile]) -> Vec<String> {
    if planned
        .iter()
        .any(|file| file.path == ".github/workflows/ci.yml")
    {
        dx_adopt::GITHUB_SETTINGS_NOTES
            .iter()
            .map(|line| (*line).to_owned())
            .collect()
    } else {
        Vec::new()
    }
}

fn next_steps(runner: &str, adopting: bool) -> String {
    if adopting {
        format!("next: run `{runner} build //...`\n")
    } else {
        format!(
            "next: add your code, then run `{runner} generate --apply` and `{runner} build //...`\n"
        )
    }
}

fn render_creation_plan(prefix: &str, paths: &[&String], apply: &str) -> String {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for path in paths {
        let relative = path.strip_prefix(prefix).unwrap_or(path);
        let group = relative.split_once('/').map_or("(root)", |(top, _)| top);
        groups.entry(group).or_default().push(relative);
    }
    let mut text = format!("would create {} files:\n", paths.len());
    for (group, files) in &groups {
        text.push_str("  ");
        text.push_str(group);
        text.push('\n');
        for file in files {
            text.push_str("    ");
            text.push_str(file);
            text.push('\n');
        }
    }
    text.push_str("run `");
    text.push_str(apply);
    text.push_str("` to create them\n");
    text
}

fn absent_message(absent: &[String], apply: &str) -> String {
    format!(
        "init absent: {} (run `{apply}` to recreate)",
        absent.join(", ")
    )
}

fn emit_check_plan(
    invocation: &Invocation,
    target: &Target,
    plan: Option<&dx_adopt::Preflight>,
    json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let workspace = target.root.as_path();
    let module = target.module.as_str();
    if let Some(file_value) = dx_adopt::workspace_finding(workspace) {
        if json {
            let event = init_plan_event(&PlanFindingEvent {
                after: file_value.after,
                before: file_value.before,
                file: file_value.file,
                hint: file_value.hint,
                kind: file_value.kind.id().to_owned(),
                line: file_value.line,
                strength: "advisory".to_owned(),
                subject: file_value.subject,
            });
            emit_built(out, event)?;
        } else if !summaries_suppressed(invocation) {
            write_stderr(
                err,
                format_args!(
                    "advisory: {} ({}:{})\n",
                    file_value.hint, file_value.file, file_value.line
                ),
            );
        }
    }
    if let (Some(plan), true) = (plan, json) {
        for file_value in &plan.findings {
            let event = init_plan_event(&PlanFindingEvent {
                after: file_value.after.clone(),
                before: file_value.before.clone(),
                file: file_value.file.clone(),
                hint: file_value.hint.clone(),
                kind: file_value.kind.id().to_owned(),
                line: file_value.line,
                strength: if file_value.hard { "hard" } else { "advisory" }.to_owned(),
                subject: file_value.subject.clone(),
            });
            emit_built(out, event)?;
        }
        for note in &plan.notes {
            emit_built(
                out,
                notice_event(&NoticeEvent::info(CODE_INIT_PLAN_PARTIAL, note.clone())),
            )?;
        }
    } else if let Some(plan) = plan
        && !summaries_suppressed(invocation)
        && let Err(exit) = check_stdout_write(write!(
            out,
            "{}",
            dx_adopt::render_plan_text(module, &target.apply_command(), plan)
        ))
    {
        return Err(exit);
    }
    Ok(())
}

fn drift_message(
    apply: &str,
    missing: Vec<String>,
    stale: Vec<String>,
    absent: Vec<String>,
    other: Vec<String>,
    invalid_pin: Option<&str>,
    conflicts: &[String],
) -> String {
    let rewrite = dx_adopt::pin_rewrite_hint();
    let mut clauses: Vec<String> = [("missing", missing), ("stale", stale), ("absent", absent)]
        .into_iter()
        .filter(|entry| !entry.1.is_empty())
        .map(|(kind, paths)| format!("{kind} {}", paths.join(", ")))
        .chain(other)
        .collect();
    let has_entries = !clauses.is_empty();
    if let Some(pin) = invalid_pin {
        clauses.push(format!("invalid .dx/pins ({pin:?})"));
    }
    if !conflicts.is_empty() {
        clauses.push(format!(
            "init plan: {} hard conflicts ({})",
            conflicts.len(),
            conflicts.join(", ")
        ));
    }
    let fix = match (has_entries, invalid_pin.is_some()) {
        (true, true) => format!("run `{apply}`, then {rewrite}"),
        (false, true) => rewrite,
        (false, false) => "resolve the conflicts in the init plan above".to_owned(),
        _ => format!("run `{apply}`"),
    };
    format!("init drift: {} ({fix})", clauses.join("; "))
}

fn check_init(
    invocation: &Invocation,
    target: &Target,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let workspace = target.root.as_path();
    let module = target.module.as_str();
    let files = match target.plan() {
        Ok(files) => files,
        Err(error) => return invalid_module_code(invocation, out, err, &error),
    };
    let wiring = init_files::drift(workspace, &files);
    let missing: Vec<String> = prefixed(&target.prefix, wiring.missing).collect();
    let stale: Vec<String> = prefixed(&target.prefix, wiring.stale).collect();
    let absent: Vec<String> = prefixed(&target.prefix, wiring.absent).collect();
    let other: Vec<String> = prefixed(&target.prefix, wiring.other).collect();
    let invalid_pin = match dx_adopt::read_version_pin(workspace) {
        Ok(pin) => Some(pin).filter(|pin| !dx_adopt::pin_is_valid(pin)),
        Err(AdoptError::MissingVersionPin { command: _command }) => None,
        Err(error) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                CODE_INIT_FAILED,
                &from_adopt("", &error),
            );
        }
    };
    let plan = Some(dx_adopt::preflight(
        workspace,
        &dx_adopt::render_consumer_module_setup(),
    ))
    .filter(|plan| plan.applicable);
    let json = invocation.output == OutputMode::Json;
    if json
        && let Err(exit) = emit_built(out, command_started(invocation.command.name(), "default"))
    {
        return exit;
    }
    if let Err(exit) = emit_check_plan(invocation, target, plan.as_ref(), json, out, err) {
        return exit;
    }
    let conflicts: Vec<String> = plan
        .iter()
        .flat_map(|preflight| preflight.hard().map(|file| file.subject.clone()))
        .collect();
    if missing.is_empty()
        && stale.is_empty()
        && other.is_empty()
        && invalid_pin.is_none()
        && conflicts.is_empty()
    {
        let apply = target.apply_command();
        if json {
            if !absent.is_empty() {
                let notice = NoticeEvent::info(CODE_INIT_ABSENT, absent_message(&absent, &apply));
                if let Err(exit) = emit_built(out, notice_event(&notice)) {
                    return exit;
                }
            }
            if let Err(exit) = emit_event(out, &command_finished(0, &FinishedCounts::default())) {
                return exit;
            }
        } else if !absent.is_empty() {
            write_stderr(err, format_args!("{}\n", absent_message(&absent, &apply)));
        } else if !summaries_suppressed(invocation)
            && let Err(exit) = check_stdout_write(writeln!(out, "init current: {module}"))
        {
            return exit;
        }
        return 0;
    }
    if !json
        && invalid_pin.is_none()
        && conflicts.is_empty()
        && stale.is_empty()
        && other.is_empty()
        && !workspace.join("MODULE.bazel").exists()
    {
        if !summaries_suppressed(invocation) {
            let paths: Vec<&String> = missing.iter().chain(&absent).collect();
            let text = render_creation_plan(&target.prefix, &paths, &target.apply_command());
            if let Err(exit) = check_stdout_write(write!(out, "{text}")) {
                return exit;
            }
        }
        return 1;
    }
    let fix_message = drift_message(
        &target.apply_command(),
        missing,
        stale,
        absent,
        other,
        invalid_pin.as_deref(),
        &conflicts,
    );
    operational(invocation, out, err, CODE_INIT_FAILED, &fix_message)
}

#[cfg(test)]
mod tests {

    use super::{dx_on_path, dx_runner, host_runner, license_ids, next_steps, sync_note};
    use crate::adopt::execute_adoption;
    use crate::adopt::test_support::{Truncated, env, invocation, run};
    use alloc::collections::BTreeSet;
    use dx_adopt::licenses;
    use dx_adopt::licenses::LICENSE_EXTENSION_LINE;
    use dx_process::pre_exec_code;
    use dx_process_core::capture;
    use dx_process_core::capture::DEFAULT_TIMEOUT;
    use dx_worktree::setup;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use std::slice;

    fn ids(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn license_ids_cover_given_accepted_and_missing() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-licenses-").unwrap();
        let root = scratch.path();
        fs::write(root.join("main.cc"), "int main() {}\n").expect("cc");
        let vs = "visual-studio-build-tools".to_owned();
        assert_eq!(
            license_ids(slice::from_ref(&vs), root, Some("windows_x86_64")),
            Ok(ids(&[&vs]))
        );
        let err = license_ids(&[], root, Some("windows_x86_64")).expect_err("missing");
        assert!(
            err.contains("cc needs license visual-studio-build-tools")
                && err.contains("--accept-license visual-studio-build-tools"),
            "{err}"
        );
        assert_eq!(license_ids(&[], root, Some("linux_x86_64")), Ok(ids(&[])));
        fs::write(
            root.join("MODULE.bazel"),
            format!(
                "{}\ndx_licenses.accept(ids = [\"{vs}\"])\n",
                LICENSE_EXTENSION_LINE
            ),
        )
        .expect("module");
        assert_eq!(license_ids(&[], root, Some("windows_x86_64")), Ok(ids(&[])));
        assert_eq!(
            license_ids(slice::from_ref(&vs), root, Some("windows_x86_64")),
            Ok(ids(&[]))
        );
    }

    #[test]
    fn accept_license_writes_the_tag_once() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-accept-license-").unwrap();
        let root = scratch.path().to_path_buf();
        let apply = invocation(&["init", "--apply", "--accept-license", "cuda-eula"]);
        let (code, out, err) = run(&apply, &root);
        assert_eq!(code, 0i32, "{out}{err}");
        let module = fs::read_to_string(root.join("MODULE.bazel")).expect("module");
        assert!(
            module.contains(&format!(
                "{}\ndx_licenses.accept(ids = [\"cuda-eula\"], terms_sha256 = {{\"cuda-eula\": \"{}\"}})\n",
                LICENSE_EXTENSION_LINE,
                licenses::terms_sha256("cuda-eula").expect("cuda-eula terms")
            )),
            "{module}"
        );
        assert_eq!(run(&apply, &root).0, 0i32);
        assert_eq!(
            fs::read_to_string(root.join("MODULE.bazel")).expect("module"),
            module
        );
        let (code, _out, err) = run(
            &invocation(&["init", "--accept-license", "cuda-eula"]),
            &root,
        );
        assert_eq!(code, pre_exec_code(), "{err}");
        let (code, _out, err) = run(
            &invocation(&["init", "--apply", "--accept-license", "nope"]),
            &root,
        );
        assert_eq!(code, pre_exec_code(), "{err}");
        assert!(err.contains("unknown license id nope"), "{err}");
    }

    #[test]
    fn init_check_names_missing_hooks_and_agents_block() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-check-wiring-").unwrap();
        let root = scratch.path().to_path_buf();
        let apply = invocation(&["init", "--apply", "--agents=claude"]);
        let check = invocation(&["init"]);
        assert_eq!(run(&apply, &root).0, 0i32);
        assert_eq!(run(&check, &root).0, 0i32);
        fs::write(root.join(".claude/settings.json"), "{}\n").expect("empty");
        let (code, _out, err) = run(&check, &root);
        assert_eq!(code, 1i32);
        assert!(
            err.contains("stale .claude/settings.json (lacks hooks: "),
            "{err}"
        );
        assert_eq!(run(&apply, &root).0, 0i32);
        fs::write(root.join("AGENTS.md"), "# Mine\n").expect("no block");
        let (code, _out, err) = run(&check, &root);
        assert_eq!(code, 1i32);
        assert!(err.contains("stale AGENTS.md"), "{err}");
        assert_eq!(run(&apply, &root).0, 0i32);
        fs::write(root.join("CLAUDE.md"), "# Mine\n").expect("no import");
        let (code, _out, err) = run(&check, &root);
        assert_eq!(code, 1i32);
        assert!(err.contains("stale CLAUDE.md (lacks @AGENTS.md)"), "{err}");
        assert_eq!(run(&apply, &root).0, 0i32);
        let (code, out, _err) = run(&check, &root);
        assert_eq!(code, 0i32, "{out}");
    }

    #[test]
    fn default_apply_writes_no_tool_files_and_check_is_clean() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-no-tools-").unwrap();
        let root = scratch.path().to_path_buf();
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        assert!(root.join("AGENTS.md").exists());
        for path in ["CLAUDE.md", ".claude", ".codex", ".gemini"] {
            assert!(!root.join(path).exists(), "{path}");
        }
        assert_eq!(run(&invocation(&["init"]), &root).0, 0i32);
    }

    #[test]
    fn agents_on_an_existing_repo_adds_only_that_tools_files() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-add-agent-").unwrap();
        let root = scratch.path().to_path_buf();
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        let add = invocation(&["init", "--apply", "--agents=claude,claude"]);
        let (code, out, err) = run(&add, &root);
        assert_eq!(code, 0i32, "{err}");
        let wrote: Vec<&str> = out
            .lines()
            .filter(|line| line.starts_with("wrote "))
            .collect();
        assert_eq!(
            wrote,
            vec!["wrote .claude/settings.json", "wrote CLAUDE.md"],
            "{out}"
        );
        assert!(!root.join(".codex").exists() && !root.join(".gemini").exists());
        let (code, out, _err) = run(&add, &root);
        assert_eq!(code, 0i32);
        assert!(!out.contains("wrote "), "{out}");
    }

    #[test]
    fn a_deleted_tool_file_is_not_drift_and_is_not_recreated() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-deleted-tool-").unwrap();
        let root = scratch.path().to_path_buf();
        let apply = invocation(&["init", "--apply", "--agents=claude"]);
        assert_eq!(run(&apply, &root).0, 0i32);
        fs::remove_file(root.join(".claude/settings.json")).expect("remove");
        assert_eq!(run(&invocation(&["init"]), &root).0, 0i32);
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        assert!(!root.join(".claude/settings.json").exists());
    }

    #[test]
    fn a_deleted_agents_md_is_named_as_absent_and_check_exits_zero() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-absent-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(root.join("README.md"), "# Demo\n").expect("readme");
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        fs::remove_file(root.join("AGENTS.md")).expect("remove");
        let (code, out, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            err.contains("init absent: AGENTS.md (run `dx init --apply` to recreate)"),
            "{err}"
        );
        assert!(!out.contains("init current"), "{out}");
        let (code, out, err) = run(&invocation(&["init", "--output=json"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            events(&out).iter().any(|error| {
                error["event"] == "notice"
                    && error["code"] == "init_absent"
                    && error["message"]
                        .as_str()
                        .is_some_and(|module| module.contains("AGENTS.md"))
            }),
            "{out}"
        );
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        assert!(root.join("AGENTS.md").exists());
        let (code, out, _err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 0i32, "{out}");
        assert!(out.contains("init current"), "{out}");
    }

    #[test]
    fn a_named_agent_with_a_missing_file_is_drift_and_the_hint_keeps_the_flag() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-named-agent-").unwrap();
        let root = scratch.path().to_path_buf();
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        let (code, _out, err) = run(&invocation(&["init", "--agents=codex"]), &root);
        assert_eq!(code, 1i32);
        assert!(err.contains("missing .codex/hooks.json"), "{err}");
        assert!(err.contains("dx init --apply --agents=codex"), "{err}");
    }

    #[test]
    fn init_apply_with_a_vscode_file_writes_nothing() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-vscode-file-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(root.join(".vscode"), "file\n").expect("blocker");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 1i32);
        assert!(out.is_empty(), "{out}");
        assert!(err.contains("init_failed"), "{err}");
        assert!(err.contains(".vscode is not a directory"), "{err}");
        for path in [".dx", "tools", ".claude", "AGENTS.md", "CLAUDE.md"] {
            assert!(!root.join(path).exists(), "{path}");
        }
    }

    #[test]
    fn init_apply_finishes_every_write_when_stdout_closes() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-closed-stdout-").unwrap();
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init", "--apply"]);
        let mut out = Truncated::after_lines(1);
        let mut err = Vec::new();
        let code = execute_adoption(&inv, env(&root, &mut out, &mut err));
        assert_eq!(code, 141i32);
        for path in ["tools/dx", "AGENTS.md"] {
            assert!(root.join(path).exists(), "{path}");
        }
        assert_eq!(run(&invocation(&["init"]), &root).0, 0i32);
    }

    #[test]
    fn a_non_semver_pin_fails_init_before_any_write() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-semver-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join(".dx")).expect("dx");
        fs::write(root.join(".dx/pins"), "v1\n").expect("pin");
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 1i32);
        assert!(err.contains("init_failed"), "{err}");
        assert!(!root.join(".gitignore").exists());
        assert!(!root.join("tools").exists());
    }

    #[test]
    fn init_check_reports_a_stale_launcher() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-check-stale-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, _out, _err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32);
        fs::write(
            root.join("tools/dx"),
            "#!/bin/sh\nset -eu\nDX_PINS=.dx/pins\n",
        )
        .expect("sh launcher");
        fs::write(
            root.join("tools/dx.cmd"),
            "@echo off\r\nsetlocal\r\nset \"DX_PINS=.dx\\pins\"\r\n",
        )
        .expect("cmd launcher");
        let (code, _out, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 1i32);
        assert!(
            err.contains("init drift: stale tools/dx, tools/dx.cmd"),
            "{err}"
        );
        let (code, _out, _err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32);
        let (code, out, _err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 0i32, "{out}");
    }

    #[test]
    fn init_check_reports_an_invalid_pin_as_drift() {
        for bad in ["", "v1"] {
            let scratch = dx_test_scratch::scratch("dx-adopt-init-check-pin-").unwrap();
            let root = scratch.path().to_path_buf();
            let (code, _out, _err) = run(&invocation(&["init", "--apply"]), &root);
            assert_eq!(code, 0i32);
            fs::write(root.join(".dx/pins"), format!("{bad}\n")).expect("pin");
            let (code, _out, err) = run(&invocation(&["init"]), &root);
            assert_eq!(code, 1i32, "{bad:?}");
            assert!(
                err.contains("init drift: ") && err.contains("invalid .dx/pins"),
                "{err}"
            );
            assert!(err.contains("dx init --apply"), "{err}");
            dx_adopt::write_version_pin(&root, dx_adopt::DX_VERSION).expect("fix");
            let (code, out, _err) = run(&invocation(&["init"]), &root);
            assert_eq!(code, 0i32, "{out}");
            assert!(out.contains("init current"), "{out}");
        }
    }

    #[test]
    fn init_check_fails_on_an_unreadable_pin() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-check-pin-dir-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, _out, _err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32);
        fs::remove_file(root.join(".dx/pins")).expect("pin");
        fs::create_dir_all(root.join(".dx/pins")).expect("pin dir");
        let (code, _out, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("init_failed"), "{err}");
        let pins = Path::new(".dx").join("pins");
        assert!(err.contains(&pins.display().to_string()), "{err}");
    }

    #[test]
    fn init_full_applies_every_part() {
        let inv = invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-init-apply-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, _out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(root.join(".dx/pins").exists());
        assert!(root.join(".devcontainer/devcontainer.json").exists());
        assert!(root.join(".claude/settings.json").exists());
        assert!(root.join(".codex/hooks.json").exists());
        assert!(root.join(".gemini/settings.json").exists());
        let agents = fs::read_to_string(root.join("AGENTS.md")).expect("agents");
        assert!(
            agents.contains("tools/dx check --apply --affected"),
            "{agents}"
        );
        assert!(agents.contains("tools/dx test --affected"), "{agents}");
        assert_eq!(
            fs::read_to_string(root.join("CLAUDE.md")).expect("claude"),
            "@AGENTS.md\n"
        );
        let settings: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(root.join(".claude/settings.json")).expect("settings"),
        )
        .expect("json");
        assert_eq!(
            settings["permissions"]["allow"],
            serde_json::json!(setup::allow_rules())
        );
        assert_eq!(
            settings["permissions"]["ask"],
            serde_json::json!(setup::ask_rules())
        );
    }

    #[test]
    fn init_apply_appends_the_import_to_an_existing_claude_md() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-claude-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(root.join("CLAUDE.md"), "# Mine\n").expect("seed");
        let inv = invocation(&["init", "--apply"]);
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(out.contains("wrote CLAUDE.md"), "{out}");
        assert_eq!(
            fs::read_to_string(root.join("CLAUDE.md")).expect("claude"),
            "# Mine\n\n@AGENTS.md\n"
        );
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(!out.contains("CLAUDE.md"), "{out}");
    }

    #[test]
    fn init_apply_merges_hooks_and_allow_rules_into_existing_settings() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-allow-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join(".claude")).expect("dir");
        fs::write(root.join(".claude/settings.json"), "{\"hooks\": {}}\n").expect("seed");
        let (code, out, _err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32);
        assert!(out.contains("wrote .claude/settings.json"), "{out}");
        let text = fs::read_to_string(root.join(".claude/settings.json")).expect("read");
        for rule in setup::allow_rules().into_iter().chain(setup::ask_rules()) {
            assert!(text.contains(&rule), "{rule}: {text}");
        }
    }

    #[test]
    fn init_check_reports_a_bazelignore_without_dx_as_stale() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-bazelignore-stale-").unwrap();
        let root = scratch.path().to_path_buf();
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        let check = invocation(&["init"]);
        assert_eq!(run(&check, &root).0, 0i32);
        fs::write(root.join(".bazelignore"), "node_modules\n").expect("edit");
        let (code, _out, err) = run(&check, &root);
        assert_eq!(code, 1i32);
        assert!(err.contains("stale .bazelignore"), "{err}");
        assert!(err.contains("run `dx init --apply`"), "{err}");
    }

    #[test]
    fn init_notes_an_existing_bazelignore_without_dx() {
        let inv = invocation(&["init", "--apply"]);
        let scratch = dx_test_scratch::scratch("dx-adopt-init-bazelignore-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(root.join(".bazelignore"), "node_modules\n").expect("seed");
        let (code, _out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(
            err.contains(
                "dx: .bazelignore lacks .dx/local; add the dx lines so Bazel skips dx state"
            ),
            "{err}"
        );
        assert_eq!(
            fs::read_to_string(root.join(".bazelignore")).expect("read"),
            "node_modules\n"
        );
        fs::write(root.join(".bazelignore"), "node_modules\n.dx/local\n").expect("seed");
        let (code, _out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(!err.contains("lacks .dx"), "{err}");
        assert_eq!(
            fs::read_to_string(root.join(".bazelignore")).expect("read"),
            "node_modules\n.dx/local\n"
        );
    }

    #[test]
    fn init_notes_a_gitignore_that_hides_dx_config() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-gitignore-config-").unwrap();
        let root = scratch.path().to_path_buf();
        capture::run_checked(capture::git(&root).args(["init", "-q"]), DEFAULT_TIMEOUT)
            .expect("git init");
        fs::write(root.join(".gitignore"), ".dx/\n").expect("seed");
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(
            err.contains(
                ".gitignore hides .dx; ignore /.dx/local/ instead of .dx/ so the generated .dx files are committed"
            ),
            "{err}"
        );
    }

    #[test]
    fn init_apply_adds_the_block_to_a_hand_written_file_and_keeps_the_rest() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-agents-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(root.join("AGENTS.md"), "# Mine\n\nKeep this.\n").expect("seed");
        let inv = invocation(&["init", "--apply"]);
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(out.contains("wrote AGENTS.md"), "{out}");
        let agents = fs::read_to_string(root.join("AGENTS.md")).expect("agents");
        assert!(agents.starts_with("# Mine\n\nKeep this.\n"), "{agents}");
        assert!(
            agents.contains("tools/dx worktree add <branch>"),
            "{agents}"
        );
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(!out.contains("AGENTS.md"), "{out}");
        assert_eq!(
            fs::read_to_string(root.join("AGENTS.md")).expect("agents"),
            agents
        );
    }

    #[test]
    fn init_check_prints_the_plan() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-plan-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, _out, _err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32);
        let module = format!(
            "bazel_dep(name = \"rules_dx\", version = \"{}\")\nbazel_dep(name = \"rules_rust\", version = \"0.60.0\")\n",
            dx_adopt::DX_VERSION
        );
        fs::write(root.join("MODULE.bazel"), &module).expect("module");
        let (code, out, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(out.contains("override conflicts:\n  none"), "{out}");
    }

    fn adopted_root(name: &str, extra: &str) -> PathBuf {
        let root = dx_test_scratch::scratch(name).unwrap().keep();
        let (code, _out, _err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32);
        let module = format!(
            "bazel_dep(name = \"rules_dx\", version = \"{}\")\nbazel_dep(name = \"rules_rust\", version = \"0.60.0\")\n{extra}",
            dx_adopt::DX_VERSION
        );
        fs::write(root.join("MODULE.bazel"), module).expect("module");
        root
    }

    fn events(out: &str) -> Vec<serde_json::Value> {
        out.lines()
            .map(|line| serde_json::from_str(line).expect("ndjson"))
            .collect()
    }

    #[test]
    fn init_check_json_emits_init_plan_events() {
        let root = adopted_root(
            "dx-adopt-init-plan-json-",
            "single_version_override(module_name = \"rules_cc\", version = \"0.1.0\")\n",
        );
        let (code, out, err) = run(&invocation(&["init", "--output=json"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        let all = events(&out);
        let plan: Vec<_> = all
            .iter()
            .filter(|error| error["event"] == "init_plan")
            .collect();
        assert_eq!(plan.len(), 1, "{out}");
        let file = plan[0];
        assert_eq!(file["kind"], "override_conflict");
        assert_eq!(file["subject"], "rules_cc");
        assert_eq!(file["path"], "MODULE.bazel");
        assert_eq!(file["line"], 3i32);
        assert_eq!(file["strength"], "advisory");
        assert!(file["hint"].as_str().is_some_and(|head| !head.is_empty()));
    }

    #[test]
    fn init_check_reports_workspace_as_advisory_and_keeps_the_exit_code() {
        let root = adopted_root("dx-adopt-init-workspace-", "");
        let (before, _, _) = run(&invocation(&["init"]), &root);
        fs::write(root.join("WORKSPACE"), "").expect("workspace");
        let (code, out, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, before, "{out}{err}");
        assert!(
            err.contains(
                "advisory: WORKSPACE is not read by Bazel 9; move its repos to MODULE.bazel"
            ),
            "{err}"
        );
        let (code, out, err) = run(&invocation(&["init", "--output=json"]), &root);
        assert_eq!(code, before, "{out}{err}");
        assert!(
            events(&out).iter().any(
                |error| error["kind"] == "workspace_ignored" && error["strength"] == "advisory"
            ),
            "{out}"
        );
    }

    #[test]
    fn init_check_json_reports_an_override_as_advisory() {
        let root = adopted_root(
            "dx-adopt-init-plan-hard-",
            "single_version_override(module_name = \"rules_rust\", version = \"0.1.0\")\n",
        );
        let (code, out, err) = run(&invocation(&["init", "--output=json"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            events(&out)
                .iter()
                .any(|error| error["event"] == "init_plan" && error["strength"] == "advisory"),
            "{out}"
        );
    }

    #[test]
    fn init_default_checks_without_writing_and_apply_writes() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-check-").unwrap();
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init"]);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 1i32);
        assert!(!err.contains("init_failed"), "{err}");
        assert!(out.starts_with("would create "), "{out}");
        assert!(out.contains("--apply"), "{out}");
        assert!(!root.join(".dx/pins").exists(), "check must not write");
        assert!(!root.join(".devcontainer/devcontainer.json").exists());
        let inv = invocation(&["init", "--apply"]);
        let (code, _out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(root.join(".dx/pins").exists());
        let inv = invocation(&["init"]);
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{out}");
        assert!(out.contains("current"), "{out}");
    }

    #[test]
    fn init_rejects_invalid_dirs_pre_exec_without_writing() {
        for (module, quiet) in ["../evil", "with\nnewline", "/abs", "a/../b", "+++"]
            .into_iter()
            .flat_map(|module| [(module, false), (module, true)])
        {
            let scratch = dx_test_scratch::scratch("dx-adopt-init-reject-").unwrap();
            let root = scratch.path().to_path_buf();
            fs::write(root.join("sentinel"), "stay").expect("sentinel");
            let mut words = vec!["init", module];
            if quiet {
                words.push("--quiet");
            }
            let inv = invocation(&words);
            let (code, _out, err) = run(&inv, &root);
            assert_eq!(code, pre_exec_code(), "{module:?}");
            assert!(
                err.contains("invalid directory for dx init")
                    || err.contains("invalid module name"),
                "{err}"
            );
            let mut entries: Vec<String> = Vec::new();
            for entry in fs::read_dir(&root).expect("read") {
                entries.push(
                    entry
                        .expect("entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            assert_eq!(entries, vec!["sentinel".to_owned()], "{module:?}");
        }
    }

    #[test]
    fn init_dir_creates_a_fresh_workspace_and_rechecks_clean() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-dir-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, out, err) = run(&invocation(&["init", "nested/Demo App"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert!(out.contains("\n    MODULE.bazel\n"), "{out}");
        assert!(out.contains("dx init nested/Demo App --apply"), "{out}");
        assert!(!root.join("nested").exists(), "check must not write");
        let (code, out, err) = run(&invocation(&["init", "--apply", "nested/Demo App"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(
            out.contains("wrote nested/Demo App/MODULE.bazel\n"),
            "{out}"
        );
        assert!(out.contains("wrote nested/Demo App/.dx/pins\n"), "{out}");
        let dir = root.join("nested/Demo App");
        let module = fs::read_to_string(dir.join("MODULE.bazel")).expect("module");
        assert!(module.contains("name = \"demo_app\""), "{module}");
        assert!(dir.join(".bazelversion").is_file());
        assert!(dir.join("tools/dx").is_file());
        assert!(!root.join(".dx").exists(), "the parent stays untouched");
        let (code, out, err) = run(&invocation(&["init", "nested/Demo App"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("init current: demo_app"), "{out}");
    }

    #[test]
    fn init_dir_reapply_keeps_edited_files() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-reapply-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, _out, err) = run(&invocation(&["init", "--apply", "demo"]), &root);
        assert_eq!(code, 0i32, "{err}");
        let module = root.join("demo/MODULE.bazel");
        let source = root.join("demo/notes.txt");
        let edited_module = format!("{}# edited\n", fs::read_to_string(&module).expect("module"));
        fs::write(&module, &edited_module).expect("edit module");
        fs::write(&source, "edited\n").expect("source");
        let (code, _out, err) = run(&invocation(&["init", "--apply", "demo"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(fs::read_to_string(&module).expect("module"), edited_module);
        assert_eq!(fs::read_to_string(&source).expect("source"), "edited\n");
    }

    #[test]
    fn init_retry_after_an_interrupted_fresh_init_writes_bazelversion() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-retry-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(
            root.join("MODULE.bazel"),
            dx_adopt::plan_fresh_files(dx_adopt::DEFAULT_INIT_MODULE)[0]
                .content
                .clone(),
        )
        .expect("module");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("wrote .bazelversion\n"), "{out}");
        assert!(root.join(".bazelversion").is_file());
    }

    #[test]
    fn init_in_a_non_empty_tree_without_a_module_creates_one() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-existing-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("src")).expect("src");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("wrote MODULE.bazel\n"), "{out}");
        assert!(root.join("MODULE.bazel").is_file());
        assert!(!err.contains("existing repo"), "{err}");
    }

    #[test]
    fn init_check_in_an_empty_dir_prints_a_plan_not_a_failure() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-plan-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, out, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert!(!err.contains("init_failed"), "{err}");
        assert!(out.starts_with("would create "), "{out}");
        assert!(out.contains("\n  tools\n    tools/dx\n"), "{out}");
        assert!(out.contains("\n    MODULE.bazel\n"), "{out}");
        assert!(
            out.ends_with("run `dx init --apply` to create them\n"),
            "{out}"
        );
    }

    #[test]
    fn init_apply_ends_with_the_next_steps() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-next-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(out.ends_with(&next_steps(host_runner(), false)), "{out}");
    }

    #[test]
    fn dx_on_path_finds_the_dx_this_host_runs() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-path-").unwrap();
        let empty = scratch.path().join("empty");
        let bin = scratch.path().join("bin");
        fs::create_dir_all(&empty).expect("empty");
        fs::create_dir_all(&bin).expect("bin");
        let path = Some(std::env::join_paths([&empty, &bin]).expect("PATH"));
        assert!(!dx_on_path(None));
        assert!(!dx_on_path(path.clone()));
        let dx = bin.join(if cfg!(windows) { "dx.exe" } else { "dx" });
        fs::write(&dx, "").expect("dx");
        assert!(dx_on_path(path));
    }

    #[test]
    fn next_steps_use_the_launcher_unless_dx_is_on_path() {
        assert_eq!(dx_runner(false), "tools/dx");
        assert_eq!(dx_runner(true), "dx");
        assert_eq!(
            next_steps("tools/dx", false),
            "next: add your code, then run `tools/dx generate --apply` and `tools/dx build //...`\n"
        );
        assert_eq!(
            next_steps("tools/dx", true),
            "next: run `tools/dx build //...`\n"
        );
    }

    #[test]
    fn github_settings_notes_only_for_github_workflows() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-github-notes-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, out, err) = run(&invocation(&["init", "--apply", "--ci=github"]), &root);
        assert_eq!(code, 0i32, "{err}");
        let text = format!("{out}{err}");
        for needle in [
            "dx-ci (aggregate)",
            "DX_REMOTE_CACHE",
            "BUILDBUDDY_API_KEY",
            "create and approve pull requests",
            "DX_UPDATE_APP_ID",
        ] {
            assert!(text.contains(needle), "{needle}: {text}");
        }
        let scratch = dx_test_scratch::scratch("dx-adopt-init-no-github-notes-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, out, err) = run(&invocation(&["init", "--apply", "--ci=gitlab"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(!format!("{out}{err}").contains("dx-ci (aggregate)"));
    }

    #[test]
    fn sync_note_names_the_envrc_lines_when_the_file_was_refused() {
        let note = sync_note("tools/dx", true);
        assert!(note.contains("PATH_add .dx/local/bin"), "{note}");
        assert!(note.contains("watch_file .dx/local/current"), "{note}");
        assert!(!sync_note("tools/dx", false).contains("PATH_add"));
    }

    #[test]
    fn init_writes_the_module_into_a_repo_with_only_readme_license_and_gitignore() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-repo-files-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(root.join("README.md"), "mine\n").expect("readme");
        fs::write(root.join("LICENSE"), "license\n").expect("license");
        fs::write(root.join(".gitignore"), "target/\n").expect("ignore");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("wrote MODULE.bazel\n"), "{out}");
        assert!(root.join("MODULE.bazel").is_file());
        assert!(root.join(".bazelversion").is_file());
        assert!(!err.contains("treating this as an existing repo"), "{err}");
    }

    #[test]
    fn init_apply_writes_every_file_and_check_follows_them() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-full-").unwrap();
        let root = scratch.path().to_path_buf();
        let (code, _out, err) = run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            &root,
        );
        assert_eq!(code, 0i32, "{err}");
        for path in [
            ".dx/pins",
            ".gitignore",
            ".bazelignore",
            "tools/dx",
            ".envrc",
            ".devcontainer/devcontainer.json",
            ".vscode/settings.json",
            ".github/workflows/ci.yml",
            ".claude/settings.json",
            "AGENTS.md",
            "CLAUDE.md",
        ] {
            assert!(root.join(path).exists(), "{path}");
        }
        let check = invocation(&["init"]);
        assert_eq!(run(&check, &root).0, 0i32);
        for path in [
            ".envrc",
            ".devcontainer/devcontainer.json",
            ".vscode/settings.json",
            ".github/workflows/ci.yml",
            "AGENTS.md",
            "CLAUDE.md",
        ] {
            fs::remove_file(root.join(path)).expect("remove");
            let (code, out, err) = run(&check, &root);
            assert_eq!(code, 0i32, "{path}: {out}{err}");
        }
        for path in [
            ".dx/pins",
            ".gitignore",
            ".bazelignore",
            "tools/dx",
            "tools/dx.cmd",
        ] {
            let saved = fs::read(root.join(path)).expect("read");
            fs::remove_file(root.join(path)).expect("remove");
            let (code, _out, err) = run(&check, &root);
            assert_eq!(code, 1i32, "{path}");
            assert!(
                err.contains(&format!("missing {path}")) || err.contains(path),
                "{path}: {err}"
            );
            fs::write(root.join(path), saved).expect("restore");
        }
    }

    fn tree(root: &Path) -> Vec<(String, Vec<u8>)> {
        let mut files = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(dir).expect("dir").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    let name = path.strip_prefix(root).expect("under root");
                    files.push((
                        name.to_string_lossy().into_owned(),
                        fs::read(&path).expect("read"),
                    ));
                }
            }
        }
        files.sort();
        files
    }

    #[test]
    fn a_second_apply_leaves_the_tree_byte_identical() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-twice-").unwrap();
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init", "--apply"]);
        assert_eq!(run(&inv, &root).0, 0i32);
        let before = tree(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(!out.contains("wrote "), "{out}");
        assert_eq!(tree(&root), before);
    }

    #[test]
    fn fresh_init_dir_writes_bazelrc_imports_only_and_a_second_apply_changes_nothing() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-dir-twice-").unwrap();
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init", "--apply", "demo"]);
        assert_eq!(run(&inv, &root).0, 0i32);
        let rc = fs::read_to_string(root.join("demo/.bazelrc")).expect("bazelrc");
        assert!(
            rc.lines()
                .any(|line| line == "try-import %workspace%/.dx/bazelrc"),
            "{rc}"
        );
        assert!(!rc.contains("--registry"), "{rc}");
        let before = tree(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(!out.contains("wrote "), "{out}");
        assert_eq!(tree(&root), before);
    }

    #[test]
    fn apply_rewrites_a_stale_ci_pin_and_editor_key_in_place() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-stale-pin-").unwrap();
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init", "--apply"]);
        assert_eq!(run(&inv, &root).0, 0i32);
        let ci = root.join(".github/workflows/ci.yml");
        let fresh = fs::read_to_string(&ci).expect("read");
        let stale = fresh.replace(dx_adopt::CONSUMER_WORKFLOW_PIN, "0.0.1");
        fs::write(&ci, &stale).expect("stale");
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("wrote .github/workflows/ci.yml"), "{out}");
        assert_eq!(fs::read_to_string(&ci).expect("read"), fresh);
    }
}
