use std::io::Write;
use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};
use dx_adopt::preset::BAZELRC;
use dx_adopt::{AdoptError, SourceTree};
use dx_atomic_fs::path_io::{read_file_if_exists, read_to_string_if_exists};
use dx_code_manifests::Content;
use dx_ecosystems::name_matches;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::{
    check_stdout_write, emit_built, emit_event, emit_started, report_dx_error,
};
use dx_exec_core::module_graph;
use dx_exec_reports::lock_tools::{self, Resolver};
use dx_families::{Hub, Import, Unlocked};
use dx_import::{Attributes, Imported};
use dx_module_bazel::{
    MODULE_BAZEL, ModuleFile, RULES_DX, compare_module_versions, rules_dx_repo_of,
};
use dx_output::{
    FileWrite, FinishedCounts, NoticeEvent, OutputMode, command_finished, notice_event,
    write_stderr, written_value,
};
use dx_plan::args::Invocation;
use dx_plan::resolve::QueryRunner;
use dx_process::{Runner, redact_url_credentials};
use dx_process_core::owned_dir::OwnedDir;
use dx_process_core::state_loss;
use dx_update::backend;
use serde_json::Value;
use std::env;
use std::fs;
use std::io;

use super::summaries_suppressed;

pub struct ImportEnv<'input> {
    pub attributes: &'input mut Attributes,
    pub err: &'input mut dyn Write,
    pub out: &'input mut dyn Write,
    pub query_runner: &'input dyn QueryRunner,
    pub root: &'input Path,
    pub runner: &'input dyn Runner,
}

impl std::fmt::Debug for ImportEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportEnv")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Adapters<'lang> {
    hubs: &'lang [Hub],
    modules: &'lang [Import],
}

impl Adapters<'static> {
    pub(super) fn shipped() -> Self {
        Self {
            hubs: dx_families::hubs(),
            modules: dx_families::module_imports(),
        }
    }
}

struct Found<'hub> {
    files: Vec<String>,
    lock: Option<&'hub str>,
    manifest: String,
    renamed: Vec<String>,
    tool: &'hub str,
}

impl Found<'_> {
    fn target(&self) -> &str {
        self.lock.unwrap_or(&self.manifest)
    }
}

fn base(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn kept_as(file: &str) -> String {
    format!("{file}.old")
}

fn free_to_keep(root: &Path, files: &[String]) -> Result<(), String> {
    files
        .iter()
        .map(|file| kept_as(file))
        .find(|kept| fs::symlink_metadata(root.join(kept)).is_ok())
        .map_or(Ok(()), |kept| {
            Err(format!("{kept} exists; move or delete it first"))
        })
}

fn read_file(root: &Path, file: &str) -> Result<Vec<u8>, DxError> {
    fs::read(root.join(file))
        .map_err(|error| DxError::infra(format!("could not read {file}: {error}")))
}

fn content(root: &Path, hub: &Hub, file: &str) -> Result<Content, DxError> {
    Ok(dx_code_manifests::content(
        &hub.ecosystem,
        &read_file(root, file)?,
    ))
}

fn names_dependencies(root: &Path, hub: &Hub, file: &str) -> Result<bool, DxError> {
    Ok(hub.ecosystem != "powershell" || dx_psd1::names_dependencies(file, &read_file(root, file)?))
}

fn is_below(file: &str, manifest: &str) -> bool {
    file.strip_suffix(base(file)).is_some_and(|dir| {
        manifest
            .strip_suffix(base(manifest))
            .is_some_and(|owned| dir.starts_with(owned))
    })
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn has_manifest(root: &Path, hub: &Hub, lock: &str) -> Result<bool, DxError> {
    let manifest = root.join(folder(lock)).join(base(&hub.manifest));
    manifest
        .try_exists()
        .map_err(|error| DxError::infra(format!("could not read {}: {error}", manifest.display())))
}

fn lists_workspaces(root: &Path, unlocked: &Unlocked, file: &str) -> Result<bool, DxError> {
    if root.join(folder(file)).join(&unlocked.not_beside).is_file() {
        return Ok(false);
    }
    let text = read_file(root, file)?;
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text);
    Ok(serde_json::from_slice::<Value>(text)
        .is_ok_and(|manifest| manifest.get(&unlocked.key).is_some()))
}

fn root_manifests(root: &Path, manifest: &str) -> Result<Vec<String>, DxError> {
    if !manifest.contains('*') {
        let there = root.join(manifest).exists();
        return Ok(there.then(|| manifest.to_owned()).into_iter().collect());
    }
    let failed = |error: io::Error| DxError::infra(format!("could not list the root: {error}"));
    let mut names = Vec::new();
    for entry in fs::read_dir(root).map_err(failed)? {
        let name = entry.map_err(failed)?.file_name();
        names.extend(
            name.to_str()
                .filter(|name| name_matches(manifest, name))
                .map(str::to_owned),
        );
    }
    names.sort();
    Ok(names)
}

fn merge(into: &mut Attributes, from: Attributes) {
    for (folder, wanted) in from {
        into.entry(folder).or_default().extend(wanted);
    }
}

#[derive(Default)]
pub(crate) struct Done {
    attributes: Attributes,
    pub(crate) failures: Vec<String>,
    pub(crate) notes: Vec<String>,
    pub(crate) wrote: Vec<(String, FileWrite)>,
}

fn found<'lang>(
    root: &Path,
    adapters: &Adapters<'lang>,
    unread: &mut Vec<String>,
) -> Result<Vec<Found<'lang>>, DxError> {
    let tree = SourceTree::settled(root);
    let mut all = found_hubs(root, &tree, adapters.hubs, unread)?;
    all.extend(found_modules(&tree, adapters.modules)?);
    Ok(all)
}

fn unread_note(root: &Path, hub: &Hub, files: &[String]) -> Option<String> {
    let first_lock = hub.lock.as_deref()?;
    let others: Vec<&str> = files
        .iter()
        .filter(|file| !name_matches(base(&hub.manifest), base(file)))
        .map(String::as_str)
        .collect();
    (!others.is_empty() && !root.join(first_lock).exists()).then(|| {
        format!(
            "{} exists, so dx did not read {}; add what it lacks with dx add",
            hub.manifest,
            others.join(", ")
        )
    })
}

fn resolves_a_graph(versions: &BTreeMap<String, String>) -> bool {
    versions.keys().any(|name| name != RULES_DX)
}

pub(super) fn reads_the_module_graph(root: &Path) -> Result<bool, AdoptError> {
    let text = read_to_string_if_exists(&root.join(MODULE_BAZEL))
        .map_err(|error| AdoptError::path_io(root, &error))?;
    Ok(text
        .and_then(|text| ModuleFile::parse(&text).ok())
        .is_some_and(|module| resolves_a_graph(&module_versions(&module))))
}

fn module_versions(module: &ModuleFile) -> BTreeMap<String, String> {
    module
        .calls_named("bazel_dep")
        .filter_map(|call| {
            Some((
                call.str("name")?.to_owned(),
                call.str("version")?.to_owned(),
            ))
        })
        .collect()
}

fn found_modules<'lang>(
    tree: &SourceTree,
    imports: &'lang [Import],
) -> Result<Vec<Found<'lang>>, DxError> {
    let mut all = Vec::new();
    for import in imports {
        let files = dx_adopt::old_formats(tree, &import.files, true)
            .map_err(|error| DxError::infra(error.to_string()))?;
        if files.is_empty() {
            continue;
        }
        all.push(Found {
            files,
            lock: None,
            manifest: MODULE_BAZEL.to_owned(),
            renamed: Vec::new(),
            tool: &import.tool,
        });
    }
    Ok(all)
}

fn found_hubs<'hub>(
    root: &Path,
    tree: &SourceTree,
    hubs: &'hub [Hub],
    unread: &mut Vec<String>,
) -> Result<Vec<Found<'hub>>, DxError> {
    let mut all = Vec::new();
    for hub in hubs {
        let Some(import) = &hub.import else {
            continue;
        };
        let lock = hub.lock.as_deref().filter(|_| import.locks);
        if lock.is_some_and(|lock| root.join(lock).exists()) {
            continue;
        }
        let mut files = Vec::new();
        let mut manifests = BTreeSet::new();
        let mut plain = Vec::new();
        let mut renamed = Vec::new();
        let mut settings = None;
        for file in dx_adopt::old_formats(tree, &import.files, import.together)
            .map_err(|error| DxError::infra(error.to_string()))?
        {
            if !name_matches(base(&hub.manifest), base(&file)) {
                if names_dependencies(root, hub, &file)?
                    && (lock.is_none() || has_manifest(root, hub, &file)?)
                {
                    files.push(file);
                }
                continue;
            }
            if let Some(unlocked) = &import.unlocked {
                if lists_workspaces(root, unlocked, &file)? {
                    let _new = manifests.insert(file.clone());
                    files.push(file);
                }
                continue;
            }
            match content(root, hub, &file)? {
                Content::Code => {
                    renamed.push(file.clone());
                    files.push(file);
                }
                Content::Plain => plain.push(file),
                Content::Settings if file == hub.manifest => settings = Some(file),
                Content::Settings => {}
            }
        }
        let mut keeps_manifest = false;
        files.retain(|file| {
            let mut above = plain.iter().filter(|manifest| is_below(file, manifest));
            let Some(first) = above.next() else {
                return true;
            };
            let carries = *first == hub.manifest
                && above.next().is_none()
                && import
                    .settings_in
                    .iter()
                    .any(|pattern| name_matches(pattern, base(file)));
            keeps_manifest |= carries;
            carries
        });
        keeps_manifest |= root.join(&hub.manifest).is_file()
            && hub
                .lock
                .as_deref()
                .is_some_and(|resolved| !root.join(resolved).exists())
            && files.iter().any(|file| {
                import
                    .settings_in
                    .iter()
                    .any(|pattern| name_matches(pattern, base(file)))
            });
        renamed.retain(|file| files.contains(file));
        if files.is_empty() {
            continue;
        }
        if let Some(file) = settings {
            renamed.push(file.clone());
            files.push(file);
            files.sort();
        }
        if keeps_manifest {
            files.push(hub.manifest.clone());
            files.sort();
        }
        let all_files = files.clone();
        files.retain(|file| {
            !manifests.contains(file)
                || !all_files
                    .iter()
                    .any(|other| file != other && is_below(file, other))
        });
        let there = root_manifests(root, &hub.manifest)?;
        for name in &there {
            let is_old = import
                .files
                .iter()
                .any(|pattern| name_matches(pattern, name));
            if is_old && !renamed.contains(name) && content(root, hub, name)? == Content::Code {
                renamed.push(name.clone());
                files.push(name.clone());
                files.sort();
            }
        }
        if lock.is_none() && !keeps_manifest && there.iter().any(|name| !renamed.contains(name)) {
            unread.extend(unread_note(root, hub, &files));
            continue;
        }
        let Some(first) = files.first() else {
            continue;
        };
        let manifest = if hub.manifest.contains('*') {
            there
                .first()
                .map(String::as_str)
                .or_else(|| Some(base(first)).filter(|name| name_matches(&hub.manifest, name)))
                .unwrap_or(&hub.manifest)
        } else {
            &hub.manifest
        };
        all.push(Found {
            manifest: manifest.to_owned(),
            files,
            lock,
            renamed,
            tool: &import.tool,
        });
    }
    Ok(all)
}

pub(super) fn planned(
    root: &Path,
    prefix: &str,
    adapters: &Adapters<'_>,
) -> Result<Vec<String>, DxError> {
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let named = |path: &str| format!("{prefix}{path}");
    Ok(found(root, adapters, &mut Vec::new())?
        .iter()
        .map(|import| {
            let files: Vec<String> = import.files.iter().map(|file| named(file)).collect();
            let renamed: Vec<String> = import
                .renamed
                .iter()
                .map(|file| format!("; {} becomes {}", named(file), named(&kept_as(file))))
                .collect();
            format!(
                "would import {} into {}{}",
                files.join(", "),
                named(import.target()),
                renamed.concat()
            )
        })
        .collect())
}

#[must_use]
pub fn execute_import(invocation: &Invocation, env: ImportEnv<'_>) -> i32 {
    import_with(invocation, env, &Adapters::shipped())
}

fn import_with(invocation: &Invocation, env: ImportEnv<'_>, adapters: &Adapters<'_>) -> i32 {
    let ImportEnv {
        attributes,
        err,
        out,
        query_runner,
        root,
        runner,
    } = env;
    let json = invocation.output == OutputMode::Json;
    if json && let Err(exit) = emit_started(invocation, out) {
        return exit;
    }
    let mut done = Done::default();
    let imports = match found(root, adapters, &mut done.notes) {
        Ok(imports) => imports,
        Err(error) => {
            return report_dx_error(invocation.output, out, err, ErrorCode::InitFailed, &error);
        }
    };
    let head = invocation.bazel_head().with_options(Vec::new());
    let graph = Graph {
        head: &head,
        query_runner,
    };
    match done.raise_modules(root, &graph, !imports.is_empty()) {
        Ok(()) if imports.is_empty() => {}
        Ok(()) => done.run(invocation, root, runner, &graph, &imports),
        Err(error) if imports.is_empty() => done.failures.push(error),
        Err(error) => done.failures.push(format!("nothing is imported: {error}")),
    }
    merge(attributes, std::mem::take(&mut done.attributes));
    done.report(invocation, out, err)
}

#[derive(Default)]
struct Placed {
    created: Vec<String>,
    renamed: Vec<String>,
}

impl Placed {
    fn undo(&self, root: &Path) -> Result<(), String> {
        for rel in &self.created {
            fs::remove_file(root.join(rel))
                .map_err(|error| format!("could not remove {rel}: {error}"))?;
        }
        for file in &self.renamed {
            let kept = kept_as(file);
            fs::rename(root.join(&kept), root.join(file))
                .map_err(|error| format!("could not move {kept} back to {file}: {error}"))?;
        }
        Ok(())
    }
}

const USER_IMPORT: &str = "try-import %workspace%/user.bazelrc";

fn with_lines(before: &str, lines: &[String]) -> Option<String> {
    let missing: String = lines
        .iter()
        .filter(|line| !before.lines().any(|had| had.trim() == line.as_str()))
        .flat_map(|line| [line.as_str(), "\n"])
        .collect();
    if missing.is_empty() {
        return None;
    }
    let at = before.find(USER_IMPORT).unwrap_or(before.len());
    let (head, tail) = before.split_at(at);
    let break_before = if head.is_empty() || head.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    Some(format!("{head}{break_before}{missing}{tail}"))
}

impl Done {
    fn keep(
        &mut self,
        root: &Path,
        found: &Found<'_>,
        imported: &Imported,
        graph: &Graph<'_>,
    ) -> Result<(), String> {
        let path = root.join(MODULE_BAZEL);
        let module =
            read_file_if_exists(&path).map_err(|error| format!("{MODULE_BAZEL}: {error}"))?;
        let (notes, wrote) = (self.notes.len(), self.wrote.len());
        let mut placed = Placed::default();
        let Err(detail) = self.change(root, found, imported, graph, &mut placed) else {
            return Ok(());
        };
        self.notes.truncate(notes);
        self.wrote.truncate(wrote);
        let restored = placed.undo(root).and_then(|()| {
            module.map_or(Ok(()), |before| {
                dx_atomic_fs::write_user_file(&path, &before)
                    .map_err(|error| format!("could not restore {MODULE_BAZEL}: {error}"))
            })
        });
        Err(restored.map_or_else(
            |blocked| format!("{detail}; {blocked}"),
            |()| detail.clone(),
        ))
    }

    fn change(
        &mut self,
        root: &Path,
        found: &Found<'_>,
        imported: &Imported,
        graph: &Graph<'_>,
        placed: &mut Placed,
    ) -> Result<(), String> {
        if !(imported.manifest.is_empty() && imported.extra.is_empty() && imported.files.is_empty())
        {
            self.place(root, found, imported, placed)?;
        }
        if !imported.modules.is_empty() {
            self.add_modules(root, graph, &imported.modules)?;
        }
        if !imported.toolchains.is_empty() {
            self.add_toolchains(root, &imported.toolchains)?;
        }
        if !imported.repositories.is_empty() {
            self.add_repositories(root, &imported.repositories)?;
        }
        if !imported.bazelrc.is_empty() {
            self.add_bazelrc(root, &imported.bazelrc)?;
        }
        merge(&mut self.attributes, imported.attributes.clone());
        self.notes.extend(
            imported
                .unmoved
                .iter()
                .map(|note| redact_url_credentials(&note.to_string())),
        );
        Ok(())
    }

    fn add_modules(
        &mut self,
        root: &Path,
        graph: &Graph<'_>,
        wanted: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let path = root.join(MODULE_BAZEL);
        let failed = |error: String| format!("{MODULE_BAZEL}: {error}");
        let before = fs::read_to_string(&path).map_err(|error| failed(error.to_string()))?;
        let edited = |module: Result<String, dx_module_bazel::ModuleError>| {
            module
                .and_then(|text| ModuleFile::parse(&text))
                .map_err(|error| failed(error.to_string()))
        };
        let write = |text: &str| {
            dx_atomic_fs::write_user_file(&path, text.as_bytes())
                .map_err(|error| failed(error.to_string()))
        };
        let mut module = edited(Ok(before.clone()))?;
        let own = module_versions(&module);
        for (name, version) in wanted {
            if module.bazel_dep(name).is_err() {
                module = edited(module.insert_bazel_dep(name, version))?;
            } else if let Some(kept) = own
                .get(name)
                .filter(|kept| compare_module_versions(kept, version).is_lt())
            {
                self.notes.push(format!(
                    "{MODULE_BAZEL}: {name} stays at {kept}; your packages ask for {version}"
                ));
            }
        }
        if module.source() == before {
            return Ok(());
        }
        write(module.source())?;
        if let Err(error) = self.raise_modules(root, graph, false) {
            write(&before)?;
            return Err(error);
        }
        self.wrote_modules();
        Ok(())
    }

    fn add_toolchains(
        &mut self,
        root: &Path,
        wanted: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let path = root.join(MODULE_BAZEL);
        let failed = |error: String| format!("{MODULE_BAZEL}: {error}");
        let before = fs::read_to_string(&path).map_err(|error| failed(error.to_string()))?;
        let repo = rules_dx_repo_of(&before).map_err(|error| failed(error.to_string()))?;
        let mut text = before.clone();
        for (language, version) in wanted {
            let label = format!("@{repo}//{language}:extensions.bzl");
            if before.contains(&label) {
                self.notes.push(format!(
                    "{MODULE_BAZEL}: your build asks for {language} {version}; set it in `{language}.toolchain` if you need it"
                ));
                continue;
            }
            text = format!(
                "{text}\n{language} = use_extension(\"{label}\", \"{language}\")\n{language}.toolchain({language}_version = \"{version}\")\n"
            );
        }
        if text == before {
            return Ok(());
        }
        let module = ModuleFile::parse(&text).map_err(|error| failed(error.to_string()))?;
        dx_atomic_fs::write_user_file(&path, module.source().as_bytes())
            .map_err(|error| failed(error.to_string()))?;
        self.wrote_modules();
        Ok(())
    }

    fn raise_modules(
        &mut self,
        root: &Path,
        graph: &Graph<'_>,
        importing: bool,
    ) -> Result<(), String> {
        let path = root.join(MODULE_BAZEL);
        let failed = |error: String| format!("{MODULE_BAZEL}: {error}");
        let before = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(failed(error.to_string())),
        };
        let edited = |module: Result<String, dx_module_bazel::ModuleError>| {
            module
                .and_then(|text| ModuleFile::parse(&text))
                .map_err(|error| failed(error.to_string()))
        };
        let mut module = edited(Ok(before.clone()))?;
        let own = module_versions(&module);
        if !importing && !resolves_a_graph(&own) {
            return Ok(());
        }
        let resolved = graph.versions(root)?;
        let mut notes = Vec::new();
        for (name, version) in own {
            if let Some(needed) = resolved
                .get(&name)
                .filter(|needed| !needed.is_empty() && **needed != version)
            {
                module = edited(module.set_bazel_dep_version(&name, needed))?;
                notes.push(format!(
                    "{MODULE_BAZEL}: {name} is {needed}, not {version}; the build needs that version"
                ));
            }
        }
        if module.source() != before {
            dx_atomic_fs::write_user_file(&path, module.source().as_bytes())
                .map_err(|error| failed(error.to_string()))?;
            self.wrote_modules();
        }
        self.notes.append(&mut notes);
        Ok(())
    }

    fn add_repositories(&mut self, root: &Path, repositories: &[String]) -> Result<(), String> {
        let failed = |error: AdoptError| error.to_string();
        let planned = dx_adopt::plan_maven_repositories(&SourceTree::settled(root), repositories)
            .map_err(failed)?;
        if let Some(edit) = planned.edit {
            dx_adopt::write_module_edit(root, &edit).map_err(failed)?;
            self.wrote_modules();
        }
        for lock in planned.unwritten_locks {
            dx_atomic_fs::write_user_file(&root.join(&lock), b"")
                .map_err(|error| format!("{lock}: {error}"))?;
            self.wrote.push((lock, FileWrite::Create));
        }
        self.notes.extend(
            planned
                .notes
                .iter()
                .chain(&planned.unread)
                .map(|note| redact_url_credentials(note)),
        );
        Ok(())
    }

    fn add_bazelrc(&mut self, root: &Path, lines: &[String]) -> Result<(), String> {
        let path = root.join(BAZELRC);
        let failed = |error: io::Error| format!("{BAZELRC}: {error}");
        let before = match fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(failed(error)),
        };
        let Some(text) = with_lines(before.as_deref().unwrap_or_default(), lines) else {
            return Ok(());
        };
        dx_atomic_fs::write_user_file(&path, text.as_bytes()).map_err(failed)?;
        state_loss::expect_rc_change(before.as_deref().unwrap_or_default(), &text);
        let kind = before.map_or(FileWrite::Create, |_| FileWrite::Modify);
        if !self.wrote.iter().any(|(wrote, _)| wrote == BAZELRC) {
            self.wrote.push((BAZELRC.to_owned(), kind));
        }
        Ok(())
    }

    fn wrote_modules(&mut self) {
        if !self.wrote.iter().any(|(path, _)| path == MODULE_BAZEL) {
            self.wrote
                .push((MODULE_BAZEL.to_owned(), FileWrite::Modify));
        }
    }

    fn place(
        &mut self,
        root: &Path,
        found: &Found<'_>,
        imported: &Imported,
        placed: &mut Placed,
    ) -> Result<(), String> {
        let manifest = found.manifest.as_str();
        let root_manifest = root.join(manifest);
        let replaces = !imported.manifest.is_empty()
            && (found.lock.is_some() || found.files.iter().any(|file| file == manifest));
        let is_same = replaces
            && root_manifest.exists()
            && fs::read(&root_manifest).map_err(|error| format!("{manifest}: {error}"))?
                == imported.manifest.as_bytes();
        let mut renamed = found.renamed.clone();
        if replaces && root_manifest.exists() && !is_same && !renamed.iter().any(|f| f == manifest)
        {
            renamed.push(manifest.to_owned());
        }
        free_to_keep(root, &renamed)?;
        for file in &renamed {
            let kept = kept_as(file);
            fs::rename(root.join(file), root.join(&kept))
                .map_err(|error| format!("{file} could not become {kept}: {error}"))?;
            placed.renamed.push(file.clone());
            self.notes.push(format!(
                "{file} is now {kept}; delete it when you no longer need it"
            ));
        }
        let folder = manifest
            .rsplit_once('/')
            .map_or(String::new(), |(dir, _)| format!("{dir}/"));
        let extras = imported.extra.iter().map(|(name, text)| {
            let rel = format!("{folder}{name}");
            (rel, text)
        });
        let files = imported.files.iter().map(|(rel, text)| (rel.clone(), text));
        for (rel, text) in extras.chain(files).chain(
            (!is_same && !imported.manifest.is_empty())
                .then(|| (manifest.to_owned(), &imported.manifest)),
        ) {
            let path = root.join(&rel);
            if path.exists() {
                self.notes.push(format!(
                    "{rel}: it exists; add what the import found by hand"
                ));
                continue;
            }
            path.parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| dx_atomic_fs::write_user_file(&path, text.as_bytes()))
                .map_err(|error| format!("{rel}: {error}"))?;
            placed.created.push(rel.clone());
            self.wrote.push((rel, FileWrite::Create));
        }
        Ok(())
    }

    pub(crate) fn report(
        self,
        invocation: &Invocation,
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> i32 {
        match self.print(invocation, out, err) {
            Err(exit) => exit,
            Ok(()) if self.failures.is_empty() => {
                if invocation.output == OutputMode::Json {
                    let count = |created: bool| {
                        let kinds = self.wrote.iter().map(|&(_, kind)| kind);
                        let counted = kinds.filter(|&kind| (kind == FileWrite::Create) == created);
                        u64::try_from(counted.count()).unwrap_or(u64::MAX)
                    };
                    let changes = [count(true), count(false)];
                    let counts = FinishedCounts {
                        changes: Some(changes),
                        effects: Some([changes.iter().sum(), 0]),
                        ..FinishedCounts::default()
                    };
                    return emit_event(out, &command_finished(0, &counts))
                        .map_or_else(|exit| exit, |()| 0);
                }
                0
            }
            Ok(()) => report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::InitFailed,
                &DxError::failure(self.failures.join("\n")),
            ),
        }
    }

    fn print(
        &self,
        invocation: &Invocation,
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> Result<(), i32> {
        if invocation.output == OutputMode::Json {
            for &(ref path, kind) in &self.wrote {
                emit_event(out, &written_value(path, kind))?;
            }
            for note in &self.notes {
                let notice = NoticeEvent::info(NoticeCode::InitImport, note.clone());
                emit_built(out, notice_event(&notice))?;
            }
            return Ok(());
        }
        for note in &self.notes {
            write_stderr(err, format_args!("dx: {note}\n"));
        }
        if !summaries_suppressed(invocation) {
            for (path, _) in &self.wrote {
                check_stdout_write(writeln!(out, "wrote {path}"))?;
            }
        }
        Ok(())
    }

    fn run(
        &mut self,
        invocation: &Invocation,
        root: &Path,
        runner: &dyn Runner,
        graph: &Graph<'_>,
        imports: &[Found<'_>],
    ) {
        let head = lock_tools::keep_analysis_state(invocation.bazel_head());
        let owned_env = backend::resolver_env(root, &head);
        let run_env: Vec<(&str, &str)> = owned_env
            .iter()
            .map(|pair| (pair.0.as_str(), pair.1.as_str()))
            .collect();
        let tools: BTreeSet<&str> = imports.iter().map(|import| import.tool).collect();
        let tools: Vec<&str> = tools.into_iter().collect();
        let ready = lock_tools::ready(graph.query_runner, runner, root, &head, &run_env, &tools);
        for import in imports {
            let imported =
                free_to_keep(root, &import.renamed).and_then(|()| match ready.get(import.tool) {
                    Some(&Resolver::Incompatible) => Err(format!(
                        "{} is incompatible with this platform",
                        import.tool
                    )),
                    Some(Resolver::Unbuilt(detail)) => Err(detail.clone()),
                    Some(&Resolver::Built(_)) => {
                        let program = Program {
                            head: &head,
                            run_env: &run_env,
                        };
                        program.run(root, runner, import)
                    }
                    None => Err(format!("{} was not built", import.tool)),
                });
            if let Err(detail) = imported.and_then(|result| self.keep(root, import, &result, graph))
            {
                self.failures.push(format!(
                    "{} not imported into {}: {detail}",
                    import.files.join(", "),
                    import.target()
                ));
            }
        }
    }
}

struct Graph<'run> {
    head: &'run dx_process::BazelHead,
    query_runner: &'run dyn QueryRunner,
}

impl Graph<'_> {
    fn versions(&self, root: &Path) -> Result<BTreeMap<String, String>, String> {
        module_graph::versions(self.head, self.query_runner, root)
    }
}

struct Program<'run> {
    head: &'run dx_process::BazelHead,
    run_env: &'run [(&'run str, &'run str)],
}

impl Program<'_> {
    fn run(
        &self,
        root: &Path,
        runner: &dyn Runner,
        import: &Found<'_>,
    ) -> Result<Imported, String> {
        let scratch = OwnedDir::create(&env::temp_dir(), "dx-import")
            .map_err(|error| format!("scratch directory: {error}"))?;
        let result = scratch.path().join("import.json");
        let (Some(workspace), Some(result_path)) = (root.to_str(), result.to_str()) else {
            return Err("non-UTF-8 path".to_owned());
        };
        let mut words = vec!["--root", workspace, "--out", result_path];
        for file in &import.files {
            words.extend(["--file", file]);
        }
        let argv = backend::resolver_run_argv(self.head, import.tool, &words);
        match runner.run_quietly(&argv, root, self.run_env) {
            Ok(status) if status.code == Some(0i32) => {
                Imported::read(&result).map_err(|error| error.to_string())
            }
            Ok(status) => Err(format!(
                "{} exited {}",
                import.tool,
                lock_tools::exit_text(status.code)
            )),
            Err(error) => Err(format!("{}: {error}", import.tool)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Adapters, Hub, ImportEnv, import_with};
    use crate::import;
    use crate::test_support::{events_of_kind, invocation, json_events};
    use dx_error::DxError;
    use dx_families::{Import, Unlocked};
    use dx_import::{Attributes, Imported, Unmoved};
    use dx_module_bazel::ModuleFile;
    use dx_plan::resolve::{QueryResult, QueryRunner};
    use dx_process::{ChildStatus, Runner};
    use dx_process_core::state_loss;
    use dx_test_scratch::{TempDir, tempdir, write};
    use std::fs;
    use std::io;
    use std::path::Path;

    const BUILD_ONLY: [&str; 2] = ["--discard_analysis_cache", "--nodiscard_analysis_cache"];

    #[derive(Clone, Copy, Default)]
    struct Adapter {
        empty: bool,
        extra_only: bool,
        fails: &'static str,
        graph: &'static str,
        modules: &'static [(&'static str, &'static str)],
        toolchains: &'static [(&'static str, &'static str)],
        bazelrc: &'static [&'static str],
        files: &'static [(&'static str, &'static str)],
    }

    impl QueryRunner for Adapter {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            let is_graph = argv.iter().any(|arg| arg == "graph");
            let refused =
                self.graph.is_empty() || argv.iter().any(|arg| BUILD_ONLY.contains(&arg.as_str()));
            Ok(QueryResult {
                code: Some(i32::from(is_graph && refused)),
                stderr: b"no such module".to_vec(),
                stdout: if is_graph {
                    self.graph.as_bytes().to_vec()
                } else {
                    Vec::new()
                },
            })
        }
    }

    impl Runner for Adapter {
        fn run(
            &self,
            argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<ChildStatus> {
            let Some(at) = argv.iter().position(|arg| arg == "--out") else {
                return Ok(ChildStatus::exited(0));
            };
            if !self.fails.is_empty() && argv.iter().any(|arg| arg.contains(self.fails)) {
                return Ok(ChildStatus::exited(1));
            }
            let files: Vec<&str> = argv
                .iter()
                .zip(argv.iter().skip(1))
                .filter_map(|(flag, value)| (flag == "--file").then_some(value.as_str()))
                .collect();
            Imported {
                attributes: [("app".to_owned(), Vec::new())].into(),
                bazelrc: self.bazelrc.iter().map(|&line| line.to_owned()).collect(),
                extra: (!self.empty)
                    .then(|| ("notes.txt".to_owned(), "extra\n".to_owned()))
                    .into_iter()
                    .collect(),
                files: self
                    .files
                    .iter()
                    .map(|&(path, text)| (path.to_owned(), text.to_owned()))
                    .collect(),
                manifest: if self.empty || self.extra_only {
                    String::new()
                } else {
                    files.join("\n")
                },
                modules: self
                    .modules
                    .iter()
                    .map(|&(name, version)| (name.to_owned(), version.to_owned()))
                    .collect(),
                toolchains: self
                    .toolchains
                    .iter()
                    .map(|&(language, version)| (language.to_owned(), version.to_owned()))
                    .collect(),
                repositories: Vec::new(),
                unmoved: vec![Unmoved {
                    file: files[0].to_owned(),
                    line: Some(4),
                    next: "write it by hand".to_owned(),
                    what: "a plugin from https://me:token@example.invalid/x".to_owned(),
                }],
            }
            .write(Path::new(&argv[at + 1]))
            .unwrap();
            Ok(ChildStatus::exited(0))
        }
    }

    fn planned(root: &Path, prefix: &str, hubs: &[Hub]) -> Result<Vec<String>, DxError> {
        import::planned(root, prefix, &Adapters { hubs, modules: &[] })
    }

    fn pyprojects() -> Vec<Hub> {
        let mut python = hub(
            "pyproject.toml",
            &["pyproject.toml", "setup.py", "requirements*.txt"],
            "//python:import",
        );
        python.ecosystem = "uv".to_owned();
        python.import.as_mut().unwrap().together = true;
        vec![python]
    }

    fn hub(manifest: &str, files: &[&str], tool: &str) -> Hub {
        let mut hub = Hub::default();
        hub.manifest = manifest.to_owned();
        hub.import = Some(Import {
            files: files.iter().map(|file| (*file).to_owned()).collect(),
            locks: false,
            tool: tool.to_owned(),
            ..Import::default()
        });
        hub
    }

    fn gemfiles() -> Vec<Hub> {
        let mut ruby = hub("Gemfile", &["Gemfile", "gems.rb"], "//ruby:import");
        ruby.ecosystem = "ruby".to_owned();
        let mut lua = hub("*.rockspec", &["*.rockspec"], "//lua:import");
        lua.ecosystem = "luarocks".to_owned();
        let mut nuget = hub(
            "Directory.Packages.props",
            &["*.csproj", "Directory.Packages.props"],
            "//csharp:import",
        );
        nuget.ecosystem = "nuget".to_owned();
        vec![ruby, lua, nuget]
    }

    fn hubs() -> Vec<Hub> {
        vec![
            hub("deps/one.toml", &["one.old"], "//one:import"),
            hub("two.toml", &["two.new", "two.old"], "//two:import"),
            hub("three.toml", &["three.old"], "//three:import"),
        ]
    }

    fn project(name: &str) -> TempDir {
        let dir = tempdir(name);
        for rel in [
            "one.old",
            "lib/one.old",
            "two.old",
            "two.new",
            "three.old",
            "three.toml",
        ] {
            write(dir.path(), rel, "old\n").unwrap();
        }
        dir
    }

    fn import(root: &Path, words: &[&str], fails: &'static str) -> (i32, String, String) {
        import_hubs(root, words, fails, &hubs())
    }

    fn import_hubs(
        root: &Path,
        words: &[&str],
        fails: &'static str,
        hubs: &[Hub],
    ) -> (i32, String, String) {
        let adapter = Adapter {
            fails,
            ..Adapter::default()
        };
        import_as(adapter, root, words, hubs)
    }

    fn import_as(
        adapter: Adapter,
        root: &Path,
        words: &[&str],
        hubs: &[Hub],
    ) -> (i32, String, String) {
        import_from(adapter, root, words, &Adapters { hubs, modules: &[] })
    }

    fn import_from(
        adapter: Adapter,
        root: &Path,
        words: &[&str],
        adapters: &Adapters<'_>,
    ) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut attributes = Attributes::new();
        let code = import_with(
            &invocation(words),
            ImportEnv {
                attributes: &mut attributes,
                err: &mut err,
                out: &mut out,
                query_runner: &adapter,
                root,
                runner: &adapter,
            },
            adapters,
        );
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn the_settings_an_import_found_are_handed_back() {
        let dir = project("dx-import-settings-");
        let adapter = Adapter::default();
        let mut attributes = Attributes::new();
        let hubs = hubs();
        let code = import_with(
            &invocation(&["init", "--apply"]),
            ImportEnv {
                attributes: &mut attributes,
                err: &mut Vec::new(),
                out: &mut Vec::new(),
                query_runner: &adapter,
                root: dir.path(),
                runner: &adapter,
            },
            &Adapters {
                hubs: &hubs,
                modules: &[],
            },
        );
        assert_eq!(code, 0);
        assert!(attributes.contains_key("app"));
    }

    #[test]
    fn the_plan_names_each_file_and_the_manifest_it_goes_to() {
        let dir = project("dx-import-plan-");
        assert_eq!(
            planned(dir.path(), "app/", &hubs()).unwrap(),
            [
                "would import app/lib/one.old, app/one.old into app/deps/one.toml",
                "would import app/two.new into app/two.toml",
            ]
        );
    }

    #[test]
    fn an_import_writes_the_manifests_once_and_says_what_did_not_move() {
        let dir = project("dx-import-run-");
        let root = dir.path();
        let apply = ["init", "--apply"];
        let (code, out, err) = import(root, &apply, "");
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(
            out,
            "wrote deps/notes.txt\nwrote deps/one.toml\nwrote notes.txt\nwrote two.toml\n"
        );
        assert_eq!(
            err,
            "dx: lib/one.old:4: a plugin from https://(credentials)@example.invalid/x; write it by hand\ndx: two.new:4: a plugin from https://(credentials)@example.invalid/x; write it by hand\n"
        );
        for (rel, text) in [
            ("deps/one.toml", "lib/one.old\none.old"),
            ("two.toml", "two.new"),
            ("three.toml", "old\n"),
            ("one.old", "old\n"),
        ] {
            assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), text, "{rel}");
        }
        assert_eq!(
            import(root, &apply, ""),
            (0i32, String::new(), String::new())
        );
    }

    #[test]
    fn a_failed_import_writes_no_manifest_and_the_others_still_import() {
        let dir = project("dx-import-fail-");
        let root = dir.path();
        let (code, out, _) = import(root, &["init", "--apply", "--output=json"], "//one");
        assert_eq!(code, 1i32);
        assert!(!root.join("deps").exists());
        assert!(root.join("two.toml").exists());
        let events = json_events(&out);
        assert_eq!(events_of_kind(&events, "change").len(), 2);
        assert_eq!(events_of_kind(&events, "notice").len(), 1);
        assert_eq!(events_of_kind(&events, "error").len(), 1);
    }

    #[test]
    fn project_files_with_settings_are_imported_beside_a_plain_root_manifest() {
        let mut hubs = gemfiles();
        for import in hubs.iter_mut().filter_map(|hub| hub.import.as_mut()) {
            import.settings_in = vec!["*.csproj".to_owned()];
        }
        for (manifest, planned_lines) in [
            (
                "Directory.Packages.props",
                &[
                    "would import Directory.Packages.props, app/lib/app.csproj into Directory.Packages.props",
                ][..],
            ),
            ("app/Directory.Packages.props", &[]),
        ] {
            let dir = tempdir("dx-import-settings-");
            write(dir.path(), manifest, "<Project />\n").unwrap();
            write(dir.path(), "app/lib/app.csproj", "<Project />\n").unwrap();
            assert_eq!(planned(dir.path(), "", &hubs).unwrap(), planned_lines);
        }
    }

    #[test]
    fn a_plain_manifest_without_a_lock_is_amended_from_project_files_with_settings() {
        let mut maven = hub(
            "gradle/libs.versions.toml",
            &["build.gradle", "pom.xml"],
            "//java:import",
        );
        maven.ecosystem = "maven".to_owned();
        maven.lock = Some("maven_install.json".to_owned());
        maven.import.as_mut().unwrap().settings_in = vec!["build.gradle".to_owned()];
        let hubs = [maven];
        for (files, planned_lines) in [
            (
                &["build.gradle"][..],
                &[
                    "would import build.gradle, gradle/libs.versions.toml into gradle/libs.versions.toml",
                ][..],
            ),
            (&["pom.xml"], &[]),
            (&["build.gradle", "maven_install.json"], &[]),
        ] {
            let dir = tempdir("dx-import-amend-");
            write(dir.path(), "gradle/libs.versions.toml", "[libraries]\n").unwrap();
            for file in files {
                write(dir.path(), file, "{}\n").unwrap();
            }
            assert_eq!(planned(dir.path(), "", &hubs).unwrap(), planned_lines);
        }
    }

    #[test]
    fn a_manifest_with_code_is_imported_and_a_plain_one_is_left_alone() {
        const CODE: &str = "gem \"rack\" if ENV[\"X\"]\n";
        const PLAIN: &str = "source \"https://rubygems.org\"\n\ngem \"rack\"\n";
        for (files, planned_lines) in [
            (
                &[
                    ("Gemfile", CODE),
                    ("api/Gemfile", CODE),
                    ("web/Gemfile", PLAIN),
                ][..],
                &[
                    "would import Gemfile, api/Gemfile into Gemfile; Gemfile becomes Gemfile.old; api/Gemfile becomes api/Gemfile.old",
                ][..],
            ),
            (&[("Gemfile", PLAIN), ("api/Gemfile", CODE)], &[]),
            (&[("web/Gemfile", PLAIN)], &[]),
            (&[("gems.rb", CODE)], &["would import gems.rb into Gemfile"]),
            (
                &[("app.csproj", CODE), ("Directory.Packages.props", CODE)],
                &[
                    "would import Directory.Packages.props, app.csproj into Directory.Packages.props; Directory.Packages.props becomes Directory.Packages.props.old",
                ],
            ),
            (
                &[
                    ("app.csproj", CODE),
                    ("Directory.Packages.props", "<Project />\n"),
                ],
                &[],
            ),
            (
                &[("lib/a-1.rockspec", "x = f()\n")],
                &[
                    "would import lib/a-1.rockspec into a-1.rockspec; lib/a-1.rockspec becomes lib/a-1.rockspec.old",
                ],
            ),
        ] {
            let dir = tempdir("dx-import-code-");
            for (rel, text) in files {
                write(dir.path(), rel, text).unwrap();
            }
            assert_eq!(planned(dir.path(), "", &gemfiles()).unwrap(), planned_lines);
        }
    }

    #[test]
    fn a_powershell_manifest_is_imported_only_when_it_names_dependencies() {
        const PLAIN: &str = "@{ ModuleVersion = '1.0.0' }\n";
        const NAMES: &str = "@{ RequiredModules = @('Pester') }\n";
        let mut powershell = hub(
            "powershell.requirements.psd1",
            &["*.psd1"],
            "//powershell:import",
        );
        powershell.ecosystem = "powershell".to_owned();
        let hubs = [powershell];
        for (text, planned_lines) in [
            (PLAIN, &[][..]),
            (
                NAMES,
                &["would import Greet.psd1 into powershell.requirements.psd1"][..],
            ),
        ] {
            let dir = tempdir("dx-import-powershell-");
            write(dir.path(), "Greet.psd1", text).unwrap();
            assert_eq!(planned(dir.path(), "", &hubs).unwrap(), planned_lines);
        }
    }

    #[test]
    fn a_manifest_with_only_tool_settings_joins_an_import_at_the_root() {
        const PLAIN: &str = "[project]\nname = \"a\"\n";
        const POETRY: &str = "[tool.poetry]\nname = \"a\"\n";
        const SETTINGS: &str = "[tool.ruff]\n";
        for (files, planned_lines) in [
            (
                &[
                    ("pyproject.toml", SETTINGS),
                    ("requirements.txt", ""),
                    ("requirements-dev.txt", ""),
                    ("lib/pyproject.toml", SETTINGS),
                    ("lib/setup.py", ""),
                ][..],
                &[
                    "would import lib/setup.py, pyproject.toml, requirements-dev.txt, requirements.txt into pyproject.toml; pyproject.toml becomes pyproject.toml.old",
                ][..],
            ),
            (&[("pyproject.toml", SETTINGS)], &[]),
            (&[("pyproject.toml", PLAIN), ("lib/setup.py", "")], &[]),
            (
                &[
                    ("lib/pyproject.toml", PLAIN),
                    ("lib/setup.py", ""),
                    ("lib/docs/requirements.txt", ""),
                    ("app/pyproject.toml", POETRY),
                ],
                &[
                    "would import app/pyproject.toml into pyproject.toml; app/pyproject.toml becomes app/pyproject.toml.old",
                ],
            ),
        ] {
            let dir = tempdir("dx-import-settings-");
            for (rel, text) in files {
                write(dir.path(), rel, text).unwrap();
            }
            assert_eq!(
                planned(dir.path(), "", &pyprojects()).unwrap(),
                planned_lines
            );
        }
    }

    #[test]
    fn an_adapter_that_finds_nothing_leaves_every_file_alone() {
        let dir = tempdir("dx-import-empty-");
        let root = dir.path();
        write(root, "pyproject.toml", "[tool.ruff]\n").unwrap();
        write(root, "setup.py", "").unwrap();
        let adapter = Adapter {
            empty: true,
            ..Adapter::default()
        };
        let (code, out, err) = import_as(adapter, root, &["init", "--apply"], &pyprojects());
        assert_eq!((code, out.as_str()), (0i32, ""));
        assert_eq!(
            err,
            "dx: pyproject.toml:4: a plugin from https://(credentials)@example.invalid/x; write it by hand\n"
        );
        assert!(root.join("pyproject.toml").exists());
    }

    #[test]
    fn build_files_beside_an_unlocked_catalog_are_named_as_unread() {
        let dir = tempdir("dx-import-unread-");
        let root = dir.path();
        write(root, "gradle/libs.versions.toml", "[libraries]\n").unwrap();
        write(root, "build.gradle.kts", "").unwrap();
        let mut maven = hub(
            "gradle/libs.versions.toml",
            &["build.gradle.kts"],
            "//java:import",
        );
        maven.lock = Some("maven_install.json".to_owned());
        let hubs = [maven];
        let (code, out, err) = import_hubs(root, &["init", "--apply"], "", &hubs);
        assert_eq!((code, out.as_str()), (0i32, ""));
        assert_eq!(
            err,
            "dx: gradle/libs.versions.toml exists, so dx did not read build.gradle.kts; add what it lacks with dx add\n"
        );
        write(root, "maven_install.json", "{}").unwrap();
        let locked = import_hubs(root, &["init", "--apply"], "", &hubs);
        assert_eq!((locked.0, locked.2.as_str()), (0i32, ""));
    }

    #[test]
    fn an_adapter_can_name_the_manifests_itself() {
        let dir = tempdir("dx-import-named-");
        let root = dir.path();
        write(root, "dune-project", "old\n").unwrap();
        let hubs = [hub("*.opam", &["dune-project"], "//ocaml:import")];
        assert_eq!(
            planned(root, "", &hubs).unwrap(),
            ["would import dune-project into *.opam"]
        );
        let adapter = Adapter {
            extra_only: true,
            ..Adapter::default()
        };
        let (code, out, _) = import_as(adapter, root, &["init", "--apply"], &hubs);
        assert_eq!((code, out.as_str()), (0i32, "wrote notes.txt\n"));
        assert!(!root.join("*.opam").exists());
    }

    #[test]
    fn files_an_import_writes_are_placed_from_the_root_and_never_replaced() {
        let dir = tempdir("dx-import-files-");
        let root = dir.path();
        write(root, "dune-project", "old\n").unwrap();
        write(root, "lib/BUILD.bazel", "mine\n").unwrap();
        let hubs = [hub("deps/*.opam", &["dune-project"], "//ocaml:import")];
        let adapter = Adapter {
            empty: true,
            files: &[("app/BUILD.bazel", "app\n"), ("lib/BUILD.bazel", "lib\n")],
            ..Adapter::default()
        };
        let (code, out, err) = import_as(adapter, root, &["init", "--apply"], &hubs);
        assert_eq!(
            (code, out.as_str()),
            (0i32, "wrote app/BUILD.bazel\n"),
            "{err}"
        );
        assert_eq!(
            fs::read_to_string(root.join("app/BUILD.bazel")).unwrap(),
            "app\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("lib/BUILD.bazel")).unwrap(),
            "mine\n"
        );
        assert!(err.contains("lib/BUILD.bazel: it exists"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_bazelrc_gets_the_lines_through_the_link() {
        let dir = tempdir("dx-import-rc-link-");
        let root = dir.path();
        write(root, "dune-project", "old\n").unwrap();
        write(root, "shared/bazelrc", "build --jobs=2\n").unwrap();
        std::os::unix::fs::symlink("shared/bazelrc", root.join(".bazelrc")).unwrap();
        let hubs = [hub("*.opam", &["dune-project"], "//ocaml:import")];
        let adapter = Adapter {
            extra_only: true,
            bazelrc: &["common --flag=a"],
            ..Adapter::default()
        };
        let (code, _, err) = import_as(adapter, root, &["init", "--apply"], &hubs);
        assert_eq!(code, 0i32, "{err}");
        assert!(
            fs::symlink_metadata(root.join(".bazelrc"))
                .unwrap()
                .is_symlink()
        );
        assert_eq!(
            fs::read_to_string(root.join("shared/bazelrc")).unwrap(),
            "build --jobs=2\ncommon --flag=a\n"
        );
    }

    #[test]
    fn the_bazelrc_lines_an_import_needs_are_added_once_above_the_user_import() {
        const RC: &str = "build --jobs=2\ntry-import %workspace%/user.bazelrc\n";
        let dir = tempdir("dx-import-rc-");
        let root = dir.path();
        write(root, "dune-project", "old\n").unwrap();
        write(root, ".bazelrc", RC).unwrap();
        let hubs = [hub("*.opam", &["dune-project"], "//ocaml:import")];
        let adapter = Adapter {
            extra_only: true,
            bazelrc: &["common --flag=a", "build --jobs=2"],
            ..Adapter::default()
        };
        let want = "build --jobs=2\ncommon --flag=a\ntry-import %workspace%/user.bazelrc\n";
        let (code, out, err) = import_as(adapter, root, &["init", "--apply"], &hubs);
        assert_eq!(code, 0i32, "{err}");
        assert_eq!(out, "wrote notes.txt\nwrote .bazelrc\n");
        assert_eq!(fs::read_to_string(root.join(".bazelrc")).unwrap(), want);
        let again = import_as(adapter, root, &["init", "--apply"], &hubs);
        assert_eq!(again.0, 0i32, "{}", again.2);
        assert_eq!(fs::read_to_string(root.join(".bazelrc")).unwrap(), want);
    }

    #[test]
    fn a_flag_an_import_adds_to_bazelrc_may_discard_the_analysis_cache() {
        let dir = tempdir("dx-import-rc-flag-");
        let root = dir.path();
        write(root, "dune-project", "old\n").unwrap();
        let hubs = [hub("*.opam", &["dune-project"], "//ocaml:import")];
        let adapter = Adapter {
            extra_only: true,
            bazelrc: &["common --@rules_dx//imported:flag=//:value"],
            ..Adapter::default()
        };
        let (code, _, err) = import_as(adapter, root, &["init", "--apply"], &hubs);
        assert_eq!(code, 0i32, "{err}");
        state_loss::observe(
            ["bazel", "cquery", "//:a"].into_iter().map(std::ffi::OsStr::new),
            b"WARNING: Build option --@@rules_dx+//imported:flag has changed, discarding analysis cache.\n",
        );
        let lost = state_loss::recorded();
        assert!(
            !lost
                .iter()
                .any(|loss| loss.event.detail.contains("imported:flag")),
            "{lost:?}"
        );
    }

    #[test]
    fn an_imported_manifest_stays_beside_the_new_one_under_another_name() {
        let dir = tempdir("dx-import-kept-");
        let root = dir.path();
        let text = "gem \"rack\" if ENV[\"X\"]\n";
        write(root, "Gemfile", text).unwrap();
        write(root, "Gemfile.old", "older\n").unwrap();
        let apply = ["init", "--apply"];
        let read = |rel: &str| fs::read_to_string(root.join(rel)).unwrap();
        let taken = import_hubs(root, &apply, "", &gemfiles());
        assert_eq!(taken.0, 1i32);
        assert!(
            taken.2.contains(
                "Gemfile not imported into Gemfile: Gemfile.old exists; move or delete it first"
            ),
            "{}",
            taken.2
        );
        assert_eq!(
            (read("Gemfile"), read("Gemfile.old")),
            (text.to_owned(), "older\n".to_owned())
        );
        fs::remove_file(root.join("Gemfile.old")).unwrap();
        let (code, out, err) = import_hubs(root, &apply, "", &gemfiles());
        assert_eq!(
            (code, out.as_str()),
            (0i32, "wrote notes.txt\nwrote Gemfile\n")
        );
        assert!(
            err.starts_with(
                "dx: Gemfile is now Gemfile.old; delete it when you no longer need it\n"
            ),
            "{err}"
        );
        assert_eq!(
            (read("Gemfile"), read("Gemfile.old")),
            ("Gemfile".to_owned(), text.to_owned())
        );
    }

    #[test]
    fn a_manifest_without_a_lock_is_imported_when_it_lists_workspaces() {
        const LISTS: &str = "\u{feff}{\"workspaces\": [\"packages/*\"]}";
        let mut npm = hub(
            "package.json",
            &["yarn.lock", "package.json"],
            "//javascript:import",
        );
        npm.lock = Some("pnpm-lock.yaml".to_owned());
        let import = npm.import.as_mut().unwrap();
        import.locks = true;
        import.unlocked = Some(Unlocked {
            key: "workspaces".to_owned(),
            not_beside: "pnpm-workspace.yaml".to_owned(),
        });
        let hubs = [npm];
        for (files, want) in [
            (
                &[("package.json", LISTS), ("packages/a/package.json", LISTS)][..],
                Some("package.json"),
            ),
            (
                &[
                    ("package.json", "{}"),
                    ("web/package.json", LISTS),
                    ("web2/package.json", LISTS),
                    ("web/a/package.json", LISTS),
                ],
                Some("web/package.json, web2/package.json"),
            ),
            (
                &[
                    ("app/package.json", LISTS),
                    ("app/yarn.lock", ""),
                    ("web/package.json", LISTS),
                ],
                Some("app/yarn.lock, web/package.json"),
            ),
            (&[("kotlin-js-store/yarn.lock", "")], None),
            (
                &[
                    ("app/package.json", "{}"),
                    ("app/yarn.lock", ""),
                    ("kotlin-js-store/yarn.lock", ""),
                    ("yarn.lock", ""),
                ],
                Some("app/yarn.lock"),
            ),
            (
                &[("package.json", LISTS), ("pnpm-workspace.yaml", "")],
                None,
            ),
            (&[("package.json", LISTS), ("pnpm-lock.yaml", "")], None),
            (
                &[("package.json", "{}"), ("web/package.json", "{{x}}")],
                None,
            ),
        ] {
            let dir = tempdir("dx-import-unlocked-");
            for (rel, text) in files {
                write(dir.path(), rel, text).unwrap();
            }
            let want: Vec<String> = want
                .map(|listed| format!("would import {listed} into pnpm-lock.yaml"))
                .into_iter()
                .collect();
            assert_eq!(planned(dir.path(), "", &hubs).unwrap(), want, "{files:?}");
        }
    }

    #[test]
    fn a_lock_is_imported_beside_a_manifest_that_changes_only_when_it_must() {
        let mut locks = hub("package.json", &["yarn.lock"], "//javascript:import");
        locks.lock = Some("notes.txt".to_owned());
        locks.import.as_mut().unwrap().locks = true;
        let locks = [locks];
        let apply = ["init", "--apply"];
        for (manifest, wrote, kept) in [
            ("yarn.lock", "wrote notes.txt\n", None),
            ("{}", "wrote notes.txt\nwrote package.json\n", Some("{}")),
        ] {
            let dir = tempdir("dx-import-locks-");
            let root = dir.path();
            write(root, "yarn.lock", "old\n").unwrap();
            write(root, "package.json", manifest).unwrap();
            assert_eq!(
                planned(root, "", &locks).unwrap(),
                ["would import yarn.lock into notes.txt"]
            );
            let (code, out, err) = import_hubs(root, &apply, "", &locks);
            assert_eq!((code, out.as_str()), (0i32, wrote), "{err}");
            assert_eq!(
                fs::read_to_string(root.join("package.json")).unwrap(),
                "yarn.lock"
            );
            assert_eq!(
                fs::read_to_string(root.join("package.json.old"))
                    .ok()
                    .as_deref(),
                kept
            );
            assert_eq!(planned(root, "", &locks).unwrap(), Vec::<String>::new());
        }
        let dir = tempdir("dx-import-locks-taken-");
        let root = dir.path();
        for name in ["yarn.lock", "package.json", "package.json.old"] {
            write(root, name, "{}").unwrap();
        }
        let (code, _, err) = import_hubs(root, &apply, "", &locks);
        assert_eq!(code, 1i32);
        assert!(
            err.contains(
                "yarn.lock not imported into notes.txt: package.json.old exists; move or delete it first"
            ),
            "{err}"
        );
        assert!(!root.join("notes.txt").exists());
    }

    const OWN: &str =
        "module(name = \"shop\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
    const FMT: Adapter = Adapter {
        empty: true,
        extra_only: false,
        fails: "",
        graph: r#"{"dependencies":[{"name":"rules_dx","version":""},{"name":"fmt","version":"11.0.2"},{"name":"zlib","version":"1.3"}]}"#,
        modules: &[("fmt", "10.0.0"), ("zlib", "1.3")],
        toolchains: &[],
        bazelrc: &[],
        files: &[],
    };

    const UNMOVED: &str = "dx: lib/vcpkg.json:4: a plugin from https://(credentials)@example.invalid/x; write it by hand";

    fn packages() -> [Import; 1] {
        [Import {
            files: vec!["vcpkg.json".to_owned()],
            tool: "//cc:import".to_owned(),
            ..Import::default()
        }]
    }

    fn packages_project(module: &str) -> TempDir {
        let dir = tempdir("dx-import-modules-");
        write(dir.path(), "MODULE.bazel", module).unwrap();
        write(dir.path(), "lib/vcpkg.json", "{}").unwrap();
        dir
    }

    #[test]
    fn packages_become_modules_at_the_version_the_build_resolves() {
        let modules = packages();
        let adapters = Adapters {
            hubs: &[],
            modules: &modules,
        };
        let dir = packages_project(OWN);
        let root = dir.path();
        assert_eq!(
            import::planned(root, "", &adapters).unwrap(),
            ["would import lib/vcpkg.json into MODULE.bazel"]
        );
        let apply = ["init", "--apply"];
        let (code, out, err) = import_from(FMT, root, &apply, &adapters);
        assert_eq!(
            (code, out.as_str()),
            (0i32, "wrote MODULE.bazel\n"),
            "{err}"
        );
        assert_eq!(
            err,
            format!(
                "dx: MODULE.bazel: fmt is 11.0.2, not 10.0.0; the build needs that version\n{UNMOVED}\n"
            )
        );
        let module = ModuleFile::parse(&read(root)).unwrap();
        for (name, version) in [("rules_dx", "1.0.0"), ("fmt", "11.0.2"), ("zlib", "1.3")] {
            let call = module.bazel_dep(name).unwrap();
            assert_eq!(call.str("version"), Some(version), "{name}");
        }
        assert_eq!(
            import_from(FMT, root, &apply, &adapters),
            (0i32, String::new(), format!("{UNMOVED}\n"))
        );
    }

    #[test]
    fn a_failure_after_the_originals_moved_puts_them_back() {
        const CODE: &str = "gem \"rack\" if ENV[\"X\"]\n";
        let dir = tempdir("dx-import-undo-");
        let root = dir.path();
        write(root, "Gemfile", CODE).unwrap();
        let adapter = Adapter {
            modules: &[("fmt", "10.0.0")],
            ..Adapter::default()
        };
        let (code, out, err) = import_as(adapter, root, &["init", "--apply"], &gemfiles());
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(out, "");
        assert!(!err.contains("Gemfile.old"), "{err}");
        assert_eq!(fs::read_to_string(root.join("Gemfile")).unwrap(), CODE);
        assert!(!root.join("Gemfile.old").exists());
        assert!(!root.join("notes.txt").exists());
        let (retried, _, stderr) = import_hubs(root, &["init", "--apply"], "", &gemfiles());
        assert_eq!(retried, 0i32, "{stderr}");
        assert_eq!(fs::read_to_string(root.join("Gemfile.old")).unwrap(), CODE);
    }

    #[test]
    fn a_module_file_stays_as_it_was_when_the_packages_do_not_resolve() {
        let modules = packages();
        let adapters = Adapters {
            hubs: &[],
            modules: &modules,
        };
        let fresh = format!("{OWN}bazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n");
        for (own, graph) in [(OWN, ""), (OWN, "{"), (OWN, "{}"), (fresh.as_str(), "")] {
            let dir = packages_project(own);
            let adapter = Adapter { graph, ..FMT };
            let (code, _, err) = import_from(adapter, dir.path(), &["init", "--apply"], &adapters);
            assert_eq!(code, 1i32, "{err}");
            assert!(
                err.contains("nothing is imported: `bazel mod graph` failed"),
                "{err}"
            );
            assert!(!err.contains("lib/vcpkg.json"), "{err}");
            assert_eq!(read(dir.path()), own);
        }
    }

    #[test]
    fn a_module_file_with_its_own_dependencies_gets_the_missing_ones() {
        let modules = packages();
        let adapters = Adapters {
            hubs: &[],
            modules: &modules,
        };
        let dep = |name: &str, version: &str| {
            format!("bazel_dep(name = \"{name}\", version = \"{version}\")\n")
        };
        let older = r#"{"dependencies":[{"name":"fmt","version":"9.1.0"},{"name":"zlib","version":"1.4"}]}"#;
        for (own, graph, versions, notes) in [
            (
                dep("zlib", "1.3"),
                FMT.graph,
                [("fmt", "11.0.2"), ("zlib", "1.3")],
                "dx: MODULE.bazel: fmt is 11.0.2, not 10.0.0; the build needs that version\n",
            ),
            (
                dep("fmt", "10.0.0"),
                FMT.graph,
                [("fmt", "11.0.2"), ("zlib", "1.3")],
                "dx: MODULE.bazel: fmt is 11.0.2, not 10.0.0; the build needs that version\n",
            ),
            (
                [dep("fmt", "9.1.0"), dep("zlib", "1.4")].concat(),
                older,
                [("fmt", "9.1.0"), ("zlib", "1.4")],
                "dx: MODULE.bazel: fmt stays at 9.1.0; your packages ask for 10.0.0\n",
            ),
        ] {
            let dir = packages_project(&format!("{OWN}{own}"));
            let adapter = Adapter { graph, ..FMT };
            let (code, _, err) = import_from(adapter, dir.path(), &["init", "--apply"], &adapters);
            assert_eq!((code, err), (0i32, format!("{notes}{UNMOVED}\n")), "{own}");
            let module = ModuleFile::parse(&read(dir.path())).unwrap();
            for (name, version) in versions {
                let call = module.bazel_dep(name).unwrap();
                assert_eq!(call.str("version"), Some(version), "{name} in {own}");
            }
        }
    }

    #[test]
    fn a_module_the_build_needs_newer_is_raised_without_old_package_files() {
        let adapters = Adapters {
            hubs: &[],
            modules: &[],
        };
        let apply = ["init", "--apply"];
        let own = format!("{OWN}bazel_dep(name = \"fmt\", version = \"9.1.0\")\n");
        let dir = tempdir("dx-import-raise-");
        write(dir.path(), "MODULE.bazel", &own).unwrap();
        let unresolved = Adapter { graph: "", ..FMT };
        let (code, _, err) = import_from(unresolved, dir.path(), &apply, &adapters);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("`bazel mod graph` failed"), "{err}");
        assert_eq!(read(dir.path()), own);
        assert_eq!(
            import_from(FMT, dir.path(), &apply, &adapters),
            (
                0i32,
                "wrote MODULE.bazel\n".to_owned(),
                "dx: MODULE.bazel: fmt is 11.0.2, not 9.1.0; the build needs that version\n"
                    .to_owned()
            )
        );
        assert_eq!(read(dir.path()), own.replace("9.1.0", "11.0.2"));
        assert_eq!(
            import_from(FMT, dir.path(), &apply, &adapters),
            (0i32, String::new(), String::new())
        );
    }

    #[test]
    fn a_language_version_the_build_asks_for_sets_its_toolchain_once() {
        let modules = packages();
        let adapters = Adapters {
            hubs: &[],
            modules: &modules,
        };
        let scala = Adapter {
            modules: &[],
            toolchains: &[("scala", "3.3")],
            ..FMT
        };
        let dir = packages_project(OWN);
        let (code, _, err) = import_from(scala, dir.path(), &["init", "--apply"], &adapters);
        assert_eq!(code, 0i32, "{err}");
        let added = "\nscala = use_extension(\"@rules_dx//scala:extensions.bzl\", \"scala\")\nscala.toolchain(scala_version = \"3.3\")\n";
        assert_eq!(read(dir.path()), format!("{OWN}{added}"));

        let again = Adapter {
            modules: &[],
            toolchains: &[("scala", "2.13")],
            ..FMT
        };
        let (second, _, notes) = import_from(again, dir.path(), &["init", "--apply"], &adapters);
        assert_eq!(second, 0i32, "{notes}");
        assert!(notes.contains("your build asks for scala 2.13"), "{notes}");
        assert_eq!(read(dir.path()), format!("{OWN}{added}"));
    }

    fn read(root: &Path) -> String {
        fs::read_to_string(root.join("MODULE.bazel")).unwrap()
    }
}
