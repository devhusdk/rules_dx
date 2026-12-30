pub(crate) mod questions;

use dx_error::stdio::counted;
use std::io::Write;

use dx_error::notice::NoticeCode;
use dx_exec_core::common::{
    check_stdout_write, emit_built, emit_event, emit_started, refusal, report_dx_error,
};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, PlanFindingEvent, command_finished, command_started,
    init_plan_event, notice_event, write_next_step, write_stderr,
};
use dx_plan::args::{Agent, Invocation};

use dx_error::ErrorKind;

use super::import;
use super::init_files;
use super::init_files::InitFile;
use super::init_files::Mode;
use super::pinned_lock::{put_back, refresh_with_pinned_bazel};
use super::wiring;
use super::{AdoptEnv, from_adopt, summaries_suppressed};
use crate::release_override::{self, Releases};
use alloc::collections::BTreeMap;
use alloc::collections::BTreeSet;
use dx_adopt::AdoptError;
use dx_adopt::Applied;
use dx_adopt::ModuleEdit;
use dx_adopt::NeededLicense;
use dx_adopt::SourceTree;
use dx_adopt::scaffold::Deployments;
use dx_adopt::user_patches;
use dx_adopt::user_patches::{Module, UserPatches};
use dx_atomic_fs::path_io::{read_if_exists, read_to_string_if_exists};
use dx_error::code::ErrorCode;
use dx_error::docs_url;
use dx_error::{DxError, Location};
use dx_exec_core::failure::{Failure, report_failure};
use dx_generate::GITLAB_CI;
use dx_module_bazel::{MODULE_BAZEL, ModuleFile, rules_dx_repo};
use dx_plan::args::Ci;
use dx_process::operational_code;
use dx_process::root_lock::ROOT_LOCK;
use dx_process_core::shell::{shell_note, word_for, workspace_flag};
use std::fs;
use std::path::Path;
use std::path::PathBuf;

const BAZEL_PIN: &str = ".bazelversion";

const DX_RUNNER: &str = "dx";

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
    // Why: an existing MODULE.bazel keeps its own name; self.module only names a new one.
    fn shown_module(&self) -> String {
        self.declared_module()
            .unwrap_or_else(|| self.module.clone())
    }

    fn declared_module(&self) -> Option<String> {
        let text = fs::read_to_string(self.root.join("MODULE.bazel")).ok()?;
        let file = ModuleFile::parse(&text).ok()?;
        file.calls_named("module")
            .find_map(|call| call.str("name").map(str::to_owned))
    }

    fn apply_command(&self) -> String {
        self.apply_command_for(cfg!(windows))
    }

    fn apply_command_for(&self, windows: bool) -> String {
        let mut command = "dx init".to_owned();
        if !self.dir.is_empty() {
            command.push(' ');
            if self.dir.starts_with('-') {
                command.push_str("./");
            }
            command.push_str(&word_for(&self.dir, windows));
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

    fn full_command(&self, invocation: &Invocation, windows: bool) -> String {
        let mut command = self.apply_command_for(windows);
        for id in &invocation.accept_license {
            command.push_str(" --accept-license=");
            command.push_str(id);
        }
        if invocation.no_generate {
            command.push_str(" --no-generate");
        }
        if let Some(ref workspace) = invocation.workspace {
            command.push(' ');
            command.push_str(&workspace_flag(workspace, windows));
        }
        command
    }

    fn same_command(&self, invocation: &Invocation, windows: bool) -> String {
        let workspace = invocation.workspace.as_deref().unwrap_or_default();
        let shell = shell_note(&[workspace, &self.dir], windows);
        format!(
            "The same without questions{shell}:\n  {}\n",
            self.full_command(invocation, windows)
        )
    }

    fn plan(&self) -> Result<Vec<InitFile>, AdoptError> {
        init_files::plan_for(
            &self.root,
            &self.module,
            self.blocker.is_none() || !self.root.join("MODULE.bazel").exists(),
            &self.agents,
            self.ci,
            Deployments::InBuildFiles,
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
        if is_home(&root, dx_process::home_dir().as_deref()) {
            return Err(AdoptError::InitHomeDir);
        }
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

fn is_home(root: &Path, home: Option<&Path>) -> bool {
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    home.is_some_and(|home| real(root) == real(home))
}

fn invalid_module_code(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    failure: &DxError,
) -> i32 {
    if failure.kind() == ErrorKind::Usage {
        return refusal(invocation.output, out, err, failure.message());
    }
    report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, failure)
}

const fn ci_name(ci: Ci) -> &'static str {
    match ci {
        Ci::Github => "github",
        Ci::Gitlab => "gitlab",
        Ci::None => "none",
    }
}

struct Licenses {
    missing: Vec<NeededLicense>,
    new: BTreeSet<String>,
}

fn lacks_rules_dx(root: &Path) -> Result<bool, AdoptError> {
    Ok(root.join(MODULE_BAZEL).exists() && !dx_adopt::module_deps(root)?.contains("rules_dx"))
}

fn licenses(given: &[String], root: &Path, platform: Option<&str>) -> Result<Licenses, DxError> {
    let place = Location::new("MODULE.bazel");
    let module = dx_module_bazel::read_module(&root.join("MODULE.bazel"))
        .map_err(|error| DxError::failure(error.to_string()).with_location(Some(place.clone())))?;
    let parsed = ModuleFile::parse(&module).map_err(|error| {
        DxError::failure(format!("MODULE.bazel: {error}"))
            .with_location(Some(place.with_line(error.line())))
    })?;
    let repo = rules_dx_repo(root)?;
    let accepted = dx_adopt::accepted_license_ids(&parsed, &repo);
    if lacks_rules_dx(root).map_err(|error| from_adopt("", &error))? {
        return Ok(Licenses {
            missing: Vec::new(),
            new: BTreeSet::new(),
        });
    }
    let given_ids: BTreeSet<String> = given.iter().cloned().collect();
    let missing = platform
        .map(|platform| dx_adopt::needed_licenses(&SourceTree::changing(root), platform))
        .transpose()
        .map_err(|error| from_adopt("", &AdoptError::path_io(root, &error)))?
        .unwrap_or_default()
        .into_iter()
        .filter(|needed| !given_ids.contains(&needed.id) && !accepted.contains(&needed.id))
        .collect();
    Ok(Licenses {
        missing,
        new: given_ids.difference(&accepted).cloned().collect(),
    })
}

fn license_ids(
    given: &[String],
    root: &Path,
    platform: Option<&str>,
) -> Result<BTreeSet<String>, DxError> {
    let Licenses { missing, new } = licenses(given, root, platform)?;
    if missing.is_empty() {
        return Ok(new);
    }
    let clauses: Vec<String> = missing
        .iter()
        .map(|needed| {
            let id = &needed.id;
            let why = if needed.tools {
                format!(
                    "every Windows workspace needs license {id}, because rules_dx's check tools are built with MSVC"
                )
            } else {
                format!("{} needs license {id}", needed.language)
            };
            format!("{why}; accept it with --accept-license {id}")
        })
        .collect();
    Err(DxError::failure(clauses.join("; ")))
}

fn with_licenses(root: &Path, text: String, ids: &BTreeSet<String>) -> Result<String, AdoptError> {
    if ids.is_empty() {
        return Ok(text);
    }
    let parsed = ModuleFile::parse(&text).map_err(|error| AdoptError::ModulePin {
        detail: DxError::failure(error.to_string())
            .with_location(Some(Location::new(MODULE_BAZEL).with_line(error.line()))),
        path: MODULE_BAZEL.to_owned(),
    })?;
    let repo = rules_dx_repo(root).map_err(|detail| AdoptError::LoadModuleFile { detail })?;
    let accept = dx_adopt::render_license_accept(&parsed, &repo, ids);
    let gap = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    Ok(format!("{text}{gap}{accept}"))
}

fn above_rules_cc(text: &str) -> Result<Option<String>, AdoptError> {
    ModuleFile::parse(text)
        .and_then(|module| module.move_bazel_dep_above("rules_dx", "rules_cc"))
        .map_err(|error| AdoptError::ModulePin {
            detail: DxError::failure(error.to_string())
                .with_location(Some(Location::new(MODULE_BAZEL))),
            path: MODULE_BAZEL.to_owned(),
        })
}

fn plan_module(
    root: &Path,
    prefix: &str,
    files: &[InitFile],
    licenses: &BTreeSet<String>,
    patches: Option<&[Module]>,
    releases: Releases<'_>,
) -> Result<UserPatches, AdoptError> {
    let on_disk = read_to_string_if_exists(&root.join(MODULE_BAZEL))
        .map_err(|error| AdoptError::path_io(root, &error))?;
    let planned = || files.iter().find(|file| file.path == MODULE_BAZEL);
    let Some(old) = on_disk.or_else(|| planned().map(|file| file.content.clone())) else {
        return Ok(UserPatches::default());
    };
    let mut plan = UserPatches::default();
    let mut text = old.clone();
    if root.is_dir() {
        let tree = SourceTree::changing(root);
        let hubs = dx_adopt::plan_lock_hubs_for_init(&tree, text.clone())?;
        plan.notes.extend(prefixed(prefix, hubs.notes));
        plan.notes.extend(prefixed(prefix, hubs.unread));
        if let Some(edit) = hubs.edit {
            text = edit.new;
        }
    }
    if let Some(moved) = above_rules_cc(&text)? {
        plan.notes.push(format!(
            "{prefix}{MODULE_BAZEL}: rules_dx goes above rules_cc, so rules_cc does not pick the compiler of this computer"
        ));
        text = moved;
    }
    text = with_licenses(root, text, licenses)?;
    if lacks_rules_dx(root)? {
        plan.notes.push(format!(
            "{prefix}{MODULE_BAZEL}: it has no bazel_dep for rules_dx, so Bazel cannot load .dx/bazelrc; add bazel_dep(name = \"rules_dx\", version = \"{}\"), then run `dx init --apply` again",
            dx_adopt::DX_VERSION
        ));
    }
    if let Some(modules) = patches {
        let gitlab =
            root.join(GITLAB_CI).exists() || files.iter().any(|file| file.path == GITLAB_CI);
        let vendored = user_patches::plan_over(root, text.clone(), modules, gitlab)?;
        for edit in vendored.edits {
            if edit.path == MODULE_BAZEL {
                text = edit.new;
            } else {
                plan.edits.push(edit);
            }
        }
        plan.notes.extend(vendored.notes);
        plan.removals = vendored.removals;
    }
    let release =
        release_override::plan(root, &text, releases).map_err(|detail| AdoptError::ModulePin {
            detail: detail.with_location(Some(Location::new(MODULE_BAZEL))),
            path: MODULE_BAZEL.to_owned(),
        })?;
    match release {
        release_override::Plan::Keep => {}
        release_override::Plan::Add(added) => text = added,
        release_override::Plan::Unpublished(url) => plan.notes.push(format!(
            "{prefix}{MODULE_BAZEL}: no archive_override for rules_dx, because {url} does not exist; the Bazel Central Registry does not have rules_dx, so add a registry or an override that does"
        )),
    }
    if text != old {
        plan.edits.push(ModuleEdit {
            new: text,
            old,
            path: MODULE_BAZEL.to_owned(),
        });
    }
    Ok(plan)
}

fn prefixed(prefix: &str, paths: Vec<String>) -> impl Iterator<Item = String> + '_ {
    paths.into_iter().map(move |path| format!("{prefix}{path}"))
}

fn validate_init_args(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Option<i32> {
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

fn collect_init_notes(root: &Path) -> Vec<String> {
    dx_adopt::preflight(root)
        .findings
        .iter()
        .map(|finding| format!("{} ({}:{})", finding.hint, finding.file, finding.line))
        .collect()
}

fn guessed_branch_note(target: &Target, planned: &[InitFile]) -> Option<String> {
    let caller = planned
        .iter()
        .find(|file| file.path == ".github/workflows/ci.yml")?;
    if target.root.join(&caller.path).exists() {
        return None;
    }
    let branch = dx_adopt::guessed_branch(&target.root)?;
    Some(format!(
        "{}{} runs on a push to `{branch}`, which is a guess; if your default branch differs, change `push.branches` in it",
        target.prefix, caller.path
    ))
}

fn placed_under(prefix: &str, error: DxError) -> DxError {
    let place = error.location().map(|place| place.clone().under(prefix));
    error.with_location(place)
}

fn license_failure(
    invocation: &Invocation,
    target: &Target,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &DxError,
) -> i32 {
    let worded = error.reworded(format!("dx init: {}", error.message()));
    report_dx_error(
        invocation.output,
        out,
        err,
        ErrorCode::InitFailed,
        &placed_under(&target.prefix, worded),
    )
}

fn locked_pin(root: &Path) -> Result<Option<Vec<u8>>, AdoptError> {
    if !root.join(ROOT_LOCK).exists() {
        return Ok(None);
    }
    read_if_exists(&root.join(BAZEL_PIN)).map_err(|error| AdoptError::path_io(root, &error))
}

#[derive(Debug, Default)]
pub struct NextSteps {
    steps: Vec<String>,
    last: Option<String>,
}

impl NextSteps {
    #[inline]
    pub fn write(&self, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), i32> {
        for step in &self.steps {
            write_next_step(err, step);
        }
        match self.last.as_deref() {
            Some(next) => check_stdout_write(writeln!(out, "next: {next}")),
            None => Ok(()),
        }
    }
}

pub(crate) fn execute_init(
    invocation: &Invocation,
    env: AdoptEnv<'_>,
    patches: &[Module],
    held: Option<&mut NextSteps>,
) -> i32 {
    let releases = Releases::of(&env);
    let AdoptEnv {
        host,
        workspace,
        runner,
        query_runner,
        out,
        err,
        ..
    } = env;
    let target = match Target::resolve(invocation, workspace) {
        Ok(target) => target,
        Err(error) => {
            return invalid_module_code(invocation, out, err, &from_adopt("", &error));
        }
    };
    let root = target.root.as_path();
    if let Some(code) = validate_init_args(invocation, out, err) {
        return code;
    }
    if !invocation.applies() {
        return check_init(invocation, &target, out, err);
    }
    let licenses = match license_ids(&invocation.accept_license, root, host) {
        Ok(ids) => ids,
        Err(error) => {
            return license_failure(invocation, &target, out, err, &error);
        }
    };
    let planned = match target.plan() {
        Ok(files) => files,
        Err(error) => {
            let failure = from_adopt(&target.prefix, &error);
            return invalid_module_code(invocation, out, err, &failure);
        }
    };
    if let Err(error) = init_files::preflight(root, &target.prefix, &planned) {
        return report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, &error);
    }
    let scripts = match unmoved_scripts(&target) {
        Ok(step) => step,
        Err(error) => {
            return report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, &error);
        }
    };
    let mut notes = collect_init_notes(root);
    let mut applied = Applied::default();
    let old_pin = match locked_pin(root) {
        Ok(pin) => pin,
        Err(error) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::InitFailed,
                &from_adopt(&target.prefix, &error),
            );
        }
    };
    let builds_before_generate =
        import::planned(root, &target.prefix, &import::Adapters::shipped()).and_then(|imports| {
            import::reads_the_module_graph(root)
                .map(|reads| invocation.no_generate || !imports.is_empty() || reads)
                .map_err(|error| from_adopt(&target.prefix, &error))
        });
    let builds_before_generate = match builds_before_generate {
        Ok(builds) => builds,
        Err(error) => {
            return report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, &error);
        }
    };
    let module = match plan_module(
        root,
        &target.prefix,
        &planned,
        &licenses,
        builds_before_generate.then_some(patches),
        releases,
    ) {
        Ok(module) => module,
        Err(error) => {
            let failure = from_adopt(&target.prefix, &error);
            return report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, &failure);
        }
    };
    let existing = existing_files(&target, &planned, &module);
    notes.extend(guessed_branch_note(&target, &planned));
    let json = invocation.output == OutputMode::Json;
    if json && let Err(exit) = emit_started(invocation, out) {
        return exit;
    }
    let mut result = init_files::apply(
        root,
        &target.prefix,
        &planned,
        Mode::Create(&module),
        &mut applied,
        &mut notes,
    );
    if let Some(old) = old_pin.filter(|old| locked_pin(root).ok().flatten().as_ref() != Some(old)) {
        let mut refreshed = Vec::new();
        result = result
            .and_then(|()| {
                refresh_with_pinned_bazel(invocation, root, runner, query_runner, &mut refreshed)
                    .map(drop)
                    .map_err(|error| placed_under(&target.prefix, error))
            })
            .map_err(|error| put_back(root, BAZEL_PIN, &old, None, &error));
        let written = |rel: &str| format!("{}{rel}", target.prefix);
        applied
            .wrote
            .extend(refreshed.iter().map(|rel| written(rel)));
        if result.is_err() {
            applied.wrote.retain(|rel| *rel != written(BAZEL_PIN));
        }
    }
    if !invocation.no_generate {
        result = result.and_then(|()| {
            dx_lock_seed::write(root).map_err(|error| {
                let error = AdoptError::WriteFile {
                    detail: error.to_string(),
                    path: ROOT_LOCK.to_owned(),
                };
                from_adopt(&target.prefix, &error)
            })
        });
    }
    let mut steps = Vec::new();
    if result.is_ok() {
        let envrc = applied
            .refused
            .contains(&format!("{}.envrc", target.prefix))
            .then(|| fs::read_to_string(target.root.join(".envrc")));
        steps.push(sync_step(DX_RUNNER, envrc));
        steps.extend(github_steps(&planned));
        steps.extend(scripts);
    }
    let next = next_steps(DX_RUNNER, target.blocker.is_some());
    if json {
        if result.is_ok() {
            steps.push(next);
        }
        return wiring::emit(
            &wiring::Written {
                applied: &applied,
                existing: &existing,
                notes: &notes,
                steps: &steps,
            },
            result,
            ErrorCode::InitFailed,
            out,
            err,
        );
    }
    let code = wiring::report(
        invocation,
        &applied,
        &notes,
        result,
        ErrorCode::InitFailed,
        out,
        err,
    );
    let pending = NextSteps {
        steps,
        last: (code == 0i32 && !summaries_suppressed(invocation)).then_some(next),
    };
    match held {
        Some(held) => *held = pending,
        None => {
            if let Err(exit) = pending.write(out, err) {
                return exit;
            }
        }
    }
    code
}

fn existing_files(target: &Target, planned: &[InitFile], module: &UserPatches) -> BTreeSet<String> {
    planned
        .iter()
        .map(|file| file.path.as_str())
        .chain(module.edits.iter().map(|edit| edit.path.as_str()))
        .chain([ROOT_LOCK])
        .filter(|path| target.root.join(path).exists())
        .map(|path| format!("{}{path}", target.prefix))
        .collect()
}

fn sync_step(runner: &str, kept_envrc: Option<std::io::Result<String>>) -> String {
    let plain = || format!("run `{runner} sync` to fill .cache/dx, then `direnv allow`");
    let wanted = ["PATH_add .cache/dx/bin", "watch_file .cache/dx/current"];
    let (why, missing) = match kept_envrc {
        None => return plain(),
        Some(Err(error)) => (format!("cannot read .envrc ({error})"), wanted.to_vec()),
        Some(Ok(text)) => (
            ".envrc already exists".to_owned(),
            wanted
                .into_iter()
                .filter(|line| !text.lines().any(|held| held.trim() == *line))
                .collect(),
        ),
    };
    if missing.is_empty() {
        return plain();
    }
    format!(
        "run `{runner} sync` to fill .cache/dx; {why}, so add these lines to it, then `direnv allow`: {}",
        missing.join(" and ")
    )
}

fn github_steps(planned: &[InitFile]) -> Vec<String> {
    if planned
        .iter()
        .any(|file| file.path.eq_ignore_ascii_case(".github/workflows/ci.yml"))
    {
        dx_adopt::GITHUB_SETTINGS_STEPS
            .iter()
            .map(|line| (*line).to_owned())
            .collect()
    } else {
        Vec::new()
    }
}

fn unmoved_scripts(target: &Target) -> Result<Option<String>, DxError> {
    if target.root.join("MODULE.bazel").exists() || !target.root.exists() {
        return Ok(None);
    }
    let found = dx_adopt::build_scripts(&SourceTree::settled(&target.root))
        .map_err(|error| from_adopt(&target.prefix, &AdoptError::path_io(&target.root, &error)))?;
    let scripts: Vec<String> = prefixed(&target.prefix, found).collect();
    Ok((!scripts.is_empty()).then(|| {
        format!(
            "dx leaves {} unchanged; to move the commands to dx, see {}",
            scripts.join(", "),
            docs_url!("adopting-without-bazel")
        )
    }))
}

fn next_steps(runner: &str, adopting: bool) -> String {
    if adopting {
        format!(
            "run `{runner} check --apply` to format and fix your files, then `{runner} build //...`"
        )
    } else {
        format!(
            "add your code, then run `{runner} check --apply` to write its BUILD files and format it, and `{runner} build //...`"
        )
    }
}

fn grouped(prefix: &str, paths: &[&String]) -> String {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for path in paths {
        let relative = path.strip_prefix(prefix).unwrap_or(path);
        let group = relative.split_once('/').map_or("(root)", |(top, _)| top);
        groups.entry(group).or_default().push(relative);
    }
    let mut text = String::new();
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
    text
}

fn render_creation_plan(prefix: &str, paths: &[&String], apply: &str) -> String {
    format!(
        "would create {}:\n{}run `{apply}` to create them\n",
        counted(paths.len(), "file", "files"),
        grouped(prefix, paths)
    )
}

fn absent_message(absent: &[String], apply: &str) -> String {
    format!(
        "init absent: {} (run `{apply}` to recreate)",
        absent.join(", ")
    )
}

fn emit_import_plan(
    invocation: &Invocation,
    target: &Target,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let planned = import::planned(&target.root, &target.prefix, &import::Adapters::shipped())
        .map_err(|error| {
            report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, &error)
        })?;
    for line in planned {
        if invocation.output == OutputMode::Json {
            emit_built(
                out,
                notice_event(&NoticeEvent::info(NoticeCode::InitImport, line)),
            )?;
        } else if !summaries_suppressed(invocation) {
            check_stdout_write(writeln!(out, "{line}"))?;
        }
    }
    Ok(())
}

fn emit_unmoved_scripts(
    invocation: &Invocation,
    target: &Target,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let Some(step) = unmoved_scripts(target).map_err(|error| {
        report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, &error)
    })?
    else {
        return Ok(());
    };
    if invocation.output == OutputMode::Json {
        emit_built(
            out,
            notice_event(&NoticeEvent::info(NoticeCode::InitNextStep, step)),
        )
    } else if summaries_suppressed(invocation) {
        Ok(())
    } else {
        check_stdout_write(writeln!(out, "{step}"))
    }
}

fn emit_check_plan(
    invocation: &Invocation,
    target: &Target,
    plan: Option<&dx_adopt::Preflight>,
    json: bool,
    current: bool,
    out: &mut dyn Write,
) -> Result<(), i32> {
    if let (Some(plan), true) = (plan, json) {
        for file_value in &plan.findings {
            let event = init_plan_event(&PlanFindingEvent {
                after: file_value.after.clone(),
                before: file_value.before.clone(),
                file: file_value.file.clone(),
                hint: file_value.hint.clone(),
                kind: file_value.kind.id().to_owned(),
                line: file_value.line,
                subject: file_value.subject.clone(),
            });
            emit_built(out, event)?;
        }
        for note in &plan.notes {
            emit_built(
                out,
                notice_event(&NoticeEvent::info(
                    NoticeCode::InitPlanPartial,
                    note.clone(),
                )),
            )?;
        }
    } else if let Some(plan) = plan
        && !summaries_suppressed(invocation)
        && !(current && plan.findings.is_empty() && plan.notes.is_empty())
    {
        let apply = (!current).then(|| target.apply_command());
        check_stdout_write(write!(
            out,
            "{}",
            dx_adopt::render_plan_text(&target.shown_module(), apply.as_deref(), plan)
        ))?;
    }
    Ok(())
}

fn fail(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    message: &str,
    next: String,
) -> i32 {
    let failure = Failure::new(ErrorCode::InitFailed, message, operational_code()).with_next(next);
    report_failure(invocation.output, out, err, &failure)
}

fn drift_message(
    apply: &str,
    missing: Vec<String>,
    stale: Vec<String>,
    absent: Vec<String>,
    other: Vec<String>,
    invalid_pin: Option<&str>,
) -> (String, String) {
    let rewrite = dx_adopt::pin_rewrite_hint();
    let mut clauses: Vec<String> = [("missing", missing), ("stale", stale), ("absent", absent)]
        .into_iter()
        .filter(|entry| !entry.1.is_empty())
        .map(|(kind, paths)| format!("{kind} {}", paths.join(", ")))
        .chain(other)
        .collect();
    let has_entries = !clauses.is_empty();
    if let Some(pin) = invalid_pin {
        clauses.push(format!(
            "invalid rules_dx version in MODULE.bazel ({pin:?})"
        ));
    }
    let next = match (has_entries, invalid_pin.is_some()) {
        (true, true) => format!("run `{apply}`, then `{rewrite}`."),
        (false, true) => format!("run `{rewrite}`."),
        (_, false) => format!("run `{apply}`."),
    };
    (format!("init drift: {}", clauses.join("; ")), next)
}

fn check_init(
    invocation: &Invocation,
    target: &Target,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let workspace = target.root.as_path();
    let files = match target.plan() {
        Ok(files) => files,
        Err(error) => {
            let failure = from_adopt(&target.prefix, &error);
            return invalid_module_code(invocation, out, err, &failure);
        }
    };
    let wiring = init_files::drift(workspace, &target.prefix, &files);
    let wired = wiring.settled();
    let missing: Vec<String> = prefixed(&target.prefix, wiring.missing).collect();
    let stale: Vec<String> = prefixed(&target.prefix, wiring.stale).collect();
    let absent: Vec<String> = prefixed(&target.prefix, wiring.absent).collect();
    let other = wiring.other;
    let invalid_pin = match dx_adopt::read_version_pin(workspace) {
        Ok(pin) => Some(pin).filter(|pin| !dx_adopt::pin_is_valid(pin)),
        Err(AdoptError::MissingVersionPin { command: _command }) => None,
        Err(error) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::InitFailed,
                &from_adopt(&target.prefix, &error),
            );
        }
    };
    let plan = Some(dx_adopt::preflight(workspace)).filter(|plan| plan.applicable);
    let json = invocation.output == OutputMode::Json;
    if json
        && let Err(exit) = emit_built(out, command_started(invocation.command.name(), "default"))
    {
        return exit;
    }
    if !invocation.no_generate
        && let Err(exit) = emit_import_plan(invocation, target, out, err)
    {
        return exit;
    }
    if let Err(exit) = emit_unmoved_scripts(invocation, target, out, err) {
        return exit;
    }
    let settled = wired && invalid_pin.is_none();
    let current = settled && absent.is_empty();
    if let Err(exit) = emit_check_plan(invocation, target, plan.as_ref(), json, current, out) {
        return exit;
    }
    if settled {
        let apply = target.apply_command();
        if json {
            if !absent.is_empty() {
                let notice =
                    NoticeEvent::info(NoticeCode::InitAbsent, absent_message(&absent, &apply));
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
            && let Err(exit) =
                check_stdout_write(writeln!(out, "init current: {}", target.shown_module()))
        {
            return exit;
        }
        return 0;
    }
    if !json
        && invalid_pin.is_none()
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
    let (message, next) = drift_message(
        &target.apply_command(),
        missing,
        stale,
        absent,
        other,
        invalid_pin.as_deref(),
    );
    fail(invocation, out, err, &message, next)
}

#[cfg(test)]
mod tests {

    use super::{
        BAZEL_PIN, DX_RUNNER, Target, is_home, license_ids, locked_pin, next_steps, placed_under,
        plan_module,
    };
    use crate::agents;
    use crate::pinned_lock::refresh_with_pinned_bazel;
    use crate::test_support::{
        APPLIED_LOCK, Bazels, STALE_BAZEL, Truncated, adopt, env, event_kinds, events_of_kind,
        invocation, json_events, run, run_bazels, run_shipped,
    };
    use crate::{AdoptEnv, execute_adoption};
    use alloc::collections::BTreeSet;
    use dx_adopt::SourceTree;
    use dx_adopt::licenses;
    use dx_adopt::licenses::license_extension_line;
    use dx_error::{DxError, ErrorKind, Location};
    use dx_module_deps::RULES_DX_DEPS;
    use dx_process::pre_exec_code;
    use dx_process::root_lock::ROOT_LOCK;
    use dx_process_core::shell::word_for;
    use dx_testing::cli::next_steps as next_lines;
    use dx_testing::cli::{dx_notes, pasted_words, stderr_diagnostics};
    use dx_worktree::setup;
    use std::fs;
    use std::path::Path;
    use std::slice;

    fn wrote(out: &str) -> Vec<&str> {
        out.lines()
            .filter_map(|line| line.strip_prefix("wrote "))
            .collect()
    }

    fn planned(out: &str) -> BTreeSet<&str> {
        out.lines()
            .filter_map(|line| line.strip_prefix("    "))
            .collect()
    }

    fn ids(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn license_ids_cover_given_accepted_and_missing() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-licenses-");
        let root = scratch.path();
        fs::write(root.join("main.cc"), "int main() {}\n").expect("cc");
        let vs = "visual-studio-build-tools".to_owned();
        assert_eq!(
            license_ids(slice::from_ref(&vs), root, Some("windows_x86_64")),
            Ok(ids(&[&vs]))
        );
        assert_eq!(
            license_ids(&[], root, Some("windows_x86_64")),
            Err(DxError::failure(format!(
                "every Windows workspace needs license {vs}, because rules_dx's check tools are built with MSVC; accept it with --accept-license {vs}"
            )))
        );
        assert_eq!(license_ids(&[], root, Some("linux_x86_64")), Ok(ids(&[])));
        fs::remove_file(root.join("main.cc")).expect("remove cc");
        for platform in ["windows_arm64", "windows_x86_64"] {
            assert_eq!(
                license_ids(&[], root, Some(platform)),
                Err(DxError::failure(format!(
                    "every Windows workspace needs license {vs}, because rules_dx's check tools are built with MSVC; accept it with --accept-license {vs}"
                )))
            );
        }
        let module = root.join("MODULE.bazel");
        fs::create_dir_all(&module).expect("module folder");
        let unreadable = license_ids(&[], root, Some("windows_x86_64")).expect_err("unreadable");
        assert_eq!(unreadable.location(), Some(&Location::new("MODULE.bazel")));
        fs::remove_dir(&module).expect("remove module folder");
        let line = license_extension_line(dx_module_bazel::RULES_DX);
        let accepts = format!("{line}\ndx_licenses.accept(ids = [\"{vs}\"])\n");
        for comment in [&b""[..], b"# caf\xe9\n"] {
            fs::write(&module, [comment, accepts.as_bytes()].concat()).expect("module");
            assert_eq!(license_ids(&[], root, Some("windows_x86_64")), Ok(ids(&[])));
        }
        assert_eq!(
            license_ids(slice::from_ref(&vs), root, Some("windows_x86_64")),
            Ok(ids(&[]))
        );
    }

    #[test]
    fn a_windows_host_needs_the_tool_license_for_a_python_project() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-tool-license-");
        let root = scratch.path();
        fs::write(root.join("main.py"), "print(1)\n").expect("source");
        let on_windows = |words: &[&str]| {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = execute_adoption(
                &invocation(words),
                AdoptEnv {
                    host: Some("windows_x86_64"),
                    ..env(root, &mut out, &mut err)
                },
            );
            (code, String::from_utf8(err).expect("stderr"))
        };
        let vs = "visual-studio-build-tools";
        let (code, err) = on_windows(&["init", "--apply", "--no-generate"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("check tools are built with MSVC"), "{err}");
        assert!(!root.join("MODULE.bazel").exists());
        let (accepted, errors) =
            on_windows(&["init", "--apply", "--no-generate", "--accept-license", vs]);
        assert_eq!(accepted, 0i32, "{errors}");
        let module = fs::read_to_string(root.join("MODULE.bazel")).expect("module");
        assert!(module.contains(vs), "{module}");
    }

    #[test]
    fn a_module_without_rules_dx_is_told_so_and_takes_no_license() {
        let vs = "visual-studio-build-tools";
        let accept = ["init", "--apply", "--no-generate", "--accept-license", vs];
        let own = "module(name = \"rules_dx\")\n";
        let included = "module(name = \"app\")\ninclude(\"//:deps.MODULE.bazel\")\n";
        for (module, deps, taken) in [
            ("module(name = \"app\")\n", "", false),
            (included, "", false),
            (included, "bazel_dep(name = \"rules_dx\")\n", true),
            (own, "", true),
        ] {
            let scratch = dx_test_scratch::tempdir("dx-adopt-init-no-rules-dx-");
            let root = scratch.path();
            fs::write(root.join("MODULE.bazel"), module).expect("module");
            fs::write(root.join("deps.MODULE.bazel"), deps).expect("include");
            assert_eq!(
                license_ids(&[], root, Some("windows_x86_64")).is_err(),
                taken,
                "{module}{deps}"
            );
            for words in [&accept[..3], &accept] {
                let (code, out, err) = run(&invocation(words), root);
                assert_eq!(code, 0i32, "{out}{err}");
                assert_eq!(
                    format!("{out}{err}").contains("it has no bazel_dep for rules_dx"),
                    !taken,
                    "{out}{err}"
                );
            }
            let after = fs::read_to_string(root.join("MODULE.bazel")).expect("module");
            assert_eq!(after != module, taken, "{after}");
        }
    }

    #[test]
    fn accept_license_writes_the_tag_once() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-accept-license-");
        let root = scratch.path().to_path_buf();
        let apply = invocation(&["init", "--apply", "--accept-license", "cuda-eula"]);
        let (code, out, err) = run(&apply, &root);
        assert_eq!(code, 0i32, "{out}{err}");
        let module = fs::read_to_string(root.join("MODULE.bazel")).expect("module");
        let parsed = dx_module_bazel::ModuleFile::parse(&module)
            .unwrap_or_else(|error| panic!("{error}: {module}"));
        let bindings: Vec<&str> = parsed
            .extension_bindings("@rules_dx//core:extensions.bzl", "dx_licenses")
            .into_iter()
            .map(|(binding, _)| binding)
            .collect();
        assert_eq!(bindings, ["dx_licenses"], "{module}");
        let accepts: Vec<_> = parsed.calls_named("dx_licenses.accept").collect();
        assert_eq!(accepts.len(), 1, "{module}");
        assert_eq!(accepts[0].str_list("ids"), ["cuda-eula"], "{module}");
        let pins: Vec<(&str, &str)> = accepts[0]
            .arg("terms_sha256")
            .and_then(dx_module_bazel::Value::as_dict)
            .expect("terms_sha256 dict")
            .iter()
            .filter_map(|(id, hash)| {
                Some((
                    id.as_str_literal()?.value.as_str(),
                    hash.as_str_literal()?.value.as_str(),
                ))
            })
            .collect();
        assert_eq!(
            pins,
            [(
                "cuda-eula",
                licenses::terms_sha256("cuda-eula").expect("cuda-eula terms")
            )],
            "{module}"
        );
        assert_eq!(run(&apply, &root).0, 0i32);
        assert_eq!(
            fs::read_to_string(root.join("MODULE.bazel")).expect("module"),
            module
        );
        let (code_2, _out, err_2) = run(
            &invocation(&["init", "--accept-license", "cuda-eula"]),
            &root,
        );
        assert_eq!(code_2, pre_exec_code(), "{err_2}");
        let (code_3, _out_2, err_3) = run(
            &invocation(&["init", "--apply", "--accept-license", "nope"]),
            &root,
        );
        assert_eq!(code_3, pre_exec_code(), "{err_3}");
        let known: Vec<String> = dx_adopt::known_license_ids().into_iter().collect();
        assert_eq!(
            dx_notes(&err_3),
            [format!(
                "dx init: unknown license id nope; the ids are {}",
                known.join(", ")
            )],
            "{err_3}"
        );
    }

    #[test]
    fn init_check_names_missing_hooks_and_agents_block() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-check-wiring-");
        let root = scratch.path().to_path_buf();
        let apply = invocation(&["init", "--apply", "--agents=claude"]);
        let check = invocation(&["init"]);
        assert_eq!(run(&apply, &root).0, 0i32);
        assert_eq!(run(&check, &root).0, 0i32);
        fs::write(root.join(".claude/settings.json"), "{}\n").expect("empty");
        let lacks = setup::workspace_missing(&root)
            .0
            .into_iter()
            .find(|entry| entry.0 == setup::SETTINGS)
            .map(|entry| entry.1.join("; "))
            .expect("settings lack hooks");
        let (code, _out, err) = run(&check, &root);
        assert_eq!(code, 1i32);
        assert_eq!(
            stderr_diagnostics(&err),
            [(
                "init_failed",
                format!("init drift: stale .claude/settings.json (lacks hooks: {lacks})").as_str()
            )],
            "{err}"
        );
        assert_eq!(next_lines(&err), ["run `dx init --apply`."], "{err}");
        assert_eq!(run(&apply, &root).0, 0i32);
        fs::write(root.join("AGENTS.md"), "# Mine\n").expect("no block");
        let (code_4, _out_3, err_4) = run(&check, &root);
        assert_eq!(code_4, 1i32);
        assert_eq!(
            stderr_diagnostics(&err_4),
            [("init_failed", "init drift: stale AGENTS.md")],
            "{err_4}"
        );
        assert_eq!(run(&apply, &root).0, 0i32);
        fs::write(root.join("CLAUDE.md"), "# Mine\n").expect("no import");
        let (code_5, _out_4, err_5) = run(&check, &root);
        assert_eq!(code_5, 1i32);
        assert_eq!(
            stderr_diagnostics(&err_5),
            [(
                "init_failed",
                "init drift: stale CLAUDE.md (lacks @AGENTS.md)"
            )],
            "{err_5}"
        );
        assert_eq!(run(&apply, &root).0, 0i32);
        let (code_6, out, _err) = run(&check, &root);
        assert_eq!(code_6, 0i32, "{out}");
    }

    #[test]
    fn default_apply_writes_no_tool_files_and_check_is_clean() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-no-tools-");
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
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-add-agent-");
        let root = scratch.path().to_path_buf();
        adopt(&root);
        let add = invocation(&["init", "--apply", "--agents=claude,claude"]);
        let (code, out, err) = run(&add, &root);
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(wrote(&out), [".claude/settings.json", "CLAUDE.md"], "{out}");
        assert!(!root.join(".codex").exists() && !root.join(".gemini").exists());
        let (code_7, out_2, _err) = run(&add, &root);
        assert_eq!(code_7, 0i32);
        assert!(wrote(&out_2).is_empty(), "{out_2}");
    }

    #[test]
    fn a_deleted_tool_file_is_not_drift_and_is_not_recreated() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-deleted-tool-");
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
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-absent-");
        let root = scratch.path().to_path_buf();
        fs::write(root.join("README.md"), "# Demo\n").expect("readme");
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        fs::remove_file(root.join("AGENTS.md")).expect("remove");
        let (code, out, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            err.lines().collect::<Vec<_>>(),
            ["init absent: AGENTS.md (run `dx init --apply` to recreate)"],
            "{err}"
        );
        assert_eq!(
            out.lines().last(),
            Some("next: run `dx init --apply`"),
            "{out}"
        );
        let (code_8, out_3, err_6) = run(&invocation(&["init", "--output=json"]), &root);
        assert_eq!(code_8, 0i32, "{out_3}{err_6}");
        let notices: Vec<serde_json::Value> = events(&out_3)
            .into_iter()
            .filter(|event| event["event"] == "notice")
            .map(|event| serde_json::json!([event["code"], event["message"]]))
            .collect();
        assert_eq!(
            notices,
            [serde_json::json!([
                "init_absent",
                "init absent: AGENTS.md (run `dx init --apply` to recreate)"
            ])],
            "{out_3}"
        );
        assert_eq!(run(&invocation(&["init", "--apply"]), &root).0, 0i32);
        assert!(root.join("AGENTS.md").exists());
        let (code_9, out_4, _err) = run(&invocation(&["init"]), &root);
        assert_eq!(code_9, 0i32, "{out_4}");
        assert_eq!(
            out_4.lines().last(),
            Some(format!("init current: {}", dx_adopt::DEFAULT_INIT_MODULE).as_str()),
            "{out_4}"
        );
    }

    #[test]
    fn a_named_agent_with_a_missing_file_is_drift_and_the_hint_keeps_the_flag() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-named-agent-");
        let root = scratch.path().to_path_buf();
        adopt(&root);
        let (code, _out, err) = run(&invocation(&["init", "--agents=codex"]), &root);
        assert_eq!(code, 1i32);
        assert_eq!(
            stderr_diagnostics(&err),
            [("init_failed", "init drift: missing .codex/hooks.json")],
            "{err}"
        );
        assert_eq!(
            next_lines(&err),
            ["run `dx init --apply --agents=codex`."],
            "{err}"
        );
    }

    #[test]
    fn init_apply_with_a_vscode_file_writes_nothing() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-vscode-file-");
        let root = scratch.path().to_path_buf();
        fs::write(root.join(".vscode"), "file\n").expect("blocker");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 1i32);
        assert!(out.is_empty(), "{out}");
        assert_eq!(
            stderr_diagnostics(&err),
            [("init_failed", ".vscode is not a directory")],
            "{err}"
        );
        for path in [
            ".cache",
            ".dx",
            "tools",
            ".claude",
            "AGENTS.md",
            "CLAUDE.md",
        ] {
            assert!(!root.join(path).exists(), "{path}");
        }
    }

    #[test]
    fn init_apply_finishes_every_write_when_stdout_closes() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-closed-stdout-");
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init", "--apply"]);
        let mut out = Truncated::after_lines(1);
        let mut err = Vec::new();
        let code = execute_adoption(&inv, env(&root, &mut out, &mut err));
        assert_eq!(code, 141i32);
        for path in [".gitignore", "AGENTS.md"] {
            assert!(root.join(path).exists(), "{path}");
        }
        assert_eq!(run(&invocation(&["init"]), &root).0, 0i32);
    }

    #[test]
    fn a_non_semver_pin_fails_init_before_any_write() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-semver-");
        let root = scratch.path().to_path_buf();
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"v1\")\n",
        )
        .expect("module");
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 1i32);
        assert_eq!(
            stderr_diagnostics(&err),
            [(
                "init_failed",
                format!(
                    "MODULE.bazel pins rules_dx \"v1\", which is not semver; run `dx upgrade --to {}`",
                    dx_adopt::MODULE_VERSION
                )
                .as_str()
            )],
            "{err}"
        );
        assert!(!root.join(".gitignore").exists());
    }

    #[test]
    fn init_check_reports_an_invalid_module_version_as_drift() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-check-pin-");
        let root = scratch.path().to_path_buf();
        adopt(&root);
        let module = fs::read_to_string(root.join("MODULE.bazel")).expect("module");
        let bad = module.replace(dx_adopt::DX_VERSION, "v1");
        fs::write(root.join("MODULE.bazel"), bad).expect("bad");
        let (code_10, _out_5, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code_10, 1i32, "{err}");
        assert_eq!(
            stderr_diagnostics(&err),
            [(
                "init_failed",
                "init drift: invalid rules_dx version in MODULE.bazel (\"v1\")"
            )],
            "{err}"
        );
        assert_eq!(
            next_lines(&err),
            [format!("run `{}`.", dx_adopt::pin_rewrite_hint())],
            "{err}"
        );
    }

    #[test]
    fn init_full_applies_every_part() {
        let inv = invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]);
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-apply-");
        let root = scratch.path().to_path_buf();
        let (code, _out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(root.join(".devcontainer/devcontainer.json").exists());
        assert!(root.join(".claude/settings.json").exists());
        assert!(root.join(".codex/hooks.json").exists());
        assert!(root.join(".gemini/settings.json").exists());
        let agents = fs::read_to_string(root.join("AGENTS.md")).expect("agents");
        assert_eq!(agents, agents::expected(&root).expect("block"));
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
        assert!(settings["permissions"].get("ask").is_none(), "{settings}");
    }

    #[test]
    fn init_apply_appends_the_import_to_an_existing_claude_md() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-claude-");
        let root = scratch.path().to_path_buf();
        fs::write(root.join("CLAUDE.md"), "# Mine\n").expect("seed");
        let inv = invocation(&["init", "--apply"]);
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(wrote(&out).contains(&"CLAUDE.md"), "{out}");
        assert_eq!(
            fs::read_to_string(root.join("CLAUDE.md")).expect("claude"),
            "# Mine\n\n@AGENTS.md\n"
        );
        let (code_11, out_5, _err_2) = run(&inv, &root);
        assert_eq!(code_11, 0i32);
        assert!(wrote(&out_5).is_empty(), "{out_5}");
    }

    #[test]
    fn init_apply_merges_hooks_and_allow_rules_into_existing_settings() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-allow-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join(".claude")).expect("dir");
        fs::write(root.join(".claude/settings.json"), "{\"hooks\": {}}\n").expect("seed");
        let (code, out, _err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32);
        assert!(wrote(&out).contains(&".claude/settings.json"), "{out}");
        let settings: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(root.join(".claude/settings.json")).expect("read"),
        )
        .expect("json");
        assert_eq!(
            settings["permissions"]["allow"],
            serde_json::json!(setup::allow_rules()),
            "{settings}"
        );
        assert!(
            setup::workspace_missing(&root)
                .0
                .iter()
                .all(|entry| entry.0 != setup::SETTINGS),
            "{settings}"
        );
    }

    #[test]
    fn init_adds_what_an_existing_repo_bazel_lacks_and_leaves_bazelignore_alone() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-repo-bazel-");
        let root = scratch.path().to_path_buf();
        adopt(&root);
        let check = invocation(&["init"]);
        assert_eq!(run(&check, &root).0, 0i32);
        let own = "repo(default_visibility = [])\n";
        fs::write(root.join("REPO.bazel"), own).expect("edit");
        fs::write(root.join(".bazelignore"), "vendor\n").expect("edit");
        let (code, _out, err) = run(&check, &root);
        assert_eq!(code, 1i32);
        assert_eq!(
            stderr_diagnostics(&err),
            [("init_failed", "init drift: stale REPO.bazel")],
            "{err}"
        );
        let applied = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(applied.0, 0i32, "{}", applied.2);
        assert_eq!(run(&check, &root).0, 0i32);
        let text = fs::read_to_string(root.join("REPO.bazel")).expect("read");
        assert!(text.starts_with(own), "{text}");
        let ignored = dx_module_bazel::IgnoredDirs::read(&root).expect("reads");
        assert!(ignored.ignores(".cache/dx") && ignored.ignores("vendor"));
        assert_eq!(
            fs::read_to_string(root.join(".bazelignore")).expect("read"),
            "vendor\n"
        );
    }

    #[test]
    fn init_names_a_repo_bazel_it_cannot_read() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-repo-bazel-computed-");
        let root = scratch.path().to_path_buf();
        let computed = "ignore_directories([\"a\"] + [\"b\"])\n";
        fs::write(root.join("REPO.bazel"), computed).expect("seed");
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert!(
            err.contains("REPO.bazel") && err.contains("string literals"),
            "{err}"
        );
        assert_eq!(
            fs::read_to_string(root.join("REPO.bazel")).expect("read"),
            computed
        );
    }

    #[test]
    fn init_apply_says_when_the_push_branch_of_ci_is_a_guess() {
        for (branch, guessed) in [("trunk", true), ("master", false)] {
            let scratch = dx_test_scratch::tempdir("dx-adopt-init-branch-");
            let root = scratch.path().to_path_buf();
            dx_test_git::init_main(&root, &root);
            drop(dx_test_git::git_ok(
                &root,
                &root,
                &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")],
            ));
            let (code, _out, err) = run(&invocation(&["init", "--apply"]), &root);
            assert_eq!(code, 0i32, "{err}");
            assert_eq!(
                dx_notes(&err)
                    .iter()
                    .any(|note| note.contains("is a guess")),
                guessed,
                "{branch}: {err}"
            );
            let caller = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read");
            assert!(
                caller.contains(&format!("branches: [{branch}]")),
                "{caller}"
            );
        }
    }

    #[test]
    fn init_apply_says_why_it_could_not_update_a_file() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-unparsable-");
        let root = scratch.path().to_path_buf();
        let path = ".devcontainer/devcontainer.json";
        fs::create_dir_all(root.join(".devcontainer")).expect("dir");
        fs::write(root.join(path), "{\"image\": }\n").expect("seed");
        let (_code, _out, err) = run(&invocation(&["init", "--apply"]), &root);
        let notes = dx_notes(&err);
        assert!(
            notes
                .iter()
                .any(|note| note.starts_with(path) && note.ends_with("not updated")),
            "{err}"
        );
        assert!(!err.contains(&format!("{path} (absent-only")), "{err}");
    }

    #[test]
    fn init_notes_a_gitignore_that_hides_dx_config() {
        for hidden in [".dx/\n", "/.dx/bazelrc\n"] {
            let scratch = dx_test_scratch::tempdir("dx-adopt-init-gitignore-config-");
            let root = scratch.path().to_path_buf();
            dx_test_git::init_main(&root, &root);
            fs::write(root.join(".gitignore"), hidden).expect("seed");
            let (code, _out, err) = run(&invocation(&["init", "--apply"]), &root);
            assert_eq!(code, 0i32, "{hidden}: {err}");
            assert_eq!(
                dx_notes(&err),
                [
                    ".gitignore hides generated .dx files; ignore only /.cache/dx/ so the others are committed"
                ],
                "{hidden}: {err}"
            );
        }
    }

    #[test]
    fn init_apply_adds_the_block_to_a_hand_written_file_and_keeps_the_rest() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-agents-");
        let root = scratch.path().to_path_buf();
        fs::write(root.join("AGENTS.md"), "# Mine\n\nKeep this.\n").expect("seed");
        let inv = invocation(&["init", "--apply"]);
        let (code, out, _err) = run(&inv, &root);
        assert_eq!(code, 0i32);
        assert!(wrote(&out).contains(&"AGENTS.md"), "{out}");
        let agents = fs::read_to_string(root.join("AGENTS.md")).expect("agents");
        assert_eq!(
            agents,
            format!(
                "# Mine\n\nKeep this.\n\n{}",
                agents::expected(&root).expect("block")
            )
        );
        let (code_13, out_6, _err_3) = run(&inv, &root);
        assert_eq!(code_13, 0i32);
        assert!(wrote(&out_6).is_empty(), "{out_6}");
        assert_eq!(
            fs::read_to_string(root.join("AGENTS.md")).expect("agents"),
            agents
        );
    }

    #[test]
    fn init_check_on_a_current_tree_prints_findings_and_its_module() {
        let dep = format!(
            "bazel_dep(name = \"rules_dx\", version = \"{}\")\n",
            dx_adopt::DX_VERSION
        );
        let cases = [
            ("no findings", format!("module(name = \"mine\")\n{dep}")),
            (
                "an override",
                format!(
                    "module(name = \"mine\")\n{dep}single_version_override(module_name = \"rules_cc\", version = \"0.1.0\")\n"
                ),
            ),
            ("no module name", dep),
        ];
        let actual: Vec<(&str, i32, String)> = cases
            .iter()
            .map(|(name, module)| {
                let scratch = dx_test_scratch::tempdir("dx-adopt-init-plan-");
                let root = scratch.path();
                adopt(root);
                fs::write(root.join("MODULE.bazel"), module).expect("module");
                let (code, out, _err) = run(&invocation(&["init"]), root);
                (*name, code, out)
            })
            .collect();
        let rules_cc = RULES_DX_DEPS
            .iter()
            .find_map(|&(name, version)| (name == "rules_cc").then_some(version))
            .expect("rules_dx depends on rules_cc");
        let expected = vec![
            ("no findings", 0i32, "init current: mine\n".to_owned()),
            (
                "an override",
                0i32,
                [
                    "init plan: mine",
                    "override conflicts:",
                    format!("  rules_cc single_version_override 0.1.0 -> rules_dx floor {rules_cc} (MODULE.bazel:3)").as_str(),
                    "    your override wins in the root module; check it satisfies rules_dx",
                    "toolchain conflicts:",
                    "  none",
                    "bazelrc conflicts:",
                    "  none",
                    "init current: mine\n",
                ]
                .join("\n"),
            ),
            (
                "no module name",
                0i32,
                format!("init current: {}\n", dx_adopt::DEFAULT_INIT_MODULE),
            ),
        ];
        assert_eq!(actual, expected);
    }

    fn adopted_root(name: &str, extra: &str) -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir(name);
        let root = scratch.path();
        adopt(root);
        let module = format!(
            "bazel_dep(name = \"rules_dx\", version = \"{}\")\nbazel_dep(name = \"rules_rust\", version = \"0.60.0\")\n{extra}",
            dx_adopt::DX_VERSION
        );
        fs::write(root.join("MODULE.bazel"), module).expect("module");
        scratch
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
        let (code, out, err) = run(&invocation(&["init", "--output=json"]), root.path());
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
        assert!(file["hint"].as_str().is_some_and(|head| !head.is_empty()));
    }

    #[test]
    fn init_default_checks_without_writing_and_apply_writes() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-check-");
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init"]);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 1i32);
        assert!(err.is_empty(), "{err}");
        assert_eq!(
            out.lines().last(),
            Some("run `dx init --apply` to create them"),
            "{out}"
        );
        assert!(!root.join(".gitignore").exists(), "check must not write");
        assert!(!root.join(".devcontainer/devcontainer.json").exists());
        let inv_2 = invocation(&["init", "--apply"]);
        let (code_16, out_2, _err) = run(&inv_2, &root);
        assert_eq!(code_16, 0i32);
        assert!(root.join(".gitignore").exists());
        let written: BTreeSet<&str> = wrote(&out_2).into_iter().collect();
        assert_eq!(planned(&out), written, "{out}{out_2}");
        let inv_3 = invocation(&["init"]);
        let (code_17, out_8, _err_4) = run(&inv_3, &root);
        assert_eq!(code_17, 0i32, "{out_8}");
        assert_eq!(
            out_8.lines().last(),
            Some(format!("init current: {}", dx_adopt::DEFAULT_INIT_MODULE).as_str()),
            "{out_8}"
        );
    }

    #[test]
    fn only_the_home_directory_itself_counts_as_home() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-home-");
        let home = scratch.path();
        assert!(is_home(home, Some(home)));
        assert!(is_home(&home.join("."), Some(home)));
        assert!(!is_home(&home.join("new"), Some(home)));
        assert!(!is_home(home, None));
    }

    #[test]
    fn init_rejects_invalid_dirs_pre_exec_without_writing() {
        for (module, quiet) in ["../evil", "with\nnewline", "/abs", "a/../b", "+++"]
            .into_iter()
            .flat_map(|module| [(module, false), (module, true)])
        {
            let scratch = dx_test_scratch::tempdir("dx-adopt-init-reject-");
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
                matches!(
                    dx_notes(&err).as_slice(),
                    [note] if note.starts_with("invalid directory for dx init")
                        || note.starts_with("invalid module name")
                ),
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
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-dir-");
        let root = scratch.path().to_path_buf();
        let (code, out, err) = run(&invocation(&["init", "nested/Demo App"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(
            out.lines().last(),
            Some(
                format!(
                    "run `dx init {} --apply` to create them",
                    word_for("nested/Demo App", cfg!(windows))
                )
                .as_str()
            ),
            "{out}"
        );
        assert!(!root.join("nested").exists(), "check must not write");
        let (code_18, out_9, err_9) =
            run(&invocation(&["init", "--apply", "nested/Demo App"]), &root);
        assert_eq!(code_18, 0i32, "{err_9}");
        let written: BTreeSet<&str> = wrote(&out_9)
            .into_iter()
            .filter_map(|path| path.strip_prefix("nested/Demo App/"))
            .collect();
        let plan = planned(&out);
        assert!(plan.contains("MODULE.bazel"), "{out}");
        assert_eq!(plan, written, "{out}{out_9}");
        let dir = root.join("nested/Demo App");
        let module = fs::read_to_string(dir.join("MODULE.bazel")).expect("module");
        let parsed = dx_module_bazel::ModuleFile::parse(&module)
            .unwrap_or_else(|error| panic!("{error}: {module}"));
        let names: Vec<Option<&str>> = parsed
            .calls_named("module")
            .map(|call| call.str("name"))
            .collect();
        assert_eq!(names, [Some("demo_app")], "{module}");
        assert!(dir.join(".bazelversion").is_file());
        assert!(dir.join("REPO.bazel").is_file());
        assert!(!root.join(".dx").exists(), "the parent stays untouched");
        let (code_19, out_10, err_10) = run(&invocation(&["init", "nested/Demo App"]), &root);
        assert_eq!(code_19, 0i32, "{err_10}");
        assert_eq!(
            out_10.lines().last(),
            Some("init current: demo_app"),
            "{out_10}"
        );
    }

    #[test]
    fn init_dir_reapply_keeps_edited_files() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-reapply-");
        let root = scratch.path().to_path_buf();
        let (code, _out, err) = run(&invocation(&["init", "--apply", "demo"]), &root);
        assert_eq!(code, 0i32, "{err}");
        let module = root.join("demo/MODULE.bazel");
        let source = root.join("demo/notes.txt");
        let edited_module = format!("{}# edited\n", fs::read_to_string(&module).expect("module"));
        fs::write(&module, &edited_module).expect("edit module");
        fs::write(&source, "edited\n").expect("source");
        let (code_20, _out_7, err_11) = run(&invocation(&["init", "--apply", "demo"]), &root);
        assert_eq!(code_20, 0i32, "{err_11}");
        assert_eq!(fs::read_to_string(&module).expect("module"), edited_module);
        assert_eq!(fs::read_to_string(&source).expect("source"), "edited\n");
    }

    #[test]
    fn the_shown_command_is_quoted_for_the_shell_of_the_host() {
        let scratch = dx_test_scratch::tempdir("dx-init-quoted-");
        let words = ["init", "my app", "--apply", r"--workspace=C:\my work\"];
        let chosen = invocation(&words);
        let target = Target::resolve(&chosen, scratch.path()).expect("target");
        for (windows, expected) in [
            (
                true,
                "dx init \"my app\" --apply --workspace=\"C:\\my work\\\\\"",
            ),
            (
                false,
                "dx init 'my app' --apply --workspace='C:\\my work\\'",
            ),
        ] {
            assert_eq!(target.full_command(&chosen, windows), expected);
        }
    }

    #[test]
    fn the_shown_command_parses_to_the_same_choices() {
        let scratch = dx_test_scratch::tempdir("dx-init-parsed-");
        for (dir, workspace) in [
            ("./-foo", "-ws"),
            ("./-my app", "my repo"),
            ("it's/-foo", "$(x)"),
            ("a&b", "%NAME%"),
        ] {
            let mut chosen =
                invocation(&["init", dir, "--apply", "--agents=claude", "--ci=github"]);
            chosen.workspace = Some(workspace.to_owned());
            let target = Target::resolve(&chosen, scratch.path()).expect("target");
            for windows in [false, true] {
                let shown = target.full_command(&chosen, windows);
                let words = pasted_words(&shown, windows);
                let words: Vec<&str> = words.iter().map(String::as_str).collect();
                let again = invocation(&words[1..]);
                assert_eq!(again.targets, [dir], "{shown}");
                assert_eq!(again.workspace, chosen.workspace, "{shown}");
                assert_eq!(again.agents, chosen.agents, "{shown}");
                assert_eq!(again.ci, chosen.ci, "{shown}");
                assert!(again.apply, "{shown}");
            }
        }
    }

    #[test]
    fn a_workspace_that_cmd_would_expand_is_shown_for_powershell() {
        let scratch = dx_test_scratch::tempdir("dx-init-expanding-");
        for (path, windows, expected) in [
            (
                r"C:\$x",
                true,
                " in PowerShell:\n  dx init --apply --workspace='C:\\$x'\n",
            ),
            (
                r"C:\a b",
                true,
                ":\n  dx init --apply --workspace=\"C:\\a b\"\n",
            ),
            (
                "/a/$(x)",
                false,
                ":\n  dx init --apply --workspace='/a/$(x)'\n",
            ),
        ] {
            let chosen = invocation(&["init", "--apply", &format!("--workspace={path}")]);
            let target = Target::resolve(&chosen, scratch.path()).expect("target");
            assert_eq!(
                target.same_command(&chosen, windows),
                format!("The same without questions{expected}")
            );
        }
    }

    #[test]
    fn license_accept_stops_at_a_module_file_it_cannot_read() {
        let scratch = dx_test_scratch::tempdir("dx-init-module-dir-");
        let module = scratch.path().join("MODULE.bazel");
        fs::create_dir_all(&module).expect("a directory as the module file");
        let ids = BTreeSet::from(["x".to_owned()]);
        let error = plan_module(
            scratch.path(),
            "",
            &[],
            &ids,
            None,
            crate::release_override::Releases::listing(),
        )
        .expect_err("unreadable");
        let message = error.to_string();
        assert!(
            message.starts_with(&format!("cannot read {}: ", module.display())),
            "{message}"
        );
    }

    #[test]
    fn an_unreadable_bazel_pin_is_an_error_only_beside_a_lock() {
        let scratch = dx_test_scratch::tempdir("dx-init-pin-dir-");
        let root = scratch.path();
        fs::create_dir_all(root.join(BAZEL_PIN)).expect("a directory as the pin");
        assert_eq!(locked_pin(root), Ok(None));
        fs::write(root.join(ROOT_LOCK), "{}\n").expect("lock");
        let message = locked_pin(root).expect_err("unreadable").to_string();
        assert!(
            message.starts_with(&format!("cannot read {}: ", root.join(BAZEL_PIN).display())),
            "{message}"
        );
        fs::remove_dir(root.join(BAZEL_PIN)).expect("remove");
        assert_eq!(locked_pin(root), Ok(None));
    }

    #[test]
    fn init_retry_after_an_interrupted_fresh_init_writes_bazelversion() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-retry-");
        let root = scratch.path().to_path_buf();
        fs::write(
            root.join("MODULE.bazel"),
            dx_adopt::fresh_module_file(dx_adopt::DEFAULT_INIT_MODULE).content,
        )
        .expect("module");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(wrote(&out).contains(&".bazelversion"), "{out}");
        assert!(root.join(".bazelversion").is_file());
    }

    #[test]
    fn git_marks_the_files_dx_generates_beside_any_root_gitattributes() {
        let marked = [
            ".dx/.gitattributes",
            ".dx/bazelrc",
            "third_party/rules_dx/.gitattributes",
            "third_party/rules_dx/BUILD.bazel",
            "third_party/rules_dx/any.patch",
            "third_party/rules_dx/rules_dx.MODULE.bazel",
        ];
        let paths = [
            &marked[..],
            &[
                ".bazelrc",
                ".dx/config/ruff/extra.toml",
                "MODULE.bazel",
                "third_party/BUILD.bazel",
            ],
        ]
        .concat();
        for (own, ci, gitlab) in [
            (None, "--ci=github", &[][..]),
            (Some("* text=auto\n"), "--ci=github", &[]),
            (None, "--ci=gitlab", &marked),
            (Some("* text=auto\n"), "--ci=gitlab", &marked),
        ] {
            let scratch = dx_test_scratch::tempdir("dx-adopt-init-attributes-");
            let root = scratch.path();
            if let Some(text) = own {
                fs::write(root.join(".gitattributes"), text).expect("own attributes");
            }
            let init = invocation(&["init", "--apply", "--no-generate", ci]);
            let (code, _, err) = run_shipped(&init, root);
            assert_eq!(code, 0i32, "{err}");
            let with = |attribute, value| {
                dx_test_git::paths_with_attribute(root, attribute, value, &paths)
            };
            assert_eq!(with("linguist-generated", "true"), marked, "{own:?} {ci}");
            assert_eq!(with("gitlab-generated", "set"), gitlab, "{own:?} {ci}");
            assert_eq!(with("text", "unset"), marked[2..], "{own:?} {ci}");
            if let Some(text) = own {
                let kept = fs::read_to_string(root.join(".gitattributes")).expect("attributes");
                assert_eq!(kept, text);
            }
            let (report, synced) =
                SourceTree::changing(root).sync_generated(dx_shipped_configs::SHIPPED_CONFIGS);
            synced.expect("sync");
            assert_eq!(report, dx_generate::SyncReport::default(), "{own:?} {ci}");
            assert_eq!(
                dx_adopt::plan_user_patches(root).expect("plan"),
                dx_adopt::UserPatches::default(),
                "{own:?} {ci}"
            );
        }
    }

    #[test]
    fn init_writes_the_patches_when_a_build_runs_before_generate() {
        for (old_lock, extra, words) in [
            (None, "", &["init", "--apply", "--no-generate"][..]),
            (Some("yarn.lock"), "", &["init", "--apply"]),
            (
                None,
                "bazel_dep(name = \"rules_cc\", version = \"0.2.14\")\n",
                &["init", "--apply"],
            ),
        ] {
            let scratch = dx_test_scratch::tempdir("dx-adopt-init-patches-");
            let root = scratch.path();
            fs::write(
                root.join("MODULE.bazel"),
                format!(
                    "module(name = \"mine\")\n\nbazel_dep(name = \"rules_dx\", version = \"{}\")\n{extra}",
                    dx_adopt::MODULE_VERSION
                ),
            )
            .expect("module");
            if let Some(lock) = old_lock {
                fs::write(root.join(lock), "").expect("lock");
                fs::write(root.join("package.json"), "{}").expect("package.json");
            }
            let (code, out, err) = run_shipped(&invocation(words), root);
            assert_eq!(code, 0i32, "{err}");
            let left = dx_adopt::plan_user_patches(root).expect("plan");
            assert!(left.edits.is_empty(), "{:?}", left.edits);
            let reported = wrote(&out);
            for path in ["MODULE.bazel", "third_party/rules_dx/rules_dx.MODULE.bazel"] {
                assert!(reported.contains(&path), "{path}: {out}");
            }
            let (again, out_2, err_2) = run_shipped(&invocation(words), root);
            assert_eq!(again, 0i32, "{err_2}");
            assert_eq!(wrote(&out_2), Vec::<&str>::new());
        }
    }

    #[test]
    fn init_in_a_non_empty_tree_without_a_module_creates_one() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-existing-");
        let root = scratch.path().to_path_buf();
        dx_test_git::init_main(&root, &root);
        fs::create_dir_all(root.join("src")).expect("src");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(wrote(&out).contains(&"MODULE.bazel"), "{out}");
        assert!(root.join("MODULE.bazel").is_file());
        assert!(root.join(".bazelversion").is_file());
        assert!(err.lines().all(|line| line.starts_with("next: ")), "{err}");
    }

    #[test]
    fn init_check_in_an_empty_dir_prints_a_plan_not_a_failure() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-plan-");
        let root = scratch.path().to_path_buf();
        let (code, out, err) = run(&invocation(&["init"]), &root);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.is_empty(), "{err}");
        let files = planned(&out);
        assert!(files.contains("MODULE.bazel"), "{out}");
        assert_eq!(
            out.lines().next(),
            Some(
                format!(
                    "would create {}:",
                    dx_error::stdio::counted(files.len(), "file", "files")
                )
                .as_str()
            ),
            "{out}"
        );
        assert_eq!(
            out.lines().last(),
            Some("run `dx init --apply` to create them"),
            "{out}"
        );
    }

    #[test]
    fn init_apply_ends_with_the_next_steps() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-next-");
        let root = scratch.path().to_path_buf();
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(
            out.ends_with(&format!("next: {}\n", next_steps(DX_RUNNER, false))),
            "{out}"
        );
    }

    fn json_apply(root: &Path) -> Vec<serde_json::Value> {
        let inv = invocation(&["init", "--apply", "--no-generate", "--output=json"]);
        let (code, out, err) = run(&inv, root);
        assert_eq!(code, 0i32, "{out}{err}");
        json_events(&out)
    }

    fn changed<'event>(events: &'event [serde_json::Value], kind: &str) -> BTreeSet<&'event str> {
        events_of_kind(events, "change")
            .into_iter()
            .filter(|event| event["kind"] == kind && event["effect"] == "applied")
            .filter_map(|event| event["path"].as_str())
            .collect()
    }

    #[test]
    fn init_apply_json_tells_created_files_from_modified_ones() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-json-");
        let root = scratch.path();
        fs::write(root.join(".gitignore"), "/target/\n").expect("ignore");
        let first = json_apply(root);
        assert_eq!(first[0]["event"], "command_started");
        assert_eq!(changed(&first, "modify"), BTreeSet::from([".gitignore"]));
        let created = changed(&first, "create");
        assert!(
            created.contains("MODULE.bazel") && created.contains(".bazelrc"),
            "{created:?}"
        );
        let steps: Vec<&str> = events_of_kind(&first, "notice")
            .into_iter()
            .filter(|event| event["code"] == "init_next_step")
            .filter_map(|event| event["message"].as_str())
            .collect();
        assert_eq!(steps.last(), Some(&next_steps(DX_RUNNER, false).as_str()));
        let finished = first.last().expect("finished");
        assert_eq!(finished["event"], "command_finished");
        assert_eq!(finished["changes"]["create"], created.len());
        assert_eq!(finished["changes"]["modify"], 1i32);

        fs::remove_file(root.join("AGENTS.md")).expect("remove");
        fs::write(root.join(".gitignore"), "/target/\n").expect("ignore");
        let second = json_apply(root);
        assert_eq!(changed(&second, "create"), BTreeSet::from(["AGENTS.md"]));
        assert_eq!(changed(&second, "modify"), BTreeSet::from([".gitignore"]));
        let refused: Vec<&serde_json::Value> = events_of_kind(&second, "change")
            .into_iter()
            .filter(|event| event["effect"] == "refused")
            .collect();
        assert!(
            refused.iter().any(|event| event["path"] == ".envrc"),
            "{refused:?}"
        );
    }

    #[test]
    fn a_failed_init_apply_json_ends_with_the_error() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-json-fail-");
        let root = scratch.path();
        fs::write(root.join(".vscode"), "file").expect("blocker");
        let inv = invocation(&["init", "--apply", "--no-generate", "--output=json"]);
        let (code, out, _) = run(&inv, root);
        assert_eq!(code, 1i32, "{out}");
        let events = json_events(&out);
        assert_eq!(event_kinds(&events), ["error", "command_finished"]);
        assert_eq!(events[0]["code"], "init_failed");
    }

    #[test]
    fn next_steps_name_the_global_dx() {
        assert_eq!(
            next_steps(DX_RUNNER, false),
            "add your code, then run `dx check --apply` to write its BUILD files and format it, and `dx build //...`"
        );
        assert_eq!(
            next_steps(DX_RUNNER, true),
            "run `dx check --apply` to format and fix your files, then `dx build //...`"
        );
    }

    #[test]
    fn github_settings_steps_only_for_github_workflows() {
        let sync = "run `dx sync` to fill .cache/dx, then `direnv allow`";
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-github-notes-");
        let root = scratch.path().to_path_buf();
        let (code, _, err) = run(&invocation(&["init", "--apply", "--ci=github"]), &root);
        assert_eq!(code, 0i32, "{err}");
        let github: Vec<&str> = core::iter::once(sync)
            .chain(dx_adopt::GITHUB_SETTINGS_STEPS)
            .collect();
        assert_eq!(next_lines(&err), github, "{err}");
        let scratch_2 = dx_test_scratch::tempdir("dx-adopt-init-no-github-notes-");
        let root_2 = scratch_2.path().to_path_buf();
        let (code_2, _, err_2) = run(&invocation(&["init", "--apply", "--ci=gitlab"]), &root_2);
        assert_eq!(code_2, 0i32, "{err_2}");
        assert_eq!(next_lines(&err_2), [sync], "{err_2}");
    }

    #[test]
    fn the_first_init_leaves_build_scripts_and_names_the_guide() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-build-scripts-");
        let root = scratch.path().to_path_buf();
        fs::write(root.join("Makefile"), "all:\n").expect("seed");
        let step = "dx leaves Makefile unchanged; to move the commands to dx, see https://devhusdk.github.io/rules_dx/docs/adopting-without-bazel.html";
        let (_, plan, _) = run(&invocation(&["init", "--ci=gitlab"]), &root);
        assert!(plan.lines().any(|line| line == step), "{plan}");
        let apply = invocation(&["init", "--apply", "--ci=gitlab"]);
        let (code, _, err) = run(&apply, &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(next_lines(&err).contains(&step), "{err}");
        assert_eq!(
            fs::read_to_string(root.join("Makefile")).expect("makefile"),
            "all:\n"
        );
        let (_, _, again) = run(&apply, &root);
        assert!(!next_lines(&again).contains(&step), "{again}");
    }

    #[test]
    fn a_second_init_does_not_ask_for_envrc_lines_the_file_has() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-envrc-again-");
        let root = scratch.path().to_path_buf();
        let apply = invocation(&["init", "--apply", "--ci=gitlab"]);
        for _ in 0..2 {
            let (code, _, err) = run(&apply, &root);
            assert_eq!(code, 0i32, "{err}");
            assert_eq!(
                next_lines(&err),
                ["run `dx sync` to fill .cache/dx, then `direnv allow`"],
                "{err}"
            );
        }
    }

    #[test]
    fn an_existing_ci_workflow_in_other_case_is_kept_as_the_caller() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-ci-case-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join(".github/workflows")).expect("workflows");
        fs::write(root.join(".github/workflows/CI.yml"), "on: push\n").expect("seed");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(!wrote(&out).contains(&".github/workflows/ci.yml"), "{out}");
        let names: Vec<String> = fs::read_dir(root.join(".github/workflows"))
            .expect("list")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .into_string()
                    .expect("utf-8")
            })
            .filter(|name| name.eq_ignore_ascii_case("ci.yml"))
            .collect();
        assert_eq!(names, ["CI.yml"]);
    }

    #[test]
    fn init_names_the_envrc_lines_when_an_envrc_already_exists() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-envrc-");
        let root = scratch.path().to_path_buf();
        fs::write(root.join(".envrc"), "use nix\n").expect("seed");
        let (code, out, err) = run(&invocation(&["init", "--apply", "--ci=gitlab"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(!wrote(&out).contains(&".envrc"), "{out}");
        assert_eq!(
            fs::read_to_string(root.join(".envrc")).expect("envrc"),
            "use nix\n"
        );
        assert_eq!(
            next_lines(&err),
            [
                "run `dx sync` to fill .cache/dx; .envrc already exists, so add these lines to it, then `direnv allow`: PATH_add .cache/dx/bin and watch_file .cache/dx/current"
            ],
            "{err}"
        );
    }

    #[test]
    fn init_writes_the_module_into_a_repo_with_only_readme_license_and_gitignore() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-repo-files-");
        let root = scratch.path().to_path_buf();
        dx_test_git::init_main(&root, &root);
        fs::write(root.join("README.md"), "mine\n").expect("readme");
        fs::write(root.join("LICENSE"), "license\n").expect("license");
        fs::write(root.join(".gitignore"), "target/\n").expect("ignore");
        let (code, out, err) = run(&invocation(&["init", "--apply"]), &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(wrote(&out).contains(&"MODULE.bazel"), "{out}");
        assert!(root.join("MODULE.bazel").is_file());
        assert!(root.join(".bazelversion").is_file());
        assert!(err.lines().all(|line| line.starts_with("next: ")), "{err}");
    }

    #[test]
    fn init_apply_writes_every_file_and_check_follows_them() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-full-");
        let root = scratch.path().to_path_buf();
        let (code, _out, err) = run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            &root,
        );
        assert_eq!(code, 0i32, "{err}");
        for path in [
            ".gitignore",
            "REPO.bazel",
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
            let (code_22, out, err_13) = run(&check, &root);
            assert_eq!(code_22, 0i32, "{path}: {out}{err_13}");
        }
        for path in [".gitignore", "REPO.bazel"] {
            let saved = fs::read(root.join(path)).expect("read");
            fs::remove_file(root.join(path)).expect("remove");
            let (code_23, _out_8, err_14) = run(&check, &root);
            assert_eq!(code_23, 1i32, "{path}");
            let drift = stderr_diagnostics(&err_14);
            assert_eq!(drift.len(), 1, "{path}: {err_14}");
            let clauses: Vec<&str> = drift[0]
                .1
                .strip_prefix("init drift: ")
                .map(|clauses| clauses.split("; ").collect())
                .unwrap_or_default();
            assert_eq!(
                (drift[0].0, clauses.first().copied()),
                ("init_failed", Some(format!("missing {path}").as_str())),
                "{path}: {err_14}"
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
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-twice-");
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init", "--apply"]);
        assert_eq!(run(&inv, &root).0, 0i32);
        let before = tree(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(wrote(&out).is_empty(), "{out}");
        assert_eq!(tree(&root), before);
    }

    fn assert_a_failed_apply_lists_its_changes_and_a_retry_finishes(
        strays: &[&str],
        block: &dyn Fn(&Path),
        clear: &dyn Fn(&Path),
        message: &str,
        exit: i32,
    ) {
        let inv = invocation(&["init", "--apply", "--agents=claude,codex"]);
        let unbroken = dx_test_scratch::tempdir("dx-adopt-init-unbroken-");
        assert_eq!(run(&inv, unbroken.path()).0, 0i32);
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-broken-");
        let root = scratch.path();
        for stray in strays {
            dx_testing::write(&root.join(stray), "stray\n");
        }
        block(root);
        let (failed, out, err) = run(&inv, root);
        assert_eq!(failed, exit, "{message}: {err}");
        let diagnostics = stderr_diagnostics(&err);
        assert_eq!(diagnostics.len(), 1, "{message}: {err}");
        assert_eq!(diagnostics[0].0, "init_failed", "{message}: {err}");
        assert!(diagnostics[0].1.contains(message), "{message}: {err}");
        let lock = dx_path::state::sync_lock_path(root);
        let written: BTreeSet<String> = tree(root)
            .into_iter()
            .map(|(path, _)| path)
            .filter(|path| !strays.contains(&path.as_str()) && root.join(path) != lock)
            .collect();
        let claimed: BTreeSet<String> = wrote(&out).into_iter().map(str::to_owned).collect();
        assert_eq!(claimed, written, "{message}: {err}");
        let removed: Vec<&str> = out
            .lines()
            .filter_map(|line| line.strip_prefix("removed "))
            .collect();
        let gone: Vec<&str> = strays
            .iter()
            .copied()
            .filter(|stray| !root.join(stray).exists())
            .collect();
        assert_eq!(removed, gone, "{message}: {err}");
        clear(root);
        let (retried, _, retry_err) = run(&inv, root);
        assert_eq!(retried, 0i32, "{message}: {retry_err}");
        assert_eq!(tree(root), tree(unbroken.path()), "{message}");
    }

    #[test]
    fn an_apply_that_fails_before_the_first_write_claims_nothing() {
        assert_a_failed_apply_lists_its_changes_and_a_retry_finishes(
            &[],
            &|root| fs::create_dir_all(root.join("REPO.bazel")).expect("directory in the way"),
            &|root| fs::remove_dir(root.join("REPO.bazel")).expect("clear the way"),
            "REPO.bazel",
            ErrorKind::Infra.exit_code(),
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_apply_that_fails_after_some_writes_lists_them() {
        use std::os::unix::fs::PermissionsExt as _;

        let lock = |dir: &Path, mode: u32| {
            fs::create_dir_all(dir).expect("directory");
            fs::set_permissions(dir, fs::Permissions::from_mode(mode)).expect("chmod");
        };
        dx_test_scratch::obey_permissions();
        for (dir, strays, message, exit) in [
            (
                ".codex",
                &[][..],
                "Permission denied",
                ErrorKind::Infra.exit_code(),
            ),
            (
                ".cache/dx/config/stray",
                &[".dx/stray", ".cache/dx/config/stray/old"][..],
                ".cache/dx/config/stray/old",
                1i32,
            ),
        ] {
            assert_a_failed_apply_lists_its_changes_and_a_retry_finishes(
                strays,
                &|root| lock(&root.join(dir), 0o500),
                &|root| lock(&root.join(dir), 0o755),
                message,
                exit,
            );
        }
    }

    #[test]
    fn a_repo_with_its_own_rust_toolchain_is_adopted_and_keeps_it() {
        let own = concat!(
            "module(name = \"mine\")\n",
            "bazel_dep(name = \"rules_rust\", version = \"0.60.0\")\n",
            "my = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\n",
            "my.toolchain(versions = [\"1.80.0\"])\n",
            "use_repo(my, \"rust_toolchains\")\n",
            "register_toolchains(\"@rust_toolchains//:all\")\n",
        );
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-own-rust-");
        let root = scratch.path();
        let module = root.join("MODULE.bazel");
        fs::write(&module, own).expect("module");
        let (applied, _, applied_err) = run(&invocation(&["init", "--apply"]), root);
        assert_eq!(applied, 0i32, "{applied_err}");
        let adopted = fs::read_to_string(&module).expect("adopted");
        for line in own.lines() {
            assert!(
                adopted.lines().any(|kept| kept == line),
                "{line}: {adopted}"
            );
        }
        let (clean, _, clean_err) = run(&invocation(&["init"]), root);
        assert_eq!(clean, 0i32, "{clean_err}");
    }

    #[test]
    fn fresh_init_dir_writes_the_bazelrc_imports_and_registry_and_a_second_apply_changes_nothing() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-dir-twice-");
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init", "--apply", "demo"]);
        assert_eq!(run(&inv, &root).0, 0i32);
        let rc = fs::read_to_string(root.join("demo/.bazelrc")).expect("bazelrc");
        assert_eq!(
            rc,
            "# dx: yours; dx adds its missing lines\n# dx Bazel preset; comment out the import to drop it.\ntry-import %workspace%/.dx/bazelrc\n\ncommon --registry=https://bcr.bazel.build\n\ntry-import %workspace%/user.bazelrc\n"
        );
        let before = tree(&root);
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        assert!(wrote(&out).is_empty(), "{out}");
        assert_eq!(tree(&root), before);
    }

    #[test]
    fn apply_rewrites_a_stale_ci_pin_and_editor_key_in_place() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-stale-pin-");
        let root = scratch.path().to_path_buf();
        let inv = invocation(&["init", "--apply"]);
        assert_eq!(run(&inv, &root).0, 0i32);
        let ci = root.join(".github/workflows/ci.yml");
        let fresh = fs::read_to_string(&ci).expect("read");
        let stale = fresh.replace(dx_adopt::CONSUMER_WORKFLOW_PIN, "0.0.1");
        fs::write(&ci, &stale).expect("stale");
        let (code, out, err) = run(&inv, &root);
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(wrote(&out), [".github/workflows/ci.yml"], "{out}");
        assert_eq!(fs::read_to_string(&ci).expect("read"), fresh);
    }

    #[test]
    fn a_lock_problem_in_a_subdirectory_names_the_lock_there() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-init-lock-place-");
        let root = scratch.path().join("demo");
        fs::create_dir_all(root.join(ROOT_LOCK)).expect("a directory in place of the lock");
        let bazels = Bazels::only("bazel");
        let inv = invocation(&["init", "--apply", "demo"]);
        let error = refresh_with_pinned_bazel(&inv, &root, &bazels, &bazels, &mut Vec::new())
            .expect_err("the lock is a directory");
        assert_eq!(
            placed_under("demo/", error).location(),
            Some(&Location::new("demo/MODULE.bazel.lock"))
        );
    }

    #[test]
    fn a_moved_bazel_pin_takes_the_lock_along_or_stays_put() {
        let init_in = |dir: &str| {
            let mut words = vec!["init", "--apply", "--no-generate"];
            words.extend((!dir.is_empty()).then_some(dir));
            invocation(&words)
        };
        let [top, nested] = ["", "app"].map(|dir| {
            let scratch = dx_test_scratch::tempdir("dx-adopt-init-bazel-");
            assert_eq!(run(&init_in(dir), scratch.path()).0, 0i32, "{dir:?}");
            scratch
        });
        let current = fs::read_to_string(top.path().join(BAZEL_PIN)).expect("bazel pin");
        for (dir, pin, locked, bazelisk, exit, refreshes, error) in [
            ("", STALE_BAZEL, true, "bazel", 0i32, true, None),
            ("app", STALE_BAZEL, true, "bazel", 0i32, true, None),
            (
                "",
                STALE_BAZEL,
                true,
                "bazel",
                1i32,
                true,
                Some("refreshing MODULE.bazel.lock failed (exit 1)"),
            ),
            (
                "",
                STALE_BAZEL,
                true,
                "missing",
                0i32,
                false,
                Some("but `bazel` is 0.0.1-dx1"),
            ),
            ("", STALE_BAZEL, false, "missing", 1i32, false, None),
            ("", "8.4.0\n", true, "missing", 1i32, false, None),
        ] {
            let case = format!("{dir:?} {pin:?} {locked} {bazelisk} {exit}");
            let scratch = if dir.is_empty() { &top } else { &nested };
            let inv = init_in(dir);
            let root = scratch.path().join(dir);
            let read = |name: &str| fs::read_to_string(root.join(name)).ok();
            fs::write(root.join(BAZEL_PIN), pin).expect("bazel pin");
            let old_lock = locked.then_some("{}\n");
            if let Some(text) = old_lock {
                fs::write(root.join(ROOT_LOCK), text).expect("lock");
            } else {
                fs::remove_file(root.join(ROOT_LOCK)).expect("no lock");
            }

            let bazels = Bazels {
                exit,
                ..Bazels::only(bazelisk)
            };
            let (code, out, err) = run_bazels(&inv, scratch.path(), &bazels);
            assert_eq!(code, i32::from(error.is_some()), "{case}: {err}");
            let pins: Vec<String> = bazels
                .refreshes
                .borrow()
                .iter()
                .map(|entry| entry.1.clone())
                .collect();
            assert_eq!(
                pins,
                vec![current.clone(); usize::from(refreshes)],
                "{case}"
            );
            if let Some(reason) = error {
                assert!(err.contains(reason), "{case}: {err}");
                assert!(err.contains(".bazelversion restored"), "{case}: {err}");
            }
            let moved = pin == STALE_BAZEL && error.is_none();
            let kept_pin = if moved { current.as_str() } else { pin };
            assert_eq!(read(BAZEL_PIN).as_deref(), Some(kept_pin), "{case}");
            let refreshed = refreshes && error.is_none();
            let kept_lock = if refreshed {
                Some(APPLIED_LOCK)
            } else {
                old_lock
            };
            assert_eq!(read(ROOT_LOCK).as_deref(), kept_lock, "{case}");
            for (name, want) in [(BAZEL_PIN, moved), (ROOT_LOCK, refreshed)] {
                let path = Path::new(dir).join(name);
                let listed = wrote(&out).iter().any(|rel| Path::new(rel) == path);
                assert_eq!(listed, want, "{case} {name}: {out}");
            }
        }
    }
}
