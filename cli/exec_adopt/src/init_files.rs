use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_adopt::scaffold::{Deployments, ScaffoldFile};
use dx_adopt::{AdoptError, Applied, FileKind, Ownership, UserPatches};
use dx_plan::args::{Agent, Ci};
use dx_shipped_configs::SHIPPED_CONFIGS;
use dx_worktree::setup;

use dx_atomic_fs::path_io::read_if_exists;
use dx_error::{DxError, Location};

use super::claude_md::State;
use super::{agents, claude_md, copilot_md, from_adopt};
use dx_adopt::CiProvider;
use dx_adopt::scaffold;
use std::io;

const ESSENTIAL: [&str; 3] = [".gitignore", "REPO.bazel", "MODULE.bazel"];

const TEMPLATE_CONFIG: &str = "djlint.toml";

const TEMPLATE_CONFIGS: [&str; 3] = [TEMPLATE_CONFIG, ".djlint.toml", ".djlintrc"];

const TEMPLATE_CONFIG_NOTE: &str = "# dx formats templates with djlint while this file is here.\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    AgentsBlock,
    ClaudeImport,
    CopilotInstructions,
    Generated,
    Hooks,
    Preset,
    Scaffold(FileKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode<'plan> {
    Create(&'plan UserPatches),
    Refresh,
}

pub(super) struct InitFile {
    pub(super) content: String,
    pub(super) essential: bool,
    pub(super) kind: Kind,
    pub(super) path: String,
}

impl InitFile {
    pub(super) fn ownership(&self) -> Ownership {
        match self.kind {
            Kind::Scaffold(kind) => match kind {
                FileKind::WriteOnce if self.path == "MODULE.bazel" => Ownership::Lines,
                FileKind::WriteOnce => Ownership::Once,
                FileKind::RepoBazel => Ownership::Lines,
                FileKind::BazelPin
                | FileKind::CiPin(_)
                | FileKind::GitlabPin
                | FileKind::DevcontainerPins => Ownership::Pin,
                FileKind::Generated => Ownership::Whole,
            },
            Kind::Preset | Kind::ClaudeImport | Kind::CopilotInstructions => Ownership::Lines,
            Kind::Generated if self.path == "BUILD.bazel" => Ownership::Block,
            Kind::Generated if dx_generate::is_config_name(&self.path) => Ownership::Extends,
            Kind::Generated => Ownership::Whole,
            Kind::Hooks => Ownership::Keys,
            Kind::AgentsBlock => Ownership::Block,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Drift {
    pub(super) absent: Vec<String>,
    pub(super) missing: Vec<String>,
    pub(super) other: Vec<String>,
    pub(super) stale: Vec<String>,
    pub(super) unread: Vec<String>,
}

impl Drift {
    pub(super) const fn settled(&self) -> bool {
        self.missing.is_empty() && self.stale.is_empty() && self.other.is_empty()
    }

    fn unreadable(&mut self, path: &str, message: String) {
        self.unread.push(path.to_owned());
        self.other.push(message);
    }
}

fn adopt_refresh(what: &str, error: &AdoptError) -> DxError {
    let mapped = from_adopt("", error);
    mapped.reworded(format!("{what} not refreshed: {}", mapped.message()))
}

fn unparsable_notes(prefix: &str, paths: &[&str]) -> Vec<String> {
    paths
        .iter()
        .map(|path| {
            format!("{prefix}{path} is not a JSON object; fix or delete it so dx can add its hooks")
        })
        .collect()
}

fn io_refresh(what: &str, error: &io::Error) -> DxError {
    DxError::from_io(format!("{what} not refreshed: {error}"), error)
}

fn io_error(error: &io::Error) -> DxError {
    DxError::from_io(error.to_string(), error)
}

pub(super) const fn provider(ci: Ci) -> CiProvider {
    match ci {
        Ci::Github => CiProvider::Github,
        Ci::Gitlab => CiProvider::Gitlab,
        Ci::None => CiProvider::None,
    }
}

pub(super) const fn agent_paths(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Claude => &[setup::SETTINGS, claude_md::FILE],
        Agent::Codex => &[setup::CODEX.path],
        Agent::Gemini => &[setup::GEMINI.path],
        Agent::Copilot => &[copilot_md::FILE, setup::COPILOT.path],
    }
}

pub(super) fn plan(
    root: &Path,
    module: &str,
    fresh: bool,
    agents: &[Agent],
) -> Result<Vec<InitFile>, AdoptError> {
    plan_for(root, module, fresh, agents, None, Deployments::Absent)
}

pub(super) fn plan_for(
    root: &Path,
    module: &str,
    fresh: bool,
    agents: &[Agent],
    ci: Option<Ci>,
    deployments: Deployments,
) -> Result<Vec<InitFile>, AdoptError> {
    let selected: Vec<&str> = agents
        .iter()
        .flat_map(|agent| agent_paths(*agent).iter().copied())
        .collect();
    let wanted = |path: &str| selected.contains(&path) || root.join(path).exists();
    let mut scaffold = dx_adopt::plan_init_files_at(root, module, ci.map(provider), deployments)?;
    if fresh {
        scaffold.insert(0, dx_adopt::fresh_module_file(module));
    }
    let mut entries: Vec<(String, String, Kind)> = scaffold
        .into_iter()
        .map(|file| (file.path, file.content, Kind::Scaffold(file.kind)))
        .collect();
    entries.extend(
        dx_adopt::preset_files()
            .into_iter()
            .map(|(path, content)| (path, content, Kind::Preset)),
    );
    entries.extend(
        setup::HOOK_FILES
            .iter()
            .filter(|file| wanted(file.path))
            .map(|file| {
                (
                    file.path.to_owned(),
                    setup::settings_text(file),
                    Kind::Hooks,
                )
            }),
    );
    let families = detected(root, &BTreeMap::new())
        .map_err(|error| AdoptError::Generate {
            detail: error.in_workspace(root),
        })?
        .families;
    entries.push((
        agents::FILE.to_owned(),
        agents::block(&families),
        Kind::AgentsBlock,
    ));
    if wanted(claude_md::FILE) {
        entries.push((
            claude_md::FILE.to_owned(),
            format!("@{}\n", agents::FILE),
            Kind::ClaudeImport,
        ));
    }
    if wanted(copilot_md::FILE) {
        entries.push((
            copilot_md::FILE.to_owned(),
            copilot_md::BLOCK.to_owned(),
            Kind::CopilotInstructions,
        ));
    }
    if fresh && wants_template_config(root)? {
        entries.push((
            TEMPLATE_CONFIG.to_owned(),
            template_config_text(),
            Kind::Scaffold(FileKind::WriteOnce),
        ));
    }
    let mut planned: BTreeMap<String, String> = BTreeMap::new();
    for (path, content, _) in entries.iter().rev() {
        let _first = planned.insert(path.clone(), content.clone());
    }
    let generated = generated(root, &planned)?.into_iter().map(|(path, bytes)| {
        let content = String::from_utf8_lossy(&bytes).into_owned();
        (path, content, Kind::Generated)
    });
    let mut files: Vec<InitFile> = Vec::new();
    for (path, content, kind) in generated.chain(entries) {
        if files.iter().all(|file| file.path != path) {
            let essential = ESSENTIAL.contains(&path.as_str()) || selected.contains(&path.as_str());
            files.push(InitFile {
                content,
                essential,
                kind,
                path,
            });
        }
    }
    Ok(files)
}

fn wants_template_config(root: &Path) -> Result<bool, AdoptError> {
    if TEMPLATE_CONFIGS.iter().any(|name| root.join(name).exists()) {
        return Ok(false);
    }
    let found = detected(root, &BTreeMap::new()).map_err(|error| AdoptError::Generate {
        detail: error.in_workspace(root),
    })?;
    Ok(!found.families.contains("html_template"))
}

fn template_config_text() -> String {
    match Ownership::Once.header(TEMPLATE_CONFIG, None) {
        Some(header) => format!("{header}\n{TEMPLATE_CONFIG_NOTE}"),
        None => TEMPLATE_CONFIG_NOTE.to_owned(),
    }
}

fn generated(
    root: &Path,
    planned: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<u8>>, AdoptError> {
    dx_generate::plan_with(root, planned, SHIPPED_CONFIGS, &mut || {
        detected(root, planned)
    })
    .map_err(|error| AdoptError::Generate {
        detail: error.in_workspace(root),
    })
}

fn detected(
    root: &Path,
    planned: &BTreeMap<String, String>,
) -> Result<dx_generate::Detected, dx_generate::SyncError> {
    let mut detected = if root.is_dir() {
        dx_adopt::detected(&dx_adopt::SourceTree::changing(root))?
    } else {
        dx_generate::Detected::default()
    };
    detected
        .families
        .extend(dx_adopt::families_of(planned.keys().map(String::as_str)));
    Ok(detected)
}

pub(super) fn sync_generated(
    root: &Path,
    prefix: &str,
    applied: &mut Applied,
    notes: &mut Vec<String>,
) -> Result<(), DxError> {
    let (report, synced) = dx_adopt::SourceTree::changing(root).sync_generated(SHIPPED_CONFIGS);
    for path in report.written.iter().map(|path| format!("{prefix}{path}")) {
        if !applied.wrote.contains(&path) {
            applied.wrote.push(path);
        }
    }
    applied.wrote.extend(
        report
            .deleted
            .iter()
            .map(|path| format!("removed:{prefix}{path}")),
    );
    notes.extend(report.warnings);
    synced.map_err(|error| {
        let problem = error.in_workspace(root);
        let place = problem.location().map(|place| place.clone().under(prefix));
        DxError::failure(format!("{prefix}.dx not generated: {problem}")).with_location(place)
    })
}

pub(super) fn check_module_version(root: &Path, prefix: &str) -> Result<(), DxError> {
    match dx_adopt::module_rules_dx_version(root).map_err(|error| from_adopt(prefix, &error))? {
        Some(pinned)
            if !dx_adopt::version_pin_matches_module(&pinned, dx_adopt::MODULE_VERSION) =>
        {
            Err(DxError::failure(format!(
                "MODULE.bazel pins rules_dx {pinned}, dx is {}; run `{}`",
                dx_adopt::MODULE_VERSION,
                dx_adopt::version_move_hint(&pinned, dx_adopt::MODULE_VERSION)
            )))
        }
        _ => Ok(()),
    }
}

fn check_pin(root: &Path, prefix: &str) -> Result<(), DxError> {
    match dx_adopt::read_version_pin(root) {
        Ok(pin) if !pin.is_empty() && !dx_adopt::pin_is_valid(&pin) => Err(from_adopt(
            prefix,
            &AdoptError::InvalidVersionPin { version: pin },
        )),
        Ok(_) | Err(AdoptError::MissingVersionPin { .. }) => Ok(()),
        Err(error) => Err(from_adopt(prefix, &error)),
    }
}

pub(super) fn prefix_entry(prefix: &str, entry: &str) -> String {
    match entry.strip_prefix("removed:") {
        Some(path) => format!("removed:{prefix}{path}"),
        None => format!("{prefix}{entry}"),
    }
}

fn hook_paths(files: &[InitFile]) -> Vec<&str> {
    files
        .iter()
        .filter(|file| file.kind == Kind::Hooks)
        .map(|file| file.path.as_str())
        .collect()
}

pub(super) fn preflight(root: &Path, prefix: &str, files: &[InitFile]) -> Result<(), DxError> {
    if root.exists() && !root.is_dir() {
        return Err(DxError::failure(format!(
            "{} is not a directory",
            prefix.trim_end_matches('/')
        )));
    }
    let destinations: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    dx_adopt::preflight_destinations(root, &destinations)
        .map_err(|error| from_adopt(prefix, &error))?;
    check_pin(root, prefix)?;
    dx_adopt::preflight_preset(root).map_err(|error| from_adopt(prefix, &error))?;
    let io = |error: io::Error| io_error(&error);
    let _hooks = setup::inspect(root, &hook_paths(files)).map_err(io)?;
    let _agents = agents::planned(root, true).map_err(io)?;
    let _claude = claude_md::state(root).map_err(io)?;
    let _copilot = copilot_md::imported(root).map_err(io)?;
    Ok(())
}

pub(super) fn apply(
    root: &Path,
    prefix: &str,
    files: &[InitFile],
    mode: Mode<'_>,
    applied: &mut Applied,
    notes: &mut Vec<String>,
) -> Result<(), DxError> {
    check_module_version(root, prefix)?;
    let has = |wanted: fn(&Kind) -> bool| files.iter().any(|file| wanted(&file.kind));
    let module = match mode {
        Mode::Create(module) => module,
        Mode::Refresh => return refresh(root, prefix, files, applied, notes),
    };
    let prefixed = |paths: Vec<String>| paths.into_iter().map(|path| format!("{prefix}{path}"));
    let scaffold: Vec<ScaffoldFile> = files
        .iter()
        .filter_map(|file| match file.kind {
            Kind::Scaffold(kind) => Some(ScaffoldFile {
                path: file.path.clone(),
                content: file.content.clone(),
                kind,
            }),
            Kind::Preset
            | Kind::Generated
            | Kind::Hooks
            | Kind::AgentsBlock
            | Kind::ClaudeImport
            | Kind::CopilotInstructions => None,
        })
        .collect();
    let mut own = Applied::default();
    let written = scaffold::apply_scaffold(root, &scaffold, &mut own);
    if dx_adopt::dx_config_git_ignored(root) {
        notes.push(format!(
            "{prefix}.gitignore hides generated .dx files; ignore only /.cache/dx/ so the others are committed"
        ));
    }
    report_unmergeable(root, prefix, &scaffold, &mut own.refused, notes);
    applied.wrote.extend(prefixed(own.wrote));
    applied.refused.extend(prefixed(own.refused));
    written.map_err(|error| from_adopt(prefix, &error))?;
    write_module(root, prefix, module, applied, notes)?;
    if has(|kind| *kind == Kind::Preset) {
        let mut preset = Applied::default();
        let mut preset_notes = Vec::new();
        let preset_written = dx_adopt::write_preset(root, &mut preset, &mut preset_notes);
        applied.wrote.extend(prefixed(preset.wrote));
        notes.extend(
            preset_notes
                .into_iter()
                .map(|note| format!("{prefix}{note}")),
        );
        preset_written.map_err(|error| from_adopt(prefix, &error))?;
    }
    if has(|kind| *kind == Kind::Hooks) {
        let mut outcome = setup::Outcome::default();
        let hooked = setup::apply(root, &hook_paths(files), &mut outcome);
        applied
            .wrote
            .extend(outcome.wrote.iter().map(|path| format!("{prefix}{path}")));
        notes.extend(unparsable_notes(prefix, &outcome.unparsable));
        for &(path, ref missing) in &outcome.missing {
            notes.push(format!(
                "{prefix}{path} exists; add these hooks: {}",
                missing.join("; ")
            ));
        }
        if !outcome.missing_allow.is_empty() {
            notes.push(format!(
                "{prefix}{} exists; add these permissions.allow entries: {}",
                setup::SETTINGS,
                outcome.missing_allow.join("; ")
            ));
        }
        hooked.map_err(|error| io_error(&error))?;
    }
    if has(|kind| *kind == Kind::AgentsBlock)
        && agents::write(root, true).map_err(|error| io_error(&error))?
    {
        applied.wrote.push(format!("{prefix}{}", agents::FILE));
    }
    if has(|kind| *kind == Kind::ClaudeImport)
        && claude_md::write(root).map_err(|error| io_error(&error))?
    {
        applied.wrote.push(format!("{prefix}{}", claude_md::FILE));
    }
    if has(|kind| *kind == Kind::CopilotInstructions)
        && copilot_md::write(root).map_err(|error| io_error(&error))?
    {
        applied.wrote.push(format!("{prefix}{}", copilot_md::FILE));
    }
    sync_generated(root, prefix, applied, notes)
}

fn write_module(
    root: &Path,
    prefix: &str,
    module: &UserPatches,
    applied: &mut Applied,
    notes: &mut Vec<String>,
) -> Result<(), DxError> {
    notes.extend(module.notes.iter().cloned());
    let mut wrote = Vec::new();
    let result = dx_adopt::user_patches::apply(root, module, &mut wrote);
    for path in wrote {
        let entry = prefix_entry(prefix, &path);
        if !applied.wrote.contains(&entry) {
            applied.wrote.push(entry);
        }
    }
    result.map_err(|error| from_adopt(prefix, &error))
}

fn report_unmergeable(
    root: &Path,
    prefix: &str,
    scaffold: &[ScaffoldFile],
    refused: &mut Vec<String>,
    notes: &mut Vec<String>,
) {
    refused.retain(|path| {
        let found = scaffold.iter().find(|file| file.path == *path);
        let Some(Err(error)) = found.map(|file| dx_adopt::owned_file_drift(root, file)) else {
            return true;
        };
        notes.push(format!("{prefix}{error}; the file is not updated"));
        false
    });
}

fn refresh(
    root: &Path,
    prefix: &str,
    files: &[InitFile],
    applied: &mut Applied,
    notes: &mut Vec<String>,
) -> Result<(), DxError> {
    let has = |wanted: fn(&Kind) -> bool| files.iter().any(|file| wanted(&file.kind));
    let record = |target: &mut Applied, paths: Vec<String>| {
        target
            .wrote
            .extend(paths.into_iter().map(|path| prefix_entry(prefix, &path)));
    };
    let scaffold: Vec<ScaffoldFile> = files
        .iter()
        .filter_map(|file| match file.kind {
            Kind::Scaffold(kind) => Some(ScaffoldFile {
                path: file.path.clone(),
                content: file.content.clone(),
                kind,
            }),
            Kind::Preset
            | Kind::Generated
            | Kind::Hooks
            | Kind::AgentsBlock
            | Kind::ClaudeImport
            | Kind::CopilotInstructions => None,
        })
        .collect();
    if !scaffold.is_empty() {
        let mut own = Applied::default();
        let refreshed = dx_adopt::refresh_scaffold(root, &scaffold, &mut own);
        record(applied, own.wrote);
        refreshed.map_err(|error| adopt_refresh("editor and CI files", &error))?;
        report_unmergeable(root, prefix, &scaffold, &mut own.refused, notes);
    }
    if has(|kind| *kind == Kind::Hooks) {
        let mut outcome = setup::Outcome::default();
        let refreshed = setup::refresh(root, &mut outcome);
        notes.extend(unparsable_notes(prefix, &outcome.unparsable));
        record(applied, outcome.wrote);
        refreshed.map_err(|error| io_refresh("hooks", &error))?;
    }
    if has(|kind| *kind == Kind::AgentsBlock)
        && agents::write(root, false).map_err(|error| io_refresh("AGENTS.md", &error))?
    {
        record(applied, vec![agents::FILE.to_owned()]);
    }
    if has(|kind| *kind == Kind::ClaudeImport)
        && claude_md::refresh(root).map_err(|error| io_refresh("CLAUDE.md", &error))?
    {
        record(applied, vec![claude_md::FILE.to_owned()]);
    }
    if has(|kind| *kind == Kind::CopilotInstructions)
        && copilot_md::refresh(root).map_err(|error| io_refresh(copilot_md::FILE, &error))?
    {
        record(applied, vec![copilot_md::FILE.to_owned()]);
    }
    if has_generated(root, files) {
        sync_generated(root, prefix, applied, notes)?;
    }
    Ok(())
}

pub(super) fn has_generated(root: &Path, files: &[InitFile]) -> bool {
    files.iter().any(|file| {
        file.kind == Kind::Generated && file.path != "BUILD.bazel" && root.join(&file.path).exists()
    })
}

pub(super) fn refreshable(root: &Path, file: &InitFile) -> bool {
    root.join(&file.path).exists()
        && file.kind != Kind::Scaffold(FileKind::WriteOnce)
        && file.path != "MODULE.bazel"
}

pub(super) fn named(list: &[String], path: &str) -> bool {
    list.iter().any(|entry| {
        entry == path
            || entry
                .strip_prefix(path)
                .is_some_and(|rest| rest.starts_with(' '))
    })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Writes {
    pub(super) changed: BTreeSet<String>,
    pub(super) created: BTreeSet<String>,
    pub(super) removed: BTreeSet<String>,
}

pub(super) fn writes(
    root: &Path,
    prefix: &str,
    files: &[InitFile],
    module: &UserPatches,
) -> Result<Writes, DxError> {
    let drift = drift(root, prefix, files);
    let hooks = setup::inspect(root, &hook_paths(files)).map_err(|error| io_error(&error))?;
    let planned = files
        .iter()
        .filter(|file| file.kind != Kind::Generated)
        .map(|file| (file.path.clone(), file.content.clone()))
        .collect();
    let synced = dx_generate::plan_changes(root, &planned, SHIPPED_CONFIGS, &mut || {
        detected(root, &planned)
    })
    .map_err(|error| {
        let detail = error.in_workspace(root);
        from_adopt(prefix, &AdoptError::Generate { detail })
    })?;
    let mut writes = Writes {
        changed: files
            .iter()
            .filter(|file| file.kind != Kind::Hooks && named(&drift.stale, &file.path))
            .map(|file| file.path.clone())
            .chain(hooks.mergeable.into_iter().map(str::to_owned))
            .collect(),
        created: drift.missing.into_iter().chain(drift.absent).collect(),
        removed: module
            .removals
            .iter()
            .cloned()
            .chain(synced.deleted)
            .collect(),
    };
    let edited = module.edits.iter().map(|edit| edit.path.clone());
    for path in edited.chain(synced.written) {
        let _listed = if root.join(&path).exists() {
            writes.changed.insert(path)
        } else {
            writes.created.insert(path)
        };
    }
    Ok(writes)
}

pub(super) fn drift(root: &Path, prefix: &str, files: &[InitFile]) -> Drift {
    let mut drift = Drift::default();
    let preset = dx_adopt::preset_drift(root);
    let (hooks, unread) = setup::workspace_missing(root);
    drift
        .other
        .extend(preset.other.iter().map(|note| format!("{prefix}{note}")));
    if let Some(error) = preset.unread {
        match error.location() {
            Some(place) => {
                drift.unreadable(place.file(), format!("{prefix}{}: {error}", place.file()));
            }
            None => drift.other.push(error.to_string()),
        }
    }
    for error in unread {
        let place = Location::within(root, error.path());
        drift.unreadable(place.file(), error.to_string());
    }
    for file in files {
        let path = file.path.as_str();
        if !root.join(path).exists() {
            if file.essential {
                drift.missing.push(file.path.clone());
            } else {
                drift.absent.push(file.path.clone());
            }
            continue;
        }
        match file.kind {
            Kind::Scaffold(kind) => {
                let owned = ScaffoldFile {
                    path: file.path.clone(),
                    content: file.content.clone(),
                    kind,
                };
                match dx_adopt::owned_file_drift(root, &owned) {
                    Ok(false) => {}
                    Ok(true) => drift.stale.push(file.path.clone()),
                    Err(error) => drift.unreadable(path, format!("{prefix}{error}")),
                }
            }
            Kind::Preset => {
                if preset.stale.iter().any(|stale| stale == path) {
                    drift.stale.push(file.path.clone());
                }
            }
            Kind::Generated => match read_if_exists(&root.join(path)) {
                Ok(Some(bytes)) if bytes != file.content.as_bytes() => {
                    drift.stale.push(file.path.clone());
                }
                Ok(_) => {}
                Err(error) => drift.unreadable(path, error.to_string()),
            },
            Kind::Hooks => {
                if let Some((_, lacks)) = hooks.iter().find(|entry| {
                    let hook = &entry.0;
                    *hook == path
                }) {
                    drift
                        .stale
                        .push(format!("{path} (lacks hooks: {})", lacks.join("; ")));
                }
            }
            Kind::AgentsBlock => match agents::planned(root, true) {
                Ok(None) => {}
                Ok(Some(_)) => drift.stale.push(file.path.clone()),
                Err(error) => drift.unreadable(path, format!("{prefix}{path}: {error}")),
            },
            Kind::ClaudeImport => match claude_md::state(root) {
                Ok(State::Imported | State::Linked) => {}
                Ok(State::Missing | State::Absent) => drift
                    .stale
                    .push(format!("{path} (lacks @{})", agents::FILE)),
                Err(error) => drift.unreadable(path, format!("{prefix}{path}: {error}")),
            },
            Kind::CopilotInstructions => match copilot_md::imported(root) {
                Ok(true) => {}
                Ok(false) => drift.stale.push(format!("{path} (lacks {})", agents::FILE)),
                Err(error) => drift.unreadable(path, format!("{prefix}{path}: {error}")),
            },
        }
    }
    drift
}

#[cfg(test)]
mod tests {
    use super::{plan, plan_for};
    use crate::test_support::{adopt_for_every_agent, drift_of, invocation, run};
    use dx_adopt::dependency_sets::Ecosystem;
    use dx_adopt::preset::GITIGNORE;
    use dx_plan::args::{Agent, Ci};
    use std::fs;
    use std::slice;

    const INIT_DOC: &str = include_str!("../../../docs/cli/commands/init.md");

    #[test]
    fn init_refuses_when_module_bazel_is_ahead_of_the_binary() {
        let scratch = dx_test_scratch::tempdir("dx-init-ahead-");
        let root = scratch.path();
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n",
        )
        .expect("module");
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), root);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("MODULE.bazel pins rules_dx 9.9.9"), "{err}");
    }

    #[test]
    fn everything_init_writes_is_owned_and_present() {
        let scratch = dx_test_scratch::tempdir("dx-init-owned-");
        let root = scratch.path();
        let mut files = plan(root, "my_project", true, &Agent::ALL).expect("plan");
        let (code, out, err) = run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            root,
        );
        assert_eq!(code, 0i32, "{err}");
        files.extend(plan(root, "my_project", true, &Agent::ALL).expect("plan"));
        for path in out.lines().filter_map(|line| line.strip_prefix("wrote ")) {
            assert!(files.iter().any(|file| file.path == path), "{path}");
        }
        for file in &files {
            let accounted = root.join(&file.path).exists()
                || out.contains(&file.path)
                || err.contains(&file.path);
            assert!(accounted, "{}", file.path);
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    fn fresh_init_files_start_with_their_header_where_the_format_has_comments() {
        let scratch = dx_test_scratch::tempdir("dx-init-headers-");
        let root = scratch.path();
        let files = plan(root, "my_project", true, &[]).expect("plan");
        let commentless = [
            ".bazelversion",
            ".devcontainer/devcontainer.json",
            ".vscode/settings.json",
            ".vscode/extensions.json",
        ];
        let mut headed = 0i32;
        for file in &files {
            let owned_by_scaffold = matches!(file.kind, super::Kind::Scaffold(_))
                || file.path == ".bazelrc"
                || file.path == ".gitignore";
            if !owned_by_scaffold {
                continue;
            }
            if commentless.contains(&file.path.as_str()) {
                assert!(!file.content.starts_with("# dx:"), "{}", file.path);
                continue;
            }
            let expected = file.ownership().header(&file.path, None).expect(&file.path);
            assert_eq!(
                file.content.lines().find(|line| *line != "---"),
                Some(expected.as_str()),
                "{}",
                file.path
            );
            headed += 1i32;
        }
        assert!(headed > 0i32, "no file starts with a header");
        assert!(files.iter().any(|file| file.path == "MODULE.bazel"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_new_workspace_formats_templates_only_when_it_starts_without_any() {
        let cases = [
            (None, true),
            (Some("templates/page.jinja"), false),
            (Some(".djlintrc"), false),
        ];
        for (existing, writes) in cases {
            let scratch = dx_test_scratch::tempdir("dx-init-templates-");
            let root = scratch.path();
            if let Some(path) = existing {
                let file = root.join(path);
                fs::create_dir_all(file.parent().expect("parent")).expect("folder");
                fs::write(file, "{}\n").expect("existing");
            }
            let files = plan(root, "demo", true, &[]).expect("plan");
            let written = files.iter().any(|file| file.path == super::TEMPLATE_CONFIG);
            assert_eq!(written, writes, "{existing:?}");
            scratch.close().expect("cleanup");
        }
    }

    #[test]
    fn a_workspace_with_only_the_fresh_files_is_still_fresh() {
        let scratch = dx_test_scratch::tempdir("dx-init-headers-fresh-");
        let root = scratch.path();
        let files = plan(root, "demo", true, &[]).expect("plan");
        for path in ["MODULE.bazel", ".bazelversion"] {
            let file = files.iter().find(|file| file.path == path).expect(path);
            fs::write(root.join(path), &file.content).expect(path);
        }
        assert!(dx_adopt::is_fresh_dir(root));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn init_writes_no_audit_files_and_keeps_an_existing_licenses_toml() {
        let scratch = dx_test_scratch::tempdir("dx-init-audit-");
        let root = scratch.path();
        fs::write(root.join("license.toml"), "[policy]\nblocked = []\n").expect("licenses");
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), root);
        assert_eq!(code, 0i32, "{err}");
        assert!(!root.join("security.toml").exists());
        assert!(!root.join(".dx/config/licenses").exists());
        assert!(!root.join(".dx/config/security").exists());
        let licenses = fs::read_to_string(root.join("license.toml")).expect("licenses");
        assert_eq!(licenses, "[policy]\nblocked = []\n");
        assert!(!err.contains("existing config kept"), "{err}");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn init_keeps_hand_written_files_after_a_fresh_init() {
        let scratch = dx_test_scratch::tempdir("dx-init-headers-keep-");
        let root = scratch.path();
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), root);
        assert_eq!(code, 0i32, "{err}");
        let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("ci");

        let other = dx_test_scratch::tempdir("dx-init-headers-hand-");
        let root_2 = other.path();
        fs::write(root_2.join("main.rs"), "fn main() {}\n").expect("source");
        fs::write(root_2.join(".editorconfig"), "root = true\n").expect("editorconfig");
        fs::write(root_2.join(".gitignore"), "target/\n").expect("gitignore");
        fs::create_dir_all(root_2.join(".github/workflows")).expect("workflows");
        let header = "# dx: yours, except the rules_dx pin\n";
        let hand = ci.replacen(header, "", 1);
        assert_ne!(hand, ci);
        fs::write(root_2.join(".github/workflows/ci.yml"), &hand).expect("ci");
        let (code_2, _out_2, err_2) = run(&invocation(&["init", "--apply"]), root_2);
        assert_eq!(code_2, 0i32, "{err_2}");
        let read = |path: &str| fs::read_to_string(root_2.join(path)).expect(path);
        assert_eq!(read(".editorconfig"), "root = true\n");
        assert!(read(".gitignore").starts_with("target/\n"));
        assert!(!read(".gitignore").contains("dx: yours"));
        assert_eq!(read(".github/workflows/ci.yml"), hand);
        let drift = drift_of(root_2);
        for path in [".editorconfig", ".gitignore", ".github/workflows/ci.yml"] {
            assert!(!drift.stale.iter().any(|stale| stale == path), "{path}");
        }
        other.close().expect("cleanup");
        scratch.close().expect("cleanup");
    }

    fn doc_rows() -> Vec<(Vec<String>, String)> {
        let table = INIT_DOC
            .split("## Fixed file set")
            .nth(1)
            .and_then(|rest| rest.split("\n## ").next())
            .expect("fixed file set section");
        table
            .lines()
            .filter(|line| line.starts_with("| `"))
            .map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
                let paths = cells[1]
                    .split('`')
                    .skip(1)
                    .step_by(2)
                    .map(str::to_owned)
                    .collect();
                (paths, cells[2].to_owned())
            })
            .collect()
    }

    #[test]
    fn init_doc_has_one_row_per_planned_file_with_the_ownership_label() {
        let scratch = dx_test_scratch::tempdir("dx-init-doc-rows-");
        let root = scratch.path();
        fs::write(root.join("app.py"), "print(1)\n").expect("source");
        fs::create_dir_all(root.join("pkg")).expect("pkg");
        fs::write(
            root.join("pkg/BUILD.bazel"),
            "load(\"@rules_dx//deploy:defs.bzl\", \"deployment\")\n\ndeployment(name = \"app\")\n",
        )
        .expect("build");
        fs::write(
            root.join("security.toml"),
            "#:schema ./.dx/schema/security.schema.json\n",
        )
        .expect("security");
        let rows = doc_rows();
        let planned = |ci| {
            plan_for(
                root,
                "my_project",
                true,
                &Agent::ALL,
                ci,
                super::Deployments::InBuildFiles,
            )
            .expect("plan")
        };
        let mut files = planned(None);
        for file in planned(Some(Ci::Gitlab)) {
            if !files.iter().any(|known| known.path == file.path) {
                files.push(file);
            }
        }
        for file in &files {
            let matching: Vec<&String> = rows
                .iter()
                .filter(|entry| {
                    let paths = &entry.0;
                    paths.iter().any(|path| {
                        *path == file.path
                            || (path.ends_with('/') && file.path.starts_with(path.as_str()))
                    })
                })
                .map(|entry| &entry.1)
                .collect();
            assert_eq!(matching.len(), 1, "{}: rows {matching:?}", file.path);
            assert_eq!(
                matching[0].as_str(),
                file.ownership().label(),
                "{}",
                file.path
            );
        }
        for entry in &rows {
            let paths = &entry.0;
            for path in paths {
                assert!(
                    files.iter().any(|file| file.path == *path
                        || (path.ends_with('/') && file.path.starts_with(path.as_str()))),
                    "row {path} is not planned"
                );
            }
        }
    }

    #[test]
    fn init_doc_describes_every_ownership_label() {
        for ownership in dx_adopt::Ownership::ALL {
            let entry = format!("- `{}`: ", ownership.label());
            assert!(INIT_DOC.contains(&entry), "{}", ownership.label());
        }
    }

    #[test]
    fn every_planned_file_has_content() {
        let scratch = dx_test_scratch::tempdir("dx-init-owned-content-");
        for file in plan(scratch.path(), "my_project", true, &Agent::ALL).expect("plan") {
            assert!(!file.content.is_empty(), "{}", file.path);
        }
    }

    #[test]
    fn each_path_is_listed_once() {
        let scratch = dx_test_scratch::tempdir("dx-init-owned-once-");
        let files = plan(scratch.path(), "my_project", true, &Agent::ALL).expect("plan");
        let mut paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        paths.sort_unstable();
        let count = paths.len();
        paths.dedup();
        assert_eq!(paths.len(), count);
        assert!(
            files
                .iter()
                .filter(|file| file.path == ".gitignore")
                .count()
                <= 1
        );
    }

    #[test]
    fn apply_writes_the_owned_list_and_check_and_status_accept_it() {
        let scratch = dx_test_scratch::tempdir("dx-init-owned-equal-");
        let root = scratch.path();
        let owned = || {
            plan(root, "my_project", true, &Agent::ALL)
                .expect("plan")
                .into_iter()
                .map(|file| file.path)
        };
        let mut owned_paths: Vec<String> = owned().collect();
        let (code, out, err) = run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            root,
        );
        assert_eq!(code, 0i32, "{err}");
        owned_paths.extend(owned());
        owned_paths.sort();
        owned_paths.dedup();
        let mut wrote: Vec<String> = out
            .lines()
            .filter_map(|line| line.strip_prefix("wrote "))
            .map(str::to_owned)
            .collect();
        wrote.sort();
        owned_paths.sort();
        assert_eq!(wrote, owned_paths);
        assert_eq!(drift_of(root), super::Drift::default());
        let (code_3, out_2, err_3) = run(&invocation(&["init"]), root);
        assert_eq!(code_3, 0i32, "{err_3}");
        assert!(out_2.contains("init current"), "{out_2}");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn apply_wires_the_root_lock_files_once() {
        let scratch = dx_test_scratch::tempdir("dx-init-lock-hubs-");
        let root = scratch.path();
        fs::write(root.join("MODULE.bazel"), "module(name = \"app\")\n").expect("write");
        let npm = Ecosystem::Npm;
        let lock = npm.lockfiles()[0].as_str();
        fs::write(root.join(lock), "").expect("write");
        fs::write(
            root.join(npm.manifest_name()),
            "{\"dependencies\":{\"left-pad\":\"1.3.0\"}}",
        )
        .expect("write");
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), root);
        assert_eq!(code, 0i32, "{err}");
        let module = fs::read_to_string(root.join("MODULE.bazel")).expect("read");
        let parsed = dx_module_bazel::ModuleFile::parse(&module)
            .unwrap_or_else(|error| panic!("{error}: {module}"));
        let wired: Vec<Option<&str>> = parsed
            .npm_translate_locks()
            .expect("npm locks")
            .iter()
            .map(|translate| translate.pnpm_lock)
            .collect();
        assert_eq!(wired, [Some(format!("//:{lock}").as_str())], "{module}");
        let (code_4, _out_3, err_4) = run(&invocation(&["init", "--apply"]), root);
        assert_eq!(code_4, 0i32, "{err_4}");
        let again = fs::read_to_string(root.join("MODULE.bazel")).expect("read");
        assert_eq!(again, module);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn apply_adds_no_family_module_for_a_shell_workspace() {
        let scratch = dx_test_scratch::tempdir("dx-init-family-deps-");
        let root = scratch.path();
        let module = format!(
            "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"{}\")\n",
            dx_adopt::MODULE_VERSION
        );
        fs::write(root.join("MODULE.bazel"), module).expect("write");
        fs::write(root.join("app.sh"), "").expect("write");
        let (code, _out, err) = run(&invocation(&["init", "--apply"]), root);
        assert_eq!(code, 0i32, "{err}");
        let after = fs::read_to_string(root.join("MODULE.bazel")).expect("read");
        assert!(!after.contains("rules_dx_"), "{after}");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn drift_in_an_empty_dir_is_owned() {
        let scratch = dx_test_scratch::tempdir("dx-init-owned-drift-");
        let root = scratch.path();
        let files = plan(root, "my_project", true, &Agent::ALL).expect("plan");
        for path in drift_of(root).missing {
            assert!(files.iter().any(|file| file.path == path), "{path}");
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_removed_planned_file_is_missing_only_when_essential() {
        let scratch = dx_test_scratch::tempdir("dx-init-planned-removed-");
        let root = scratch.path();
        adopt_for_every_agent(root);
        let files = plan(root, "my_project", true, &Agent::ALL).expect("plan");
        for file in &files {
            let full = root.join(&file.path);
            let Ok(kept) = fs::read(&full) else {
                continue;
            };
            let mode = fs::metadata(&full).expect("metadata").permissions();
            fs::remove_file(&full).expect("remove");
            let drift = super::drift(root, "", slice::from_ref(file));
            assert_eq!(
                drift.missing.contains(&file.path),
                file.essential,
                "{}",
                file.path
            );
            assert_eq!(
                drift.absent.contains(&file.path),
                !file.essential,
                "{}",
                file.path
            );
            if file.path != "MODULE.bazel" {
                let (code_5, _out_4, _err) = run(
                    &invocation(&["init", "--agents=claude,codex,gemini,copilot"]),
                    root,
                );
                assert_eq!(code_5 == 0i32, !file.essential, "{}", file.path);
            }
            fs::write(&full, kept).expect("restore");
            fs::set_permissions(&full, mode).expect("mode");
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    fn removing_an_owned_file_after_init_is_reported_missing() {
        let scratch = dx_test_scratch::tempdir("dx-init-owned-removed-");
        let root = scratch.path();
        adopt_for_every_agent(root);
        let paths = vec![GITIGNORE.to_owned()];
        let files = plan(root, "my_project", true, &Agent::ALL).expect("plan");
        for path in paths {
            assert!(files.iter().any(|file| file.path == path), "{path}");
            let full = root.join(&path);
            let kept = fs::read(&full).expect("read");
            fs::remove_file(&full).expect("remove");
            assert!(drift_of(root).missing.contains(&path), "{path}");
            fs::write(&full, kept).expect("restore");
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    fn init_on_an_empty_directory_writes_no_override_files() {
        let scratch = dx_test_scratch::tempdir("dx-init-no-overrides-");
        let root = scratch.path();
        let (code, out, err) = run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            root,
        );
        assert_eq!(code, 0i32, "{err}");
        assert!(!out.contains("third_party/rules_dx"), "{out}");
        assert!(!root.join("third_party/rules_dx").exists());
        if let Ok(module) = fs::read_to_string(root.join("MODULE.bazel")) {
            let parsed = dx_module_bazel::ModuleFile::parse(&module)
                .unwrap_or_else(|error| panic!("{error}: {module}"));
            assert_eq!(parsed.calls_named("include").count(), 0, "{module}");
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    fn drift_names_each_owned_gap() {
        let scratch = dx_test_scratch::tempdir("dx-init-owned-gaps-");
        let root = scratch.path();
        adopt_for_every_agent(root);
        assert_eq!(drift_of(root), super::Drift::default());
        fs::write(root.join("REPO.bazel"), "repo()\n").expect("ignore");
        fs::write(root.join("AGENTS.md"), "# Mine\n").expect("agents");
        fs::write(root.join("CLAUDE.md"), "# Mine\n").expect("claude");
        let path = dx_adopt::preset_paths().remove(0);
        fs::write(root.join(&path), "changed\n").expect("preset");
        let generated: Vec<String> = plan(root, "my_project", false, &Agent::ALL)
            .expect("plan")
            .into_iter()
            .filter(|file| file.kind == super::Kind::Generated)
            .map(|file| file.path)
            .collect();
        assert!(!generated.is_empty(), "{path}");
        for file in &generated {
            fs::write(root.join(file), "changed\n").expect("generated");
        }
        let drift = drift_of(root);
        for file in &generated {
            assert!(drift.stale.contains(file), "{file}: {drift:?}");
        }
        let stale = drift.stale.join("\n");
        for want in ["REPO.bazel", "AGENTS.md", "lacks @AGENTS.md", path.as_str()] {
            assert!(stale.contains(want), "{want}: {stale}");
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    fn edited_vscode_settings_are_not_drift() {
        let scratch = dx_test_scratch::tempdir("dx-init-owned-vscode-");
        let root = scratch.path();
        fs::write(root.join("main.rs"), "fn main() {}\n").expect("source");
        let (code, _out, err) = run(
            &invocation(&["init", "--apply", "--agents=claude,codex,gemini,copilot"]),
            root,
        );
        assert_eq!(code, 0i32, "{err}");
        let path = root.join(".vscode/settings.json");
        fs::write(&path, "{\"rust-analyzer.check.overrideCommand\": 1}\n").expect("write");
        assert_eq!(drift_of(root), super::Drift::default());
        scratch.close().expect("cleanup");
    }
}
