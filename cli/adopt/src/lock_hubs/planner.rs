use super::folders::{folders_with, takes_folder};
use super::lookup::{hub_of, lock_of, manifest_of, refuse, refuse_at};
use super::paths::{Excludes, dir_label, hub_name, identifier, in_dir, root_label, root_match};
use super::resolvers::sets_refused;
use super::tags::{string, tag};
use super::unlocked::{npm_folder_takes_hub, package_json, unsupported_mix_lock};
use super::{LockHubs, MODULE_FILE, PNPM_SETTINGS, PnpmSettings, StaleSum, joined};
use crate::AdoptError;
use crate::cargo_paths::{cargo_workspace_above, is_vendored};
use crate::dependency_sets::flutter_pubspec;
use crate::dependency_sets::python_version::pinned;
use crate::dependency_sets::requires_python;
use crate::go_work::{GO_WORK, read_go_work};
use crate::includes::module_include;
use crate::module_pin::{ModuleEdit, parse_error, read_error, read_if_exists, read_listed};
use crate::preset::{inspect_preset, own_rc_lines};
use crate::source_tree::{Listing, SourceTree};
use crate::status::toolchain_versions;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::cell::OnceCell;
use core::iter;
use core::slice;
use dx_ecosystems::pep503_name;
use dx_error::DxError;
use dx_families::Hub;
use dx_gomod::{GoModFile, GoReplacementTarget};
use dx_lockfiles::pubspec_lock::{self, Source};
use dx_lockfiles::uv as uv_lock;
use dx_module_bazel::{
    Arg, ExtensionUse, ModuleError, ModuleFile, NewTag, RepoImport, Value, respell_rules_dx,
    rules_dx_repo_of_files,
};
use dx_platforms::RUST_TRIPLES;
use dx_process_core::capture::git_ignores;
use std::path::Path;

const FLUTTER_EXTENSION: &str = "@rules_dx//flutter:extensions.bzl";
const ISOLATED_USES: &str = "--experimental_isolated_extension_usages";
const NPMRC: &str = ".npmrc";
const DENO_CONFIGS: [&str; 2] = ["deno.json", "deno.jsonc"];

pub(super) fn lock_tag_ecosystems() -> impl Iterator<Item = &'static str> {
    dx_families::hubs()
        .iter()
        .filter(|hub| hub.tag.as_deref() == Some("lock") || hub.lock_attr.is_some())
        .filter(|hub| hub.ecosystem != "deno")
        .map(|hub| hub.ecosystem.as_str())
}

struct GoFile {
    binding: Option<String>,
    path: String,
    shared: bool,
}

impl GoFile {
    fn is_same_use(&self, other: &Self) -> bool {
        self.shared == other.shared && self.binding == other.binding
    }
}

struct GoFolder<'wired> {
    dir: String,
    manifest: String,
    parsed: GoModFile,
    reader: Option<&'wired GoFile>,
}

impl GoFolder<'_> {
    fn replaces(&self, other: &Self) -> bool {
        self.parsed.replace.iter().any(|entry| {
            matches!(&entry.target, GoReplacementTarget::FilePath(path)
                if !path.starts_with('/') && joined(&self.dir, path).as_ref() == Some(&other.dir))
        })
    }
}

fn go_groups(folders: Vec<GoFolder<'_>>) -> Vec<Vec<GoFolder<'_>>> {
    let mut groups: Vec<Vec<GoFolder<'_>>> = Vec::new();
    for folder in folders {
        let (linked, apart): (Vec<_>, Vec<_>) = groups.into_iter().partition(|group| {
            group
                .iter()
                .any(|member| member.replaces(&folder) || folder.replaces(member))
        });
        let mut joint: Vec<GoFolder<'_>> = linked.into_iter().flatten().collect();
        joint.push(folder);
        groups = apart;
        groups.push(joint);
    }
    for group in &mut groups {
        group.sort_by(|one, other| one.dir.cmp(&other.dir));
    }
    groups.sort_by(|one, other| {
        one.first()
            .map(|folder| &folder.dir)
            .cmp(&other.first().map(|folder| &folder.dir))
    });
    groups
}

fn pubspec_name(pubspec: &str) -> Option<&str> {
    let value = pubspec
        .lines()
        .find_map(|line| line.strip_prefix("name:"))?;
    let name = value.split('#').next()?.trim().trim_matches(['"', '\'']);
    (!name.is_empty()).then_some(name)
}

fn wired_go_files(files: &[&ModuleFile]) -> Option<Vec<GoFile>> {
    let mut wired = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let mods = file.go_deps_files().ok()?;
        let works = file.go_work_files().ok()?;
        let named = mods
            .iter()
            .map(|entry| (entry.go_mod, entry.isolated))
            .chain(works.iter().map(|entry| (entry.go_work, entry.isolated)));
        wired.extend(named.filter_map(|(label, isolated)| {
            Some(GoFile {
                binding: isolated.filter(|_| index == 0).map(str::to_owned),
                path: dx_module_bazel::label_path(label).ok()?,
                shared: isolated.is_none(),
            })
        }));
    }
    Some(wired)
}

fn requires_two_versions<'used>(
    used: impl Iterator<Item = &'used GoModFile>,
    own: &BTreeSet<&str>,
) -> bool {
    let mut versions: BTreeMap<&str, &str> = BTreeMap::new();
    used.flat_map(|parsed| &parsed.require)
        .filter(|entry| !own.contains(entry.module.as_str()))
        .any(|entry| {
            versions
                .insert(&entry.module, &entry.version)
                .is_some_and(|version| version != entry.version)
        })
}

const PYTHON_EXTENSION: &str = "@rules_dx//python:extensions.bzl";

struct Planner<'plan> {
    files: &'plan [&'plan ModuleFile],
    notes: Vec<String>,
    preset_comes: bool,
    repo: String,
    root: &'plan Path,
    text: String,
    tree: &'plan SourceTree,
    tree_files: OnceCell<Arc<Listing>>,
    unread: Vec<String>,
    unwritten_locks: Vec<String>,
    unsummed: Vec<String>,
    stale_sums: Vec<StaleSum>,
}

impl Planner<'_> {
    fn hub_taken(&mut self, eco: &Hub, hub: &str) -> Result<bool, AdoptError> {
        let file = ModuleFile::parse(&self.text).map_err(refuse)?;
        let binding = free_binding(&file, eco, &respell_rules_dx(&self.repo, &eco.extension));
        let taken = !file
            .repo_imports(&binding)
            .iter()
            .any(|entry| entry.repo == hub)
            && self.files.iter().any(|module| module.defines_repo(hub));
        if taken {
            self.notes.push(format!(
                "{MODULE_FILE} already has another repository named {hub}; {} not wired. Remove or rename that repository, then run `dx generate --apply`",
                eco.lock.as_deref().unwrap_or(&eco.manifest)
            ));
        }
        Ok(taken)
    }

    fn add_free(
        &mut self,
        eco: &Hub,
        groups: Vec<(String, Vec<NewTag>)>,
    ) -> Result<(), AdoptError> {
        let mut tags = Vec::new();
        let mut hubs = Vec::new();
        for (hub, group) in groups {
            if !self.hub_taken(eco, &hub)? {
                tags.extend(group);
                hubs.push(hub);
            }
        }
        if tags.is_empty() {
            return Ok(());
        }
        let hub_names: Vec<&str> = hubs.iter().map(String::as_str).collect();
        self.add(eco, &tags, &hub_names)
    }

    fn add(&mut self, eco: &Hub, tags: &[NewTag], hubs: &[&str]) -> Result<(), AdoptError> {
        let file = ModuleFile::parse(&self.text).map_err(refuse)?;
        let extension = respell_rules_dx(&self.repo, &eco.extension);
        let binding = free_binding(&file, eco, &extension);
        for hub in hubs {
            if self.hub_taken(eco, hub)? {
                return Ok(());
            }
        }
        let used = ExtensionUse {
            binding: &binding,
            bzl: &extension,
            isolate: false,
            name: eco.extension_name(),
        };
        let repos: Vec<RepoImport> = hubs.iter().map(|hub| RepoImport::unrenamed(hub)).collect();
        self.text = file
            .insert_extension_block(used, tags, &repos)
            .map_err(refuse)?;
        Ok(())
    }

    fn python_version(&mut self) -> Result<(), AdoptError> {
        if !toolchain_versions(self.files.iter().copied(), "python")
            .versions
            .is_empty()
        {
            return Ok(());
        }
        let Some(default) = pinned().first() else {
            return Ok(());
        };
        let manifest = manifest_of("uv")?;
        let listing = self.listing()?;
        let mut excludes = Excludes::new(self.root);
        let mut ranges: Vec<(String, String)> = Vec::new();
        let dirs = listing.files.iter().filter_map(|file| {
            let (dir, base) = file.rsplit_once('/')?;
            (base == manifest).then_some(dir)
        });
        for dir in iter::once("").chain(dirs) {
            if !takes_folder(self.root, &listing, dir, manifest, &mut excludes)? {
                continue;
            }
            let path = in_dir(dir, manifest);
            match requires_python(self.root, &path) {
                Ok(Some(range)) => ranges.push((path, range)),
                Ok(None) => {}
                Err(error) => self.unread.push(error.to_string()),
            }
        }
        if ranges.iter().all(|(_, range)| default.allowed_by(range)) {
            return Ok(());
        }
        let stated = |entries: &mut dyn Iterator<Item = &(String, String)>| {
            entries
                .map(|(path, range)| format!("{path} has requires-python = \"{range}\""))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let Some(chosen) = pinned()
            .iter()
            .find(|version| ranges.iter().all(|(_, range)| version.allowed_by(range)))
        else {
            let minors: Vec<&str> = pinned().iter().map(|v| v.minor.as_str()).collect();
            let narrow =
                stated(&mut ranges.iter().filter(|(_, range)| {
                    !pinned().iter().all(|version| version.allowed_by(range))
                }));
            return Err(refuse_at(DxError::failure(format!(
                "no Python that rules_dx pins ({}) fits every requires-python, and one build has one interpreter: {narrow}",
                minors.join(", ")
            ))));
        };
        let narrow = stated(
            &mut ranges
                .iter()
                .filter(|(_, range)| !default.allowed_by(range)),
        );
        let file = ModuleFile::parse(&self.text).map_err(refuse)?;
        let extension = respell_rules_dx(&self.repo, PYTHON_EXTENSION);
        let taken = file
            .calls_named("use_extension")
            .any(|call| call.binding.as_deref() == Some("python"));
        let unused = if taken { "dx_python" } else { "python" };
        let binding = file
            .extension_bindings(&extension, "python")
            .first()
            .map_or(unused, |&(binding, _)| binding)
            .to_owned();
        let used = ExtensionUse {
            binding: &binding,
            bzl: &extension,
            isolate: false,
            name: "python",
        };
        let selected = tag("toolchain", vec![("python_version", string(&chosen.minor))]);
        self.text = file
            .insert_extension_block(used, &[selected], &[])
            .map_err(refuse)?;
        self.notes.push(format!(
            "{MODULE_FILE}: python.toolchain selects Python {}, because {narrow}",
            chosen.minor
        ));
        Ok(())
    }

    fn cargo(&mut self) -> Result<(), AdoptError> {
        let (cargo, lock_name) = (hub_of("cargo")?, lock_of("cargo")?);
        let manifest = manifest_of("cargo")?;
        let dirs = self.lock_dirs(lock_name, manifest)?;
        if dirs.is_empty() {
            return Ok(());
        }
        let mut wired: Vec<String> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for file in self.files {
            let Ok(hubs) = file.cargo_hubs() else {
                self.notes.push(format!(
                    "a crate.from_cargo has computed arguments; {lock_name} not wired"
                ));
                return Ok(());
            };
            names.extend(hubs.iter().map(|hub| hub.name.to_owned()));
            wired.extend(
                hubs.iter()
                    .filter_map(|hub| dx_module_bazel::label_path(hub.cargo_lock?).ok()),
            );
        }
        let mut groups = Vec::new();
        for dir in dirs {
            let lock = in_dir(&dir, lock_name);
            if wired.contains(&lock) || !self.takes_cargo_lock(&dir, &lock, &names)? {
                continue;
            }
            let hub = self.free_hub_name(&cargo.hub, &dir, &names);
            let from_cargo = tag(
                "from_cargo",
                vec![
                    ("name", string(&hub)),
                    ("cargo_lock", string(&dir_label(&dir, lock_name))),
                    ("cargo_toml", string(&dir_label(&dir, manifest))),
                    ("incompatible_no_root_alias_targets", Arg::Bool(true)),
                    ("incompatible_no_root_crate_data", Arg::Bool(true)),
                    (
                        "platform_triples",
                        Arg::List(RUST_TRIPLES.map(str::to_owned).to_vec()),
                    ),
                ],
            );
            names.push(hub.clone());
            groups.push((hub, vec![from_cargo]));
        }
        self.add_free(cargo, groups)
    }

    fn declares_pnpm_builds(&self, manifest: &str) -> Result<bool, AdoptError> {
        let Some(text) = read_listed(self.root, manifest)? else {
            return Ok(false);
        };
        Ok(package_json(manifest, &text)?
            .get("pnpm")
            .is_some_and(|pnpm| {
                pnpm.get("allowBuilds").is_some() || pnpm.get("onlyBuiltDependencies").is_some()
            }))
    }

    fn exists(&self, rel: &str) -> bool {
        self.root.join(rel).is_file()
    }

    fn file_label(&self, rel: &str) -> String {
        rel.rsplit_once('/')
            .filter(|(folder, _)| dx_path::bazel_package::is_package_dir(&self.root.join(folder)))
            .map_or_else(
                || root_label(rel),
                |(folder, name)| format!("//{folder}:{name}"),
            )
    }

    fn free_hub_name(&self, hub: &str, dir: &str, names: &[String]) -> String {
        hub_name(hub, dir, &|name| {
            names.iter().any(|used| used == name)
                || !dir.is_empty() && self.files.iter().any(|file| file.defines_repo(name))
        })
    }

    fn go(&mut self) -> Result<(), AdoptError> {
        let go = hub_of("go")?;
        let root = match read_listed(self.root, &go.manifest)? {
            Some(text) => {
                let parsed = dx_gomod::parse_mod(&text).map_err(parse_error(&go.manifest, None))?;
                !parsed.require.is_empty()
            }
            None => false,
        };
        let mut dirs = self.go_folders(&go.manifest)?;
        if root {
            dirs.insert(0, String::new());
        }
        for dir in &dirs {
            self.stale_sum(&go.manifest, dir)?;
        }
        let Some(first) = dirs.first() else {
            return Ok(());
        };
        let Some(wired) = wired_go_files(self.files) else {
            self.notes.push(format!(
                "a go_deps.from_file has computed arguments; {} not wired",
                in_dir(first, &go.manifest)
            ));
            return Ok(());
        };
        let mut works: BTreeSet<String> = BTreeSet::new();
        let mut folders: Vec<GoFolder<'_>> = Vec::new();
        for dir in dirs {
            let manifest = in_dir(&dir, &go.manifest);
            let reader = wired.iter().find(|entry| entry.path == manifest);
            if reader.is_none() {
                match self.go_work_of(&dir) {
                    Some(Ok(work)) => {
                        let _new = works.insert(work);
                        continue;
                    }
                    Some(Err(error)) => {
                        let note = format!("{error}; its folders are not wired");
                        if !self.notes.contains(&note) {
                            self.notes.push(note);
                        }
                        continue;
                    }
                    None => {}
                }
            }
            let Some(text) = read_listed(self.root, &manifest)? else {
                continue;
            };
            match dx_gomod::parse_mod(&text) {
                Ok(parsed) if parsed.require.is_empty() => {}
                Ok(parsed) => {
                    if reader.is_some() || self.has_go_sum(&dir, &manifest, false)? {
                        folders.push(GoFolder {
                            dir,
                            manifest,
                            parsed,
                            reader,
                        });
                    }
                }
                Err(error) => {
                    if reader.is_none_or(|entry| entry.binding.is_some()) {
                        self.unread.push(format!("{manifest}: {error}; not wired"));
                    }
                }
            }
        }
        for group in go_groups(folders) {
            self.go_group(go, &group)?;
        }
        for work in works {
            self.go_work(go, &work, &wired)?;
        }
        Ok(())
    }

    fn stale_sum(&mut self, manifest: &str, dir: &str) -> Result<(), AdoptError> {
        let Some(mut sums) = read_listed(self.root, &in_dir(dir, lock_of("go")?))? else {
            return Ok(());
        };
        let Some(Ok(parsed)) =
            read_listed(self.root, &in_dir(dir, manifest))?.map(|text| dx_gomod::parse_mod(&text))
        else {
            return Ok(());
        };
        let mut siblings: BTreeSet<String> = BTreeSet::new();
        if let Some(Ok(work)) = self.go_work_of(dir) {
            let listed = read_listed(self.root, &work)?.unwrap_or_default();
            if dx_gomod::parse_work_replaces(&listed).map_err(parse_error(&work, None))? {
                return Ok(());
            }
            let read = read_go_work(&work, &listed).map_err(parse_error(&work, None))?;
            for folder in &read.folders {
                if let Some(Ok(sibling)) = read_listed(self.root, &in_dir(folder, manifest))?
                    .map(|text| dx_gomod::parse_mod(&text))
                {
                    let _new = siblings.insert(sibling.module);
                }
                let sum = in_dir(folder, lock_of("go")?);
                sums.push('\n');
                sums.push_str(&read_listed(self.root, &sum)?.unwrap_or_default());
            }
            sums.push('\n');
            sums.push_str(&read_listed(self.root, &format!("{work}.sum"))?.unwrap_or_default());
        }
        let summed: BTreeSet<(&str, &str)> = sums
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                let module = words.next()?;
                let version = words.next()?;
                Some((module, version.strip_suffix("/go.mod").unwrap_or(version)))
            })
            .collect();
        let missing = parsed
            .require
            .iter()
            .filter(|entry| !siblings.contains(&entry.module))
            .filter_map(|entry| {
                match parsed
                    .replacement_for(&entry.module, &entry.version)
                    .map(|replace| &replace.target)
                {
                    Some(GoReplacementTarget::FilePath(_)) => None,
                    Some(GoReplacementTarget::Module { module, version }) => {
                        Some((module, version))
                    }
                    None => Some((&entry.module, &entry.version)),
                }
            })
            .find(|(module, version)| !summed.contains(&(module.as_str(), version.as_str())));
        if let Some((module, version)) = missing {
            self.stale_sums.push(StaleSum {
                dir: dir.to_owned(),
                module: module.clone(),
                version: version.clone(),
            });
        }
        Ok(())
    }

    fn go_group(&mut self, go: &Hub, group: &[GoFolder<'_>]) -> Result<(), AdoptError> {
        let mut readers = group.iter().filter_map(|folder| folder.reader);
        let reader = readers.next();
        if let Some(first) = reader
            && let Some(other) = readers.find(|other| !first.is_same_use(other))
        {
            self.notes.push(format!(
                "{} and {} replace a module with a folder of the other, but {MODULE_FILE} reads them in separate `go_deps` uses, so a program can link a package twice. Remove one of the two uses, then run `dx generate --apply`",
                first.path, other.path
            ));
            for folder in group {
                self.go_group(go, slice::from_ref(folder))?;
            }
            return Ok(());
        }
        let tags: Vec<NewTag> = group
            .iter()
            .filter(|folder| folder.reader.is_none())
            .map(|folder| {
                let label = if folder.dir.is_empty() {
                    root_label(&folder.manifest)
                } else {
                    dir_label(&folder.dir, &go.manifest)
                };
                tag("from_file", vec![("go_mod", string(&label))])
            })
            .collect();
        let shared = reader.map_or_else(
            || group.iter().any(|folder| folder.dir.is_empty()),
            |entry| entry.shared,
        );
        if shared {
            return if tags.is_empty() {
                Ok(())
            } else {
                self.add(go, &tags, &[])
            };
        }
        let binding = reader.and_then(|entry| entry.binding.as_deref());
        if reader.is_some() && binding.is_none() {
            return Ok(());
        }
        let Some(named) = group
            .iter()
            .find(|folder| !group.iter().any(|other| other.replaces(folder)))
            .or_else(|| group.first())
        else {
            return Ok(());
        };
        if reader.is_none() && !self.allows_isolated_uses(&named.manifest)? {
            return Ok(());
        }
        let own: BTreeSet<&str> = group
            .iter()
            .map(|folder| folder.parsed.module.as_str())
            .collect();
        let modules: BTreeSet<&str> = group
            .iter()
            .flat_map(|folder| folder.parsed.direct_modules())
            .filter(|module| !own.contains(module))
            .collect();
        self.go_use(go, &named.dir, &tags, &modules, binding)
    }

    fn go_work(&mut self, go: &Hub, work: &str, wired: &[GoFile]) -> Result<(), AdoptError> {
        let named = wired.iter().find(|entry| entry.path == work);
        if named.is_some_and(|entry| entry.binding.is_none()) {
            return Ok(());
        }
        let text = read_listed(self.root, work)?.unwrap_or_default();
        let read = read_go_work(work, &text).map_err(parse_error(work, None))?;
        if let Some(outside) = read.outside {
            self.notes.push(format!(
                "{work} not wired: Bazel cannot follow `use {outside}`, which leaves the folder of {work}. Move the module below that folder, or move {work} up"
            ));
            return Ok(());
        }
        let mut used = Vec::new();
        for dir in &read.folders {
            let manifest = in_dir(dir, &go.manifest);
            if named.is_none() && wired.iter().any(|entry| entry.path == manifest) {
                self.notes.push(format!(
                    "{work} not wired: {MODULE_FILE} reads {manifest} on its own. Remove that `from_file`, then run `dx generate --apply`"
                ));
                return Ok(());
            }
            let Some(listed) = read_listed(self.root, &manifest)? else {
                self.notes.push(format!(
                    "{work} not wired: it uses {manifest}, which does not exist"
                ));
                return Ok(());
            };
            match dx_gomod::parse_mod(&listed) {
                Ok(parsed) => used.push((dir, manifest, parsed)),
                Err(error) => {
                    self.notes
                        .push(format!("{manifest}: {error}; {work} not wired"));
                    return Ok(());
                }
            }
        }
        let own: BTreeSet<&str> = used
            .iter()
            .map(|(_, _, parsed)| parsed.module.as_str())
            .collect();
        let modules: BTreeSet<&str> = used
            .iter()
            .flat_map(|(_, _, parsed)| parsed.direct_modules())
            .filter(|module| !own.contains(module))
            .collect();
        if modules.is_empty() {
            return Ok(());
        }
        let mut is_missing_sum = false;
        for (dir, manifest, parsed) in &used {
            let needs_sum = parsed
                .require
                .iter()
                .any(|entry| !own.contains(entry.module.as_str()));
            let sum = in_dir(dir, lock_of("go")?);
            let needs_sibling = parsed
                .require
                .iter()
                .any(|entry| own.contains(entry.module.as_str()));
            if needs_sum && !self.has_go_sum(dir, manifest, needs_sibling)? {
                is_missing_sum = true;
            }
            if !needs_sum && !parsed.require.is_empty() && !self.exists(&sum) {
                self.notes.push(format!(
                    "{work} not wired: Bazel needs {sum}, which Go leaves out when a module only uses modules of its workspace. Create an empty {sum}, then run `dx generate --apply`"
                ));
                return Ok(());
            }
        }
        if is_missing_sum {
            return Ok(());
        }
        let folder = work
            .strip_suffix(GO_WORK)
            .unwrap_or_default()
            .trim_end_matches('/');
        let label = if folder.is_empty() {
            root_label(GO_WORK)
        } else {
            dir_label(folder, GO_WORK)
        };
        let mut from_file = vec![("go_work", string(&label))];
        if requires_two_versions(used.iter().map(|(_, _, parsed)| parsed), &own) {
            from_file.push(("fail_on_version_conflict", Arg::Bool(false)));
        }
        if named.is_none() && folder.is_empty() && !wired.iter().any(|entry| entry.shared) {
            return self.add(go, &[tag("from_file", from_file)], &[]);
        }
        if named.is_none() && !self.allows_isolated_uses(work)? {
            return Ok(());
        }
        let binding = named.and_then(|entry| entry.binding.as_deref());
        let tags = if binding.is_some() {
            Vec::new()
        } else {
            vec![tag("from_file", from_file)]
        };
        self.go_use(go, folder, &tags, &modules, binding)
    }

    fn go_use(
        &mut self,
        go: &Hub,
        dir: &str,
        tags: &[NewTag],
        modules: &BTreeSet<&str>,
        wired: Option<&str>,
    ) -> Result<(), AdoptError> {
        let file = ModuleFile::parse(&self.text).map_err(refuse)?;
        let renamed = file.go_deps_repo_names().map_err(refuse)?;
        let repos: BTreeSet<String> = modules
            .iter()
            .copied()
            .map(|module| {
                renamed
                    .iter()
                    .find(|entry| {
                        wired.is_some() && entry.isolated == wired && entry.path == module
                    })
                    .map_or_else(
                        || dx_gomod::repository_name(module),
                        |entry| entry.name.to_owned(),
                    )
            })
            .collect();
        if repos.is_empty() {
            return Ok(());
        }
        let folder = identifier(dir);
        let binding = wired.map_or_else(
            || {
                hub_name(go.extension_name(), &folder, &|name| {
                    self.files
                        .iter()
                        .copied()
                        .chain([&file])
                        .flat_map(|module| module.calls_named("use_extension"))
                        .any(|call| call.binding.as_deref() == Some(name))
                })
            },
            str::to_owned,
        );
        let imports: Vec<RepoImport> = repos
            .into_iter()
            .map(|repo| RepoImport {
                alias: hub_name(&identifier(&repo), &folder, &|name| {
                    self.files
                        .iter()
                        .copied()
                        .chain([&file])
                        .any(|module| module.defines_repo(name))
                }),
                repo,
            })
            .collect();
        let imported = file.repo_imports(&binding);
        if tags.is_empty()
            && imports
                .iter()
                .all(|import| imported.iter().any(|entry| entry.repo == import.repo))
        {
            return Ok(());
        }
        let used = ExtensionUse {
            binding: &binding,
            bzl: &respell_rules_dx(&self.repo, &go.extension),
            isolate: true,
            name: go.extension_name(),
        };
        self.text = file
            .insert_extension_block(used, tags, &imports)
            .map_err(refuse)?;
        Ok(())
    }

    fn go_folders(&self, manifest: &str) -> Result<Vec<String>, AdoptError> {
        let listing = self.listing()?;
        let mut used: BTreeSet<&str> = BTreeSet::new();
        let code = listing
            .files
            .iter()
            .filter(|file| Path::new(file).extension().is_some_and(|ext| ext == "go"));
        for file in code {
            let mut path = file.as_str();
            while let Some((parent, _)) = path.rsplit_once('/') {
                if listing.has(&in_dir(parent, manifest)) {
                    let _new = used.insert(parent);
                    break;
                }
                path = parent;
            }
        }
        let mut dirs = self.lock_dirs(manifest, manifest)?;
        dirs.retain(|dir| used.contains(dir.as_str()));
        Ok(dirs)
    }

    fn listing(&self) -> Result<Arc<Listing>, AdoptError> {
        if let Some(listing) = self.tree_files.get() {
            return Ok(Arc::clone(listing));
        }
        let listing = self
            .tree
            .listing()
            .map_err(|error| AdoptError::path_io(self.root, &error))?;
        Ok(Arc::clone(self.tree_files.get_or_init(|| listing)))
    }

    fn lock_dirs(&self, lock: &str, manifest: &str) -> Result<Vec<String>, AdoptError> {
        folders_with(self.root, &*self.listing()?, lock, manifest)
    }

    fn lock_tag(&mut self, ecosystem: &str) -> Result<(), AdoptError> {
        let eco = hub_of(ecosystem)?;
        let (Some(lock_pattern), Some(tag_name)) = (eco.lock.as_deref(), eco.tag.as_deref()) else {
            return Ok(());
        };
        if self.files.iter().any(|file| {
            !file
                .hub_bindings(&eco.extension, eco.extension_name())
                .is_empty()
        }) {
            return Ok(());
        }
        if self.root_file(&eco.manifest)?.is_none() {
            return Ok(());
        }
        let Some(lock) = self.root_file(lock_pattern)? else {
            if ecosystem == "hex"
                && let Some(reason) = unsupported_mix_lock(self.root)?
            {
                self.notes
                    .push(format!("{lock_pattern} not created: {reason}"));
            }
            return Ok(());
        };
        let tags = vec![tag(
            tag_name,
            vec![
                ("name", string(&eco.hub)),
                (eco.lock_attr(), string(&root_label(&lock))),
            ],
        )];
        self.add(eco, &tags, &[eco.hub.as_str()])
    }

    fn deno(&mut self) -> Result<(), AdoptError> {
        let deno = hub_of("deno")?;
        let lock_file = lock_of("deno")?;
        let npm_manifest = manifest_of("npm")?;
        let mut wired: Vec<String> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for file in self.files {
            for wiring in file.deno_locks().map_err(refuse)? {
                names.push(wiring.name.to_owned());
                wired.extend(dx_module_bazel::label_path(wiring.lock).ok());
            }
        }
        let mut groups = Vec::new();
        for dir in self.lock_dirs(lock_file, lock_file)? {
            let lock = in_dir(&dir, lock_file);
            if wired.contains(&lock)
                || self.exists(&in_dir(&dir, npm_manifest))
                || !DENO_CONFIGS
                    .iter()
                    .any(|config| self.exists(&in_dir(&dir, config)))
            {
                continue;
            }
            let hub = self.free_hub_name(&deno.hub, &dir, &names);
            let label = if dir.is_empty() {
                root_label(lock_file)
            } else {
                dir_label(&dir, lock_file)
            };
            let attributes = vec![("name", string(&hub)), ("lock", string(&label))];
            names.push(hub.clone());
            groups.push((hub, vec![tag("lock", attributes)]));
        }
        self.add_free(deno, groups)
    }

    fn maven(&mut self) -> Result<(), AdoptError> {
        let maven = hub_of("maven")?;
        let (Some(lock_name), Some(tag_name)) = (maven.lock.as_deref(), maven.tag.as_deref())
        else {
            return Ok(());
        };
        if !self.exists(&maven.manifest) || !self.exists(lock_name) {
            return Ok(());
        }
        if self.files.iter().any(|file| {
            !file
                .hub_bindings(&maven.extension, maven.extension_name())
                .is_empty()
        }) {
            return Ok(());
        }
        self.add_maven(maven, tag_name, lock_name, &[])
    }

    fn add_maven(
        &mut self,
        maven: &Hub,
        tag_name: &str,
        lock_name: &str,
        repositories: &[String],
    ) -> Result<(), AdoptError> {
        let mut install = vec![
            ("name", string(&maven.hub)),
            ("lock_file", string(&root_label(lock_name))),
        ];
        if !repositories.is_empty() {
            install.push(("repositories", Arg::List(repositories.to_vec())));
        }
        let tags = vec![
            tag(
                tag_name,
                vec![
                    ("name", string(&maven.hub)),
                    (
                        "libs_versions_toml",
                        string(&self.file_label(&maven.manifest)),
                    ),
                ],
            ),
            tag("install", install),
        ];
        self.add(maven, &tags, &[maven.hub.as_str()])
    }

    fn maven_repositories(&mut self, repositories: &[String]) -> Result<(), AdoptError> {
        let maven = hub_of("maven")?;
        let (Some(lock_name), Some(tag_name)) = (maven.lock.as_deref(), maven.tag.as_deref())
        else {
            return Ok(());
        };
        let mut bound = false;
        let mut listed: BTreeSet<&str> = BTreeSet::new();
        for file in self.files {
            bound |= !file
                .hub_bindings(&maven.extension, maven.extension_name())
                .is_empty();
            listed.extend(file.maven_repositories(&maven.hub).map_err(refuse)?);
        }
        let missing: Vec<&str> = repositories
            .iter()
            .map(String::as_str)
            .filter(|url| !listed.contains(url))
            .collect();
        if !bound && self.exists(&maven.manifest) {
            let before = self.text.len();
            self.add_maven(maven, tag_name, lock_name, repositories)?;
            if self.text.len() != before {
                if !self.exists(lock_name) {
                    self.unwritten_locks.push(lock_name.to_owned());
                }
                return Ok(());
            }
        }
        if !missing.is_empty() {
            self.notes.push(format!(
                "{MODULE_FILE}: add to repositories of the maven install, which your build declares: {}",
                missing.join(", ")
            ));
        }
        Ok(())
    }

    fn npm(&mut self) -> Result<(), AdoptError> {
        let npm = hub_of("npm")?;
        let npm_manifest = manifest_of("npm")?;
        let lock_dirs = self.lock_dirs(lock_of("npm")?, npm_manifest)?;
        if lock_dirs.is_empty() {
            return Ok(());
        }
        let Ok(wired) = self.wired_pnpm_locks() else {
            self.notes.push(format!(
                "an npm.npm_translate_lock has computed arguments; cannot tell whether {} is wired",
                lock_of("npm")?
            ));
            return Ok(());
        };
        let mut dirs: Vec<String> = Vec::new();
        for dir in lock_dirs {
            let lock = in_dir(&dir, lock_of("npm")?);
            if wired.contains(&lock) {
                continue;
            }
            match npm_folder_takes_hub(self.root, &dir) {
                Ok(true) => match self.unread_pnpm_lock(&lock)? {
                    Some(failure) => self.unread.push(failure),
                    None => dirs.push(dir),
                },
                Ok(false) => {}
                Err(error) => self.unread.push(format!("{error}; {lock} not wired")),
            }
        }
        if dirs.is_empty() {
            return Ok(());
        }
        let mut names: Vec<String> = Vec::new();
        for file in self.files {
            let locks = file.npm_translate_locks().map_err(refuse)?;
            names.extend(locks.iter().map(|lock| lock.name.to_owned()));
        }
        let mut groups = Vec::new();
        for dir in dirs {
            let lock = dir_label(&dir, lock_of("npm")?);
            let hub = self.free_hub_name(&npm.hub, &dir, &names);
            let mut attributes = vec![("name", string(&hub)), ("pnpm_lock", string(&lock))];
            let npmrc = in_dir(&dir, NPMRC);
            if self.exists(&npmrc) {
                attributes.push(("npmrc", string(&dir_label(&dir, NPMRC))));
                if git_ignores(self.root, Path::new(&npmrc)) {
                    self.notes.push(format!(
                        "{npmrc} is git-ignored, but {MODULE_FILE} has to name it; {hub} fails in a clone or CI without that file. Commit it without tokens, or create it there before Bazel runs"
                    ));
                }
            }
            self.note_ignored_lock(&in_dir(&dir, lock_of("npm")?), &hub);
            names.push(hub.clone());
            groups.push((hub, vec![tag("npm_translate_lock", attributes)]));
        }
        self.add_free(npm, groups)
    }

    fn unread_pnpm_lock(&self, lock: &str) -> Result<Option<String>, AdoptError> {
        let Some(text) = read_listed(self.root, lock)? else {
            return Ok(None);
        };
        Ok(dx_lockfiles::pnpm::lock(&text).err().map(|error| {
            let folder = lock.rsplit_once('/').map_or(".", |(folder, _)| folder);
            format!(
                "{lock}: {error}; not wired. Run `npx pnpm@10 install --lockfile-only` in {folder}, then `dx generate --apply`"
            )
        }))
    }

    fn pnpm_settings(&self) -> Result<Vec<PnpmSettings>, AdoptError> {
        let mut found: Vec<PnpmSettings> = Vec::new();
        let Ok(wired) = self.wired_pnpm_locks() else {
            return Ok(found);
        };
        for path in wired {
            let beside = |name: &str| match path.rsplit_once('/') {
                Some((dir, _)) => format!("{dir}/{name}"),
                None => name.to_owned(),
            };
            let workspace = beside("pnpm-workspace.yaml");
            if !self.exists(&path) || found.iter().any(|known| known.path == workspace) {
                continue;
            }
            if self.declares_pnpm_builds(&beside(manifest_of("npm")?))? {
                continue;
            }
            let edited = match read_listed(self.root, &workspace)? {
                None => Some(PNPM_SETTINGS.to_owned()),
                Some(text) => dx_lockfiles::pnpm::with_build_settings(&text).map_err(|error| {
                    AdoptError::ParseFile {
                        detail: DxError::failure(error.to_string()),
                        path: workspace.clone(),
                    }
                })?,
            };
            if let Some(text) = edited {
                found.push(PnpmSettings {
                    path: workspace,
                    text,
                });
            }
        }
        Ok(found)
    }

    fn pub_(&mut self) -> Result<(), AdoptError> {
        let pubs = hub_of("pub")?;
        let lock_name = lock_of("pub")?;
        let dirs = self.lock_dirs(lock_name, &pubs.manifest)?;
        if dirs.is_empty() {
            return Ok(());
        }
        let mut wired: Vec<String> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for file in self.files {
            let Ok(locks) = file.pub_locks() else {
                self.notes.push(format!(
                    "a pub.from_lock has computed arguments; {lock_name} not wired"
                ));
                return Ok(());
            };
            names.extend(locks.iter().map(|lock| lock.name.to_owned()));
            wired.extend(
                locks
                    .iter()
                    .filter_map(|lock| dx_module_bazel::label_path(lock.lock).ok()),
            );
        }
        let has_root = self.exists(&pubs.manifest);
        let local = self.pub_local_packages(&dirs, &pubs.manifest)?;
        let mut flutter = pubs.clone();
        FLUTTER_EXTENSION.clone_into(&mut flutter.extension);
        let (mut dart, mut flutter_groups) = (Vec::new(), Vec::new());
        for dir in dirs {
            let lock = in_dir(&dir, lock_name);
            if wired.contains(&lock) {
                continue;
            }
            let resolve = match self.pub_resolved_packages(&dir, &lock, &local)? {
                Ok(found) => found,
                Err(error) => {
                    self.unread.push(format!("{lock}: {error}; not wired"));
                    continue;
                }
            };
            let takes_plain_name = names.is_empty()
                && !has_root
                && !self.files.iter().any(|file| file.defines_repo(&pubs.hub));
            let named_after = if takes_plain_name { "" } else { dir.as_str() };
            let hub = self.free_hub_name(&pubs.hub, named_after, &names);
            let mut attributes = vec![
                ("name", string(&hub)),
                ("lock", string(&dir_label(&dir, lock_name))),
            ];
            if !resolve.is_empty() {
                attributes.push(("resolve", Arg::Dict(resolve)));
            }
            let is_flutter = flutter_pubspec(self.root, &in_dir(&dir, &pubs.manifest))
                .map_err(|error| sets_refused(&error))?;
            let groups = if is_flutter {
                &mut flutter_groups
            } else {
                &mut dart
            };
            names.push(hub.clone());
            groups.push((hub, vec![tag("from_lock", attributes)]));
        }
        self.add_free(pubs, dart)?;
        self.add_free(&flutter, flutter_groups)
    }

    fn pub_local_packages(
        &self,
        dirs: &[String],
        manifest: &str,
    ) -> Result<BTreeMap<String, Option<String>>, AdoptError> {
        let mut local = BTreeMap::new();
        for dir in dirs {
            let pubspec = read_listed(self.root, &in_dir(dir, manifest))?.unwrap_or_default();
            if let Some(name) = pubspec_name(&pubspec) {
                let label = (!local.contains_key(name)).then(|| dir_label(dir, name));
                local.extend([(name.to_owned(), label)]);
            }
        }
        Ok(local)
    }

    fn pub_resolved_packages(
        &self,
        dir: &str,
        lock: &str,
        local: &BTreeMap<String, Option<String>>,
    ) -> Result<Result<Vec<(String, String)>, dx_lockfiles::Error>, AdoptError> {
        let text = read_listed(self.root, lock)?.unwrap_or_default();
        if text.trim().is_empty() {
            return Ok(Ok(Vec::new()));
        }
        let packages = match pubspec_lock::packages(&text) {
            Ok(packages) => packages,
            Err(error) => return Ok(Err(error)),
        };
        let listing = self.listing()?;
        let manifest = manifest_of("pub")?;
        let found = packages
            .into_iter()
            .filter_map(|package| {
                let path = match package.source {
                    Source::Path(path) => path,
                    Source::Hosted(_) => {
                        let label = local.get(&package.name).cloned().flatten()?;
                        return Some((package.name, label));
                    }
                    Source::Git(_) | Source::Sdk => return None,
                };
                if Path::new(&path).is_absolute() {
                    return None;
                }
                let folder = joined(dir, &path)?;
                let pubspec = in_dir(&folder, manifest);
                (self.exists(&pubspec) && !listing.in_nested_module(&pubspec)).then(|| {
                    let label = dir_label(&folder, &package.name);
                    (package.name, label)
                })
            })
            .collect();
        Ok(Ok(found))
    }

    fn report_missing_locks(&mut self) {
        let mut labels: Vec<String> = Vec::new();
        for file in self.files {
            let named = [
                file.cargo_hubs().map(|hubs| {
                    hubs.iter()
                        .filter_map(|hub| hub.cargo_lock.map(str::to_owned))
                        .collect()
                }),
                file.uv_projects().map(|projects| {
                    projects
                        .iter()
                        .map(|project| project.lock.to_owned())
                        .collect()
                }),
                file.npm_translate_locks().map(|locks| {
                    locks
                        .iter()
                        .filter_map(|lock| lock.pnpm_lock.map(str::to_owned))
                        .collect::<Vec<_>>()
                }),
            ];
            for found in named {
                match found {
                    Ok(found) => labels.extend(found),
                    Err(error) => self
                        .notes
                        .push(format!("{error}; cannot check that its lock exists")),
                }
            }
        }
        for label in labels {
            if let Ok(path) = dx_module_bazel::label_path(&label)
                && !self.exists(&path)
            {
                self.notes
                    .push(format!("{MODULE_FILE} names {label}, but {path} is gone"));
            }
        }
    }

    fn root_file(&self, pattern: &str) -> Result<Option<String>, AdoptError> {
        root_match(self.root, pattern).map_err(read_error(self.root, pattern))
    }

    fn takes_cargo_lock(
        &mut self,
        dir: &str,
        lock: &str,
        names: &[String],
    ) -> Result<bool, AdoptError> {
        if dir.is_empty() {
            let hub = &hub_of("cargo")?.hub;
            if names.contains(hub) {
                self.notes.push(format!(
                    "crate.from_cargo \"{hub}\" reads another lock; {lock} not wired"
                ));
                return Ok(false);
            }
            return Ok(true);
        }
        if is_vendored(self.root, dir) {
            return Ok(false);
        }
        match cargo_workspace_above(self.root, dir) {
            Ok(None) => Ok(true),
            Ok(Some(workspace)) => {
                self.notes.push(format!(
                    "{lock} not wired: Cargo does not read it, because the workspace of {workspace} covers its folder. Delete {lock}, or add the folder to `exclude` in {workspace}"
                ));
                Ok(false)
            }
            Err(error) => {
                self.notes.push(format!("{error}; {lock} not wired"));
                Ok(false)
            }
        }
    }

    fn allows_isolated_uses(&mut self, path: &str) -> Result<bool, AdoptError> {
        if self.preset_comes {
            return Ok(true);
        }
        let lines = own_rc_lines(self.root).map_err(|unread| AdoptError::ReadFile {
            detail: unread.error.to_string(),
            path: unread.rel,
        })?;
        let allowed = dx_rc::any_unscoped_line_sets(&lines, &[ISOLATED_USES]);
        if !allowed {
            self.notes.push(format!(
                "{path} not wired: no .bazelrc line sets {ISOLATED_USES}, which a second {} needs. Run `dx init --apply` to import the dx preset, then `dx generate --apply`",
                manifest_of("go")?
            ));
        }
        Ok(allowed)
    }

    fn has_go_sum(
        &mut self,
        dir: &str,
        manifest: &str,
        needs_sibling: bool,
    ) -> Result<bool, AdoptError> {
        let sum = in_dir(dir, lock_of("go")?);
        if self.exists(&sum) {
            return Ok(true);
        }
        let fix = if needs_sibling {
            let folder = if dir.is_empty() {
                String::new()
            } else {
                format!(" in {dir}")
            };
            format!(
                "Run `go mod tidy`{folder} (without Go on your machine: `bazel run @@rules_go+//go -- mod tidy`), then `dx generate --apply`"
            )
        } else {
            self.unsummed.push(dir.to_owned());
            "`dx generate --apply` writes it".to_owned()
        };
        self.notes
            .push(format!("{manifest} not wired: {sum} is missing. {fix}"));
        Ok(false)
    }

    fn go_work_of(&self, dir: &str) -> Option<Result<String, AdoptError>> {
        let work = Path::new(dir)
            .ancestors()
            .map(|above| in_dir(&above.to_string_lossy(), GO_WORK))
            .find(|work| self.exists(work))?;
        let listed = read_listed(self.root, &work).and_then(|text| {
            read_go_work(&work, &text.unwrap_or_default()).map_err(parse_error(&work, None))
        });
        match listed {
            Ok(read) => read
                .folders
                .iter()
                .any(|folder| folder == dir)
                .then_some(Ok(work)),
            Err(error) => Some(Err(error)),
        }
    }

    fn uv(&mut self) -> Result<(), AdoptError> {
        let uv = hub_of("uv")?;
        let dirs = self.lock_dirs(lock_of("uv")?, manifest_of("uv")?)?;
        if dirs.is_empty() {
            return Ok(());
        }
        let mut wired: Vec<String> = Vec::new();
        let mut declared: Vec<String> = Vec::new();
        for file in self.files {
            let Ok(projects) = file.uv_projects() else {
                self.notes.push(format!(
                    "a uv.project has computed arguments; {} not wired",
                    lock_of("uv")?
                ));
                return Ok(());
            };
            wired.extend(
                projects
                    .iter()
                    .filter_map(|project| dx_module_bazel::label_path(project.lock).ok()),
            );
            declared.extend(
                file.calls_named("uv.declare_hub")
                    .filter_map(|call| call.str("hub_name").map(str::to_owned)),
            );
        }
        let binds_root = self.files.iter().any(|file| binds_name(file, uv));
        let mut groups = Vec::new();
        for dir in dirs {
            if wired.contains(&in_dir(&dir, lock_of("uv")?)) || dir.is_empty() && binds_root {
                continue;
            }
            let hub = if dir.is_empty() {
                uv.hub.clone()
            } else {
                self.free_hub_name(&uv.hub, &dir, &declared)
            };
            let mut tags = Vec::new();
            if !declared.contains(&hub) {
                tags.push(tag("declare_hub", vec![("hub_name", string(&hub))]));
                declared.push(hub.clone());
            }
            tags.push(tag(
                "project",
                vec![
                    ("hub_name", string(&hub)),
                    ("pyproject", string(&dir_label(&dir, manifest_of("uv")?))),
                    ("lock", string(&dir_label(&dir, lock_of("uv")?))),
                ],
            ));
            self.note_ignored_lock(&in_dir(&dir, lock_of("uv")?), &hub);
            groups.push((hub, tags));
        }
        self.add_free(uv, groups)
    }

    fn uv_members(&mut self) -> Result<(), AdoptError> {
        let uv = hub_of("uv")?;
        let text = self.text.clone();
        let planned = ModuleFile::parse(&text).map_err(refuse)?;
        let files: Vec<&ModuleFile> = iter::once(&planned)
            .chain(self.files.iter().copied().skip(1))
            .collect();
        let mut locks: BTreeSet<&str> = BTreeSet::new();
        let mut overridden: Vec<(&str, Option<&str>)> = Vec::new();
        for file in &files {
            if let Ok(projects) = file.uv_projects() {
                locks.extend(projects.iter().map(|project| project.lock));
            }
            for (binding, _) in file.hub_bindings(&uv.extension, uv.extension_name()) {
                let tag_name = format!("{binding}.override_package");
                overridden.extend(
                    file.calls()
                        .iter()
                        .filter(|call| call.name == tag_name)
                        .filter_map(|call| Some((call.str("name")?, call.str("lock")))),
                );
            }
        }
        let mut tags = Vec::new();
        for label in locks {
            let Ok(path) = dx_module_bazel::label_path(label) else {
                continue;
            };
            for (name, target) in self.uv_member_targets(&path)? {
                let done = overridden.iter().any(|&(named, lock)| {
                    pep503_name(named) == name && lock.is_none_or(|lock| lock == label)
                });
                if !done {
                    tags.push(tag(
                        "override_package",
                        vec![
                            ("name", string(&name)),
                            ("lock", string(label)),
                            ("target", string(&target)),
                        ],
                    ));
                }
            }
        }
        if tags.is_empty() {
            return Ok(());
        }
        self.add(uv, &tags, &[])
    }

    fn uv_member_targets(&mut self, path: &str) -> Result<Vec<(String, String)>, AdoptError> {
        let Some(text) = read_if_exists(self.root, path)?.filter(|text| !text.trim().is_empty())
        else {
            return Ok(Vec::new());
        };
        let lock = match uv_lock::lock(&text) {
            Ok(lock) => lock,
            Err(error) => {
                self.notes
                    .push(format!("{path} not read for workspace members: {error}"));
                return Ok(Vec::new());
            }
        };
        let dir = path.rsplit_once('/').map_or("", |split| split.0);
        let project = self.uv_project_name(dir)?;
        let mut targets = Vec::new();
        for package in lock.packages {
            let uv_lock::Source::Editable(source) = package.source else {
                continue;
            };
            if source == "." || project.as_ref() == Some(&package.name) {
                continue;
            }
            let target = match joined(dir, &source) {
                Some(member) => self.python_package(&member, &package.name)?,
                None => None,
            };
            match target {
                Some(target) => targets.push((package.name, format!("//{target}"))),
                None => self.notes.push(format!(
                    "no Python package found for {} of {path}; add `uv.override_package` with `target` for it",
                    package.name
                )),
            }
        }
        Ok(targets)
    }

    fn uv_project_name(&self, dir: &str) -> Result<Option<String>, AdoptError> {
        let manifest = in_dir(dir, manifest_of("uv")?);
        Ok(read_if_exists(self.root, &manifest)?
            .and_then(|text| text.parse::<toml::Table>().ok())
            .and_then(|table| {
                let name = table.get("project")?.get("name")?.as_str()?;
                Some(pep503_name(name))
            }))
    }

    fn python_package(&self, member: &str, name: &str) -> Result<Option<String>, AdoptError> {
        let module = name.replace('-', "_");
        let listing = self.listing()?;
        let packages: BTreeSet<&str> = listing
            .files
            .iter()
            .filter_map(|file| file.strip_suffix("/__init__.py"))
            .collect();
        let sources = in_dir(member, "src");
        for candidate in [in_dir(&sources, &module), in_dir(member, &module)] {
            if packages.contains(candidate.as_str()) {
                return Ok(Some(candidate));
            }
        }
        let mut below = packages.iter().filter(|package| {
            package
                .rsplit_once('/')
                .is_some_and(|split| split.0 == sources)
        });
        let only = below.next().filter(|_| below.next().is_none());
        Ok(only.map(|package| (*package).to_owned()))
    }

    fn note_ignored_lock(&mut self, lock: &str, hub: &str) {
        if git_ignores(self.root, Path::new(lock)) {
            self.notes.push(format!(
                "{lock} is git-ignored, but {MODULE_FILE} has to name it; {hub} fails in a clone or CI without that file. Commit it"
            ));
        }
    }

    fn pnpm(&mut self) -> Result<(), AdoptError> {
        let planned = ModuleFile::parse(&self.text).map_err(refuse)?;
        let files = self.files.iter().copied().chain([&planned]);
        if pnpm_locks(files).is_ok_and(|locks| !locks.is_empty()) {
            add_pnpm(self)?;
        }
        Ok(())
    }

    fn wired_pnpm_locks(&self) -> Result<Vec<String>, ModuleError> {
        pnpm_locks(self.files.iter().copied())
    }
}

fn free_binding(file: &ModuleFile, eco: &Hub, extension: &str) -> String {
    if let Some(shared) = file
        .extension_bindings(extension, eco.extension_name())
        .iter()
        .find(|bound| !file.is_isolated(bound.0, bound.1))
    {
        return shared.0.to_owned();
    }
    let taken: Vec<&str> = file
        .calls_named("use_extension")
        .filter_map(|call| call.binding.as_deref())
        .collect();
    if !taken.contains(&eco.extension_name()) {
        return eco.extension_name().to_owned();
    }
    (1u32..=u32::MAX)
        .map(|number| match number {
            1 => format!("dx_{}", eco.extension_name()),
            other => format!("dx_{}_{other}", eco.extension_name()),
        })
        .find(|name| !taken.contains(&name.as_str()))
        .unwrap_or_default()
}

fn pnpm_locks<'file>(
    files: impl Iterator<Item = &'file ModuleFile>,
) -> Result<Vec<String>, ModuleError> {
    let mut locks = Vec::new();
    for file in files {
        locks.extend(
            file.npm_translate_locks()?
                .into_iter()
                .filter_map(|lock| dx_module_bazel::label_path(lock.pnpm_lock?).ok()),
        );
    }
    Ok(locks)
}

fn binds_name(file: &ModuleFile, eco: &Hub) -> bool {
    let bindings: Vec<&str> = file
        .hub_bindings(&eco.extension, eco.extension_name())
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    file.calls_named("use_repo").any(|call| {
        matches!(call.positional.first(), Some(Value::Ident(ident)) if bindings.contains(&ident.as_str()))
            && (call.named.iter().any(|entry| entry.0 == eco.hub)
                || call
                    .positional
                    .iter()
                    .any(|arg| matches!(*arg, Value::Str(ref text) if text.value == eco.hub)))
    })
}

#[inline]
pub fn plan_lock_hubs(tree: &SourceTree) -> Result<LockHubs, AdoptError> {
    plan_with(tree, add_hubs)
}

#[inline]
pub fn plan_maven_repositories(
    tree: &SourceTree,
    repositories: &[String],
) -> Result<LockHubs, AdoptError> {
    plan_with(tree, |plan| plan.maven_repositories(repositories))
}

#[inline]
pub fn plan_lock_hubs_for_init(tree: &SourceTree, module: String) -> Result<LockHubs, AdoptError> {
    let preset_comes = inspect_preset(tree.root())?.will_import();
    plan_over(tree, module, |plan| {
        plan.preset_comes = preset_comes;
        add_hubs(plan)?;
        plan.python_version()
    })
}

fn add_hubs(plan: &mut Planner<'_>) -> Result<(), AdoptError> {
    plan.report_missing_locks();
    plan.cargo()?;
    plan.uv()?;
    plan.uv_members()?;
    plan.npm()?;
    plan.pnpm()?;
    plan.deno()?;
    plan.pub_()?;
    plan.go()?;
    plan.maven()?;
    for ecosystem in lock_tag_ecosystems() {
        plan.lock_tag(ecosystem)?;
    }
    Ok(())
}

#[inline]
pub fn plan_pnpm_settings(tree: &SourceTree) -> Result<Vec<PnpmSettings>, AdoptError> {
    let mut found = Vec::new();
    drop(plan_with(tree, |plan| {
        found = plan.pnpm_settings()?;
        Ok(())
    })?);
    Ok(found)
}

#[inline]
pub fn plan_pnpm_tool(tree: &SourceTree) -> Result<LockHubs, AdoptError> {
    plan_with(tree, add_pnpm)
}

#[inline]
pub fn wires_npm_folder(tree: &SourceTree, dir: &str) -> Result<bool, AdoptError> {
    let manifest = manifest_of("npm")?;
    let mut is_wired = false;
    drop(plan_with(tree, |plan| {
        is_wired = takes_folder(
            plan.root,
            &*plan.listing()?,
            dir,
            manifest,
            &mut Excludes::new(plan.root),
        )? && npm_folder_takes_hub(plan.root, dir)?;
        Ok(())
    })?);
    Ok(is_wired)
}

fn add_pnpm(plan: &mut Planner<'_>) -> Result<(), AdoptError> {
    let pnpm = hub_of("pnpm")?;
    if plan.files.iter().any(|file| binds_name(file, pnpm)) {
        return Ok(());
    }
    plan.add(pnpm, &[], &[pnpm.hub.as_str()])
}

fn plan_with(
    tree: &SourceTree,
    run: impl FnOnce(&mut Planner<'_>) -> Result<(), AdoptError>,
) -> Result<LockHubs, AdoptError> {
    match read_if_exists(tree.root(), MODULE_FILE)? {
        Some(text) => plan_over(tree, text, run),
        None => Ok(LockHubs::default()),
    }
}

fn plan_over(
    tree: &SourceTree,
    text: String,
    run: impl FnOnce(&mut Planner<'_>) -> Result<(), AdoptError>,
) -> Result<LockHubs, AdoptError> {
    let root = tree.root();
    let loaded = dx_module_bazel::load_with_includes_labeled(&text, &|label: &str| {
        module_include(root, label)
    })
    .map_err(|error| error.into_error(refuse_at))?;
    let files: Vec<&ModuleFile> = loaded.iter().map(|entry| &entry.1).collect();

    let repo = rules_dx_repo_of_files(&loaded)
        .map_err(refuse_at)?
        .to_owned();
    let mut plan = Planner {
        files: &files,
        notes: Vec::new(),
        preset_comes: false,
        repo,
        root,
        text: text.clone(),
        tree,
        tree_files: OnceCell::new(),
        unread: Vec::new(),
        unwritten_locks: Vec::new(),
        unsummed: Vec::new(),
        stale_sums: Vec::new(),
    };
    run(&mut plan)?;
    let edit = (plan.text != text).then(|| ModuleEdit {
        new: plan.text.clone(),
        old: text,
        path: MODULE_FILE.to_owned(),
    });
    Ok(LockHubs {
        edit,
        notes: plan.notes,
        unread: plan.unread,
        unwritten_locks: plan.unwritten_locks,
        unsummed: plan.unsummed,
        stale_sums: plan.stale_sums,
    })
}
