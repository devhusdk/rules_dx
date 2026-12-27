use super::folders::{folders_with, takes_folder};
use super::lookup::{hub_of, lock_of, manifest_of, refuse, refuse_at};
use super::paths::{
    Excludes, dir_label, hub_name, identifier, in_dir, joined, root_label, root_match,
};
use super::resolvers::sets_refused;
use super::tags::{string, tag};
use super::unlocked::{declares_dependency, package_json, unsupported_mix_lock};
use super::{LockHubs, MODULE_FILE};
use crate::AdoptError;
use crate::cargo_paths::{cargo_workspace_above, is_vendored};
use crate::dependency_sets::flutter_pubspec;
use crate::includes::module_include;
use crate::module_pin::{ModuleEdit, parse_error, read_error, read_if_exists, read_listed};
use crate::preset::own_rc_lines;
use crate::source_tree::{Listing, SourceTree};
use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use core::cell::OnceCell;
use dx_families::Hub;
use dx_module_bazel::{
    Arg, ExtensionUse, ModuleError, ModuleFile, NewTag, RepoImport, Value, respell_rules_dx,
    rules_dx_repo_of_files,
};
use dx_platforms::RUST_TRIPLES;
use dx_process_core::capture::git_ignores;
use std::path::Path;

const FLUTTER_EXTENSION: &str = "@rules_dx//flutter:extensions.bzl";
const GO_WORK: &str = "go.work";
const ISOLATED_USES: &str = "--experimental_isolated_extension_usages";
const NPMRC: &str = ".npmrc";

pub(super) fn lock_tag_ecosystems() -> impl Iterator<Item = &'static str> {
    dx_families::hubs()
        .iter()
        .filter(|hub| hub.tag.as_deref() == Some("lock"))
        .map(|hub| hub.ecosystem.as_str())
}

struct GoFolder {
    binding: Option<String>,
    manifest: String,
}

struct Planner<'plan> {
    files: &'plan [&'plan ModuleFile],
    notes: Vec<String>,
    repo: String,
    root: &'plan Path,
    text: String,
    tree: &'plan SourceTree,
    tree_files: OnceCell<Arc<Listing>>,
}

impl Planner<'_> {
    fn add(&mut self, eco: &Hub, tags: &[NewTag], hubs: &[&str]) -> Result<(), AdoptError> {
        let file = ModuleFile::parse(&self.text).map_err(refuse)?;
        let extension = respell_rules_dx(&self.repo, &eco.extension);
        let binding = if let Some(shared) = file
            .extension_bindings(&extension, eco.extension_name())
            .iter()
            .find(|bound| !file.is_isolated(bound.0, bound.1))
        {
            shared.0.to_owned()
        } else {
            let taken: Vec<&str> = file
                .calls_named("use_extension")
                .filter_map(|call| call.binding.as_deref())
                .collect();
            if taken.contains(&eco.extension_name()) {
                (1u32..=u32::MAX)
                    .map(|number| match number {
                        1 => format!("dx_{}", eco.extension_name()),
                        other => format!("dx_{}_{other}", eco.extension_name()),
                    })
                    .find(|name| !taken.contains(&name.as_str()))
                    .unwrap_or_default()
            } else {
                eco.extension_name().to_owned()
            }
        };
        let imported = file.repo_imports(&binding);
        if let Some(hub) = hubs.iter().find(|hub| {
            !imported.iter().any(|entry| entry.repo == **hub)
                && self.files.iter().any(|module| module.defines_repo(hub))
        }) {
            self.notes.push(format!(
                "{MODULE_FILE} already has another repository named {hub}; {} not wired. Remove or rename that repository, then run `dx generate --apply`",
                eco.lock.as_deref().unwrap_or(&eco.manifest)
            ));
            return Ok(());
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
        let mut tags = Vec::new();
        let mut hubs: Vec<String> = Vec::new();
        for dir in dirs {
            let lock = in_dir(&dir, lock_name);
            if wired.contains(&lock) || !self.takes_cargo_lock(&dir, &lock, &names)? {
                continue;
            }
            let hub = self.free_hub_name(&cargo.hub, &dir, &names);
            tags.push(tag(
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
            ));
            names.push(hub.clone());
            hubs.push(hub);
        }
        if tags.is_empty() {
            return Ok(());
        }
        let hub_names: Vec<&str> = hubs.iter().map(String::as_str).collect();
        self.add(cargo, &tags, &hub_names)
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
            .filter(|(folder, _)| {
                ["BUILD.bazel", "BUILD"]
                    .iter()
                    .any(|build| self.exists(&format!("{folder}/{build}")))
            })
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
        let folders = self.go_folders(&go.manifest)?;
        let Some(first) = root
            .then_some("")
            .or_else(|| folders.first().map(String::as_str))
        else {
            return Ok(());
        };
        let mut wired: Vec<GoFolder> = Vec::new();
        for (index, file) in self.files.iter().enumerate() {
            let Ok(named) = file.go_deps_files() else {
                self.notes.push(format!(
                    "a go_deps.from_file has computed arguments; {} not wired",
                    in_dir(first, &go.manifest)
                ));
                return Ok(());
            };
            wired.extend(named.iter().filter_map(|entry| {
                Some(GoFolder {
                    binding: entry.isolated.filter(|_| index == 0).map(str::to_owned),
                    manifest: dx_module_bazel::label_path(entry.go_mod).ok()?,
                })
            }));
        }
        if root
            && !wired.iter().any(|entry| entry.manifest == go.manifest)
            && self.has_go_sum("", &go.manifest)?
        {
            let manifest = root_label(&go.manifest);
            self.add(
                go,
                &[tag("from_file", vec![("go_mod", string(&manifest))])],
                &[],
            )?;
        }
        for dir in folders {
            let manifest = in_dir(&dir, &go.manifest);
            match wired.iter().find(|entry| entry.manifest == manifest) {
                Some(entry) => {
                    if let Some(binding) = entry.binding.as_deref() {
                        self.go_folder(go, &dir, &manifest, Some(binding))?;
                    }
                }
                None if self.takes_go_folder(&dir, &manifest)? => {
                    self.go_folder(go, &dir, &manifest, None)?;
                }
                None => {}
            }
        }
        Ok(())
    }

    fn go_folder(
        &mut self,
        go: &Hub,
        dir: &str,
        manifest: &str,
        wired: Option<&str>,
    ) -> Result<(), AdoptError> {
        let Some(text) = read_listed(self.root, manifest)? else {
            return Ok(());
        };
        let parsed = match dx_gomod::parse_mod(&text) {
            Ok(parsed) => parsed,
            Err(error) => {
                self.notes.push(format!("{manifest}: {error}; not wired"));
                return Ok(());
            }
        };
        let file = ModuleFile::parse(&self.text).map_err(refuse)?;
        let renamed = file.go_deps_repo_names().map_err(refuse)?;
        let repos: BTreeSet<String> = parsed
            .direct_modules()
            .filter(|module| *module != parsed.module)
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
        if wired.is_some()
            && imports
                .iter()
                .all(|import| imported.iter().any(|entry| entry.repo == import.repo))
        {
            return Ok(());
        }
        let tags = match wired {
            Some(_) => Vec::new(),
            None => vec![tag(
                "from_file",
                vec![("go_mod", string(&dir_label(dir, &go.manifest)))],
            )],
        };
        let used = ExtensionUse {
            binding: &binding,
            bzl: &respell_rules_dx(&self.repo, &go.extension),
            isolate: true,
            name: go.extension_name(),
        };
        self.text = file
            .insert_extension_block(used, &tags, &imports)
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
                ("lock", string(&root_label(&lock))),
            ],
        )];
        self.add(eco, &tags, &[eco.hub.as_str()])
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
            tag(
                "install",
                vec![
                    ("name", string(&maven.hub)),
                    ("lock_file", string(&root_label(lock_name))),
                ],
            ),
        ];
        self.add(maven, &tags, &[maven.hub.as_str()])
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
            match declares_dependency(self.root, &in_dir(&dir, npm_manifest)) {
                Ok(true) => dirs.push(dir),
                Ok(false) => {}
                Err(error) => self.notes.push(format!("{error}; {lock} not wired")),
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
        let mut tags = Vec::new();
        let mut hubs: Vec<String> = Vec::new();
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
            tags.push(tag("npm_translate_lock", attributes));
            names.push(hub.clone());
            hubs.push(hub);
        }
        if tags.is_empty() {
            return Ok(());
        }
        let hub_names: Vec<&str> = hubs.iter().map(String::as_str).collect();
        self.add(npm, &tags, &hub_names)
    }

    fn pnpm_settings(&self) -> Result<Vec<String>, AdoptError> {
        let mut paths: Vec<String> = Vec::new();
        let Ok(wired) = self.wired_pnpm_locks() else {
            return Ok(paths);
        };
        for path in wired {
            let beside = |name: &str| match path.rsplit_once('/') {
                Some((dir, _)) => format!("{dir}/{name}"),
                None => name.to_owned(),
            };
            let workspace = beside("pnpm-workspace.yaml");
            if !self.exists(&path) || paths.contains(&workspace) {
                continue;
            }
            let declares_builds = self.declares_pnpm_builds(&beside(manifest_of("npm")?))?;
            if !declares_builds && !self.exists(&workspace) {
                paths.push(workspace);
            }
        }
        Ok(paths)
    }

    fn pub_(&mut self) -> Result<(), AdoptError> {
        let pubs = hub_of("pub")?;
        let dirs = self.lock_dirs(lock_of("pub")?, &pubs.manifest)?;
        let Some(dir) = dirs.first() else {
            return Ok(());
        };
        let wired = self.files.iter().any(|file| {
            [pubs.extension.as_str(), FLUTTER_EXTENSION]
                .iter()
                .any(|extension| {
                    !file
                        .hub_bindings(extension, pubs.extension_name())
                        .is_empty()
                })
        });
        if wired {
            return Ok(());
        }
        for other in dirs.iter().skip(1) {
            self.notes.push(format!(
                "{other}/{} is not wired; add a pub.from_lock for it",
                lock_of("pub")?
            ));
        }
        let tags = vec![tag(
            "from_lock",
            vec![
                ("name", string(&pubs.hub)),
                ("lock", string(&dir_label(dir, lock_of("pub")?))),
            ],
        )];
        let is_flutter = flutter_pubspec(self.root, &in_dir(dir, &pubs.manifest))
            .map_err(|error| sets_refused(&error))?;
        let mut hub = pubs.clone();
        if is_flutter {
            FLUTTER_EXTENSION.clone_into(&mut hub.extension);
        }
        self.add(&hub, &tags, &[hub.hub.as_str()])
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

    fn takes_go_folder(&mut self, dir: &str, manifest: &str) -> Result<bool, AdoptError> {
        if let Some(work) = self.go_work_of(dir) {
            match work {
                Ok(work) if self.names_file(&work) => {}
                Ok(work) => self.notes.push(format!(
                    "{manifest} not wired: {work} uses it, and dx does not wire a Go workspace. Add a `go.from_file` with `go_work` to {MODULE_FILE}"
                )),
                Err(error) => self.notes.push(format!("{error}; {manifest} not wired")),
            }
            return Ok(false);
        }
        if !self.has_go_sum(dir, manifest)? {
            return Ok(false);
        }
        let lines = own_rc_lines(self.root).map_err(|unread| AdoptError::ReadFile {
            detail: unread.error.to_string(),
            path: unread.rel,
        })?;
        if !dx_rc::any_unscoped_line_sets(&lines, &[ISOLATED_USES]) {
            self.notes.push(format!(
                "{manifest} not wired: no .bazelrc line sets {ISOLATED_USES}, which a second {} needs. Run `dx init --apply` to import the dx preset, then `dx generate --apply`",
                manifest_of("go")?
            ));
            return Ok(false);
        }
        Ok(true)
    }

    fn has_go_sum(&mut self, dir: &str, manifest: &str) -> Result<bool, AdoptError> {
        let sum = in_dir(dir, lock_of("go")?);
        let found = self.exists(&sum);
        if !found {
            let folder = if dir.is_empty() {
                String::new()
            } else {
                format!(" in {dir}")
            };
            self.notes.push(format!(
                "{manifest} not wired: {sum} is missing. Run `go mod tidy`{folder}, then `dx generate --apply`"
            ));
        }
        Ok(found)
    }

    fn go_work_of(&self, dir: &str) -> Option<Result<String, AdoptError>> {
        let work = Path::new(dir)
            .ancestors()
            .map(|above| in_dir(&above.to_string_lossy(), GO_WORK))
            .find(|work| self.exists(work))?;
        let folder = work.strip_suffix(GO_WORK).unwrap_or_default();
        let listed = read_listed(self.root, &work).and_then(|text| {
            dx_gomod::parse_work(&text.unwrap_or_default()).map_err(parse_error(&work, None))
        });
        match listed {
            Ok(used) => used
                .iter()
                .any(|entry| joined(folder, entry).as_deref() == Some(dir))
                .then_some(Ok(work)),
            Err(error) => Some(Err(error)),
        }
    }

    fn names_file(&self, path: &str) -> bool {
        let own = self.files.iter().find_map(|file| file.own_repo_name());
        self.files.iter().any(|file| {
            file.main_repo_files(own, &|named| self.exists(named))
                .contains(path)
        })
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
        let mut tags = Vec::new();
        let mut hubs: Vec<String> = Vec::new();
        for dir in dirs {
            if wired.contains(&in_dir(&dir, lock_of("uv")?)) || dir.is_empty() && binds_root {
                continue;
            }
            let hub = if dir.is_empty() {
                uv.hub.clone()
            } else {
                self.free_hub_name(&uv.hub, &dir, &declared)
            };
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
            hubs.push(hub);
        }
        if tags.is_empty() {
            return Ok(());
        }
        let hub_names: Vec<&str> = hubs.iter().map(String::as_str).collect();
        self.add(uv, &tags, &hub_names)
    }

    fn wired_pnpm_locks(&self) -> Result<Vec<String>, ModuleError> {
        let mut wired = Vec::new();
        for file in self.files {
            wired.extend(
                file.npm_translate_locks()?
                    .into_iter()
                    .filter_map(|lock| dx_module_bazel::label_path(lock.pnpm_lock?).ok()),
            );
        }
        Ok(wired)
    }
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
    match read_if_exists(tree.root(), MODULE_FILE)? {
        Some(text) => plan_lock_hubs_over(tree, text),
        None => Ok(LockHubs::default()),
    }
}

#[inline]
pub fn plan_lock_hubs_over(tree: &SourceTree, module: String) -> Result<LockHubs, AdoptError> {
    plan_over(tree, module, |plan| {
        plan.report_missing_locks();
        plan.cargo()?;
        plan.uv()?;
        plan.npm()?;
        plan.pub_()?;
        plan.go()?;
        plan.maven()?;
        for ecosystem in lock_tag_ecosystems() {
            plan.lock_tag(ecosystem)?;
        }
        Ok(())
    })
}

#[inline]
pub fn plan_pnpm_settings(tree: &SourceTree) -> Result<Vec<String>, AdoptError> {
    let mut paths = Vec::new();
    drop(plan_with(tree, |plan| {
        paths = plan.pnpm_settings()?;
        Ok(())
    })?);
    Ok(paths)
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
        )? && declares_dependency(plan.root, &in_dir(dir, manifest))?;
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
        repo,
        root,
        text: text.clone(),
        tree,
        tree_files: OnceCell::new(),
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
    })
}
