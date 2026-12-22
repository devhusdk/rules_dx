use super::lookup::{hub_of, lock_of, manifest_of, refuse, refuse_at};
use super::paths::{dir_label, gazelle_excludes, root_label, root_match};
use super::tags::{build_script_cc_env_annotation, string, tag};
use super::unlocked::declares_dependency;
use super::{LockHubs, MODULE_FILE};
use crate::AdoptError;
use crate::module_deps::rules_dx_repo;
use crate::module_pin::{ModuleEdit, read_if_exists};
use crate::source_tree::{Listing, SourceTree};
use alloc::sync::Arc;
use core::cell::OnceCell;
use dx_error::DxError;
use dx_families::Hub;
use dx_module_bazel::{Arg, ModuleFile, NewTag, Value};
use dx_platforms::RUST_TRIPLES;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs;
use std::path::Path;

pub(super) const LOCK_TAG_ECOSYSTEMS: [&str; 10] = [
    "composer", "luarocks", "dub", "zig", "swiftpm", "hex", "cabal", "opam", "cpan", "ruby",
];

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
        let extension = eco.extension.strip_prefix("@rules_dx//").map_or_else(
            || eco.extension.clone(),
            |rest| format!("@{}//{rest}", self.repo),
        );
        let binding =
            if let Some(first) = file.extension_bindings(&extension, &eco.ecosystem).first() {
                first.0.to_owned()
            } else {
                let taken: Vec<&str> = file
                    .calls_named("use_extension")
                    .filter_map(|call| call.binding.as_deref())
                    .collect();
                if taken.contains(&eco.ecosystem.as_str()) {
                    (1u32..=u32::MAX)
                        .map(|number| match number {
                            1 => format!("dx_{}", eco.ecosystem),
                            other => format!("dx_{}_{other}", eco.ecosystem),
                        })
                        .find(|name| !taken.contains(&name.as_str()))
                        .unwrap_or_default()
                } else {
                    eco.ecosystem.clone()
                }
            };
        let imported = file.use_repos(&binding);
        if let Some(hub) = hubs.iter().find(|hub| {
            !imported.iter().any(|entry| entry.0 == **hub)
                && self.files.iter().any(|module| module.defines_repo(hub))
        }) {
            self.notes.push(format!(
                "{MODULE_FILE} already has another repository named {hub}; {} not wired. Remove or rename that repository, then run `dx generate --apply`",
                eco.lock.as_deref().unwrap_or(&eco.manifest)
            ));
            return Ok(());
        }
        self.text = file
            .insert_extension_block(&binding, &extension, &eco.ecosystem, tags, hubs)
            .map_err(refuse)?;
        Ok(())
    }

    fn cargo(&mut self) -> Result<(), AdoptError> {
        self.report_extra_cargo_locks()?;
        if !self.exists(lock_of("cargo")?) || !self.exists(manifest_of("cargo")?) {
            return Ok(());
        }
        let cargo = hub_of("cargo")?;
        let lock = root_label(lock_of("cargo")?);
        let mut covered = false;
        for file in self.files {
            let Ok(hubs) = file.cargo_hubs() else {
                self.notes.push(format!(
                    "a crate.from_cargo has computed arguments; {} not wired",
                    lock_of("cargo")?
                ));
                return Ok(());
            };
            for hub in hubs {
                covered |= hub.cargo_lock == Some(lock.as_str());
                if hub.name == cargo.hub && hub.cargo_lock != Some(lock.as_str()) {
                    self.notes.push(format!(
                        "crate.from_cargo \"{}\" reads another lock; {} not wired",
                        hub.name,
                        lock_of("cargo")?
                    ));
                    return Ok(());
                }
            }
        }
        if covered {
            return Ok(());
        }
        let tags = vec![
            tag(
                "from_cargo",
                vec![
                    ("name", string(&cargo.hub)),
                    ("cargo_lock", string(&lock)),
                    ("cargo_toml", string(&root_label(manifest_of("cargo")?))),
                    ("incompatible_no_root_alias_targets", Arg::Bool(true)),
                    ("incompatible_no_root_crate_data", Arg::Bool(true)),
                    (
                        "platform_triples",
                        Arg::List(RUST_TRIPLES.map(str::to_owned).to_vec()),
                    ),
                ],
            ),
            build_script_cc_env_annotation(&self.repo),
        ];
        self.add(cargo, &tags, &[cargo.hub.as_str()])
    }

    fn declares_pnpm_builds(&self, manifest: &str) -> bool {
        fs::read_to_string(self.root.join(manifest))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|json| json.get("pnpm").cloned())
            .is_some_and(|pnpm| {
                pnpm.get("allowBuilds").is_some() || pnpm.get("onlyBuiltDependencies").is_some()
            })
    }

    fn exists(&self, rel: &str) -> bool {
        self.root.join(rel).is_file()
    }

    fn go(&mut self) -> Result<(), AdoptError> {
        let go = hub_of("go")?;
        if !self.exists(&go.manifest) || !self.go_requires_modules(&go.manifest) {
            return Ok(());
        }
        let manifest = root_label(&go.manifest);
        for file in self.files {
            let Ok(named) = file.go_deps_files() else {
                self.notes.push(format!(
                    "a go_deps.from_file has computed arguments; {} not wired",
                    go.manifest
                ));
                return Ok(());
            };
            if named.iter().any(|entry| entry.go_mod == manifest) {
                return Ok(());
            }
        }
        let tags = vec![tag("from_file", vec![("go_mod", string(&manifest))])];
        self.add(go, &tags, &[])
    }

    fn go_requires_modules(&self, rel: &str) -> bool {
        fs::read_to_string(self.root.join(rel))
            .ok()
            .and_then(|text| dx_gomod::parse_mod(&text).ok())
            .is_none_or(|parsed| !parsed.require.is_empty())
    }

    fn lock_dirs(&self, lock: &str, manifest: &str) -> Result<Vec<String>, AdoptError> {
        let listing = self.tree_files.get_or_init(|| self.tree.listing());
        let mut candidates: Vec<&str> = listing
            .files
            .iter()
            .filter_map(|file| {
                let (dir, name) = file.rsplit_once('/')?;
                (name == lock).then_some(dir)
            })
            .filter(|dir| {
                listing.has(&in_dir(dir, manifest))
                    && !dir.split('/').any(skipped_dir)
                    && !listing.in_nested_module(&in_dir(dir, lock))
            })
            .collect();
        candidates.insert(0, "");
        let mut by_dir: HashMap<String, Vec<String>> = HashMap::new();
        let mut found: Vec<String> = Vec::new();
        for dir in candidates {
            if self.exists(&in_dir(dir, lock))
                && self.exists(&in_dir(dir, manifest))
                && !self.gazelle_excluded(dir, &mut by_dir)?
            {
                found.push(dir.to_owned());
            }
        }
        found.sort();
        Ok(found)
    }

    fn gazelle_excluded(
        &self,
        dir: &str,
        by_dir: &mut HashMap<String, Vec<String>>,
    ) -> Result<bool, AdoptError> {
        let mut ancestor = String::new();
        let mut excluded: Vec<String> = Vec::new();
        for part in dir.split('/').filter(|part| !part.is_empty()) {
            let listed = match by_dir.entry(ancestor.clone()) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(unread) => unread.insert(gazelle_excludes(self.root, &ancestor)?),
            };
            excluded.extend(listed.iter().cloned());
            ancestor = in_dir(&ancestor, part);
            if excluded.contains(&ancestor) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn lock_tag(&mut self, ecosystem: &str) -> Result<(), AdoptError> {
        let eco = hub_of(ecosystem)?;
        let (Some(lock_pattern), Some(tag_name)) = (eco.lock.as_deref(), eco.tag.as_deref()) else {
            return Ok(());
        };
        let (Some(lock), Some(_)) = (self.root_file(lock_pattern), self.root_file(&eco.manifest))
        else {
            return Ok(());
        };
        if self
            .files
            .iter()
            .any(|file| !file.hub_bindings(&eco.extension, &eco.ecosystem).is_empty())
        {
            return Ok(());
        }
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
                .hub_bindings(&maven.extension, &maven.ecosystem)
                .is_empty()
        }) {
            return Ok(());
        }
        let tags = vec![
            tag(
                tag_name,
                vec![
                    ("name", string(&maven.hub)),
                    ("libs_versions_toml", string(&root_label(&maven.manifest))),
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
        let mut dirs: Vec<String> = Vec::new();
        for dir in self.lock_dirs(lock_of("npm")?, npm_manifest)? {
            match declares_dependency(self.root, &in_dir(&dir, npm_manifest)) {
                Ok(true) => dirs.push(dir),
                Ok(false) => {}
                Err(error) => self.notes.push(format!(
                    "{error}; {} not wired",
                    in_dir(&dir, lock_of("npm")?)
                )),
            }
        }
        if dirs.is_empty() {
            return Ok(());
        }
        let mut existing: Vec<(String, Option<String>)> = Vec::new();
        for file in self.files {
            let Ok(locks) = file.npm_translate_locks() else {
                self.notes.push(format!(
                    "an npm.npm_translate_lock has computed arguments; {} not wired",
                    lock_of("npm")?
                ));
                return Ok(());
            };
            existing.extend(
                locks
                    .iter()
                    .map(|lock| (lock.name.to_owned(), lock.pnpm_lock.map(str::to_owned))),
            );
        }
        let mut tags = Vec::new();
        let mut hubs = Vec::new();
        for dir in dirs {
            let lock = dir_label(&dir, lock_of("npm")?);
            let hub = if dir.is_empty() {
                npm.hub.clone()
            } else {
                format!("{}_{}", npm.hub, dir.replace('/', "_"))
            };
            if existing
                .iter()
                .any(|entry| entry.1.as_deref() == Some(&lock))
            {
                continue;
            }
            if existing.iter().any(|entry| entry.0 == hub) {
                self.notes.push(format!(
                    "npm.npm_translate_lock \"{hub}\" reads another lock; {} in {} not wired",
                    lock_of("npm")?,
                    if dir.is_empty() { "." } else { &dir }
                ));
                continue;
            }
            if hubs.contains(&hub) {
                self.notes.push(format!(
                    "npm hub \"{hub}\" is planned for another lock; {} in {dir} not wired",
                    lock_of("npm")?
                ));
                continue;
            }
            tags.push(tag(
                "npm_translate_lock",
                vec![("name", string(&hub)), ("pnpm_lock", string(&lock))],
            ));
            hubs.push(hub);
        }
        if tags.is_empty() {
            return Ok(());
        }
        let hub_names: Vec<&str> = hubs.iter().map(String::as_str).collect();
        self.add(npm, &tags, &hub_names)
    }

    fn pnpm_settings(&self) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for file in self.files {
            for lock in file.npm_translate_locks().unwrap_or_default() {
                let Some(path) = lock
                    .pnpm_lock
                    .and_then(|label| dx_module_bazel::label_path(label).ok())
                else {
                    continue;
                };
                let beside = |name: &str| match path.rsplit_once('/') {
                    Some((dir, _)) => format!("{dir}/{name}"),
                    None => name.to_owned(),
                };
                let workspace = beside("pnpm-workspace.yaml");
                if !self.exists(&path)
                    || self.exists(&workspace)
                    || paths.contains(&workspace)
                    || dx_families::hub("npm")
                        .is_some_and(|hub| self.declares_pnpm_builds(&beside(&hub.manifest)))
                {
                    continue;
                }
                paths.push(workspace);
            }
        }
        paths
    }

    fn pub_(&mut self) -> Result<(), AdoptError> {
        let pubs = hub_of("pub")?;
        let dirs = self.lock_dirs(lock_of("pub")?, &pubs.manifest)?;
        let Some(dir) = dirs.first() else {
            return Ok(());
        };
        let wired = self.files.iter().any(|file| {
            !file
                .hub_bindings(&pubs.extension, &pubs.ecosystem)
                .is_empty()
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
        self.add(pubs, &tags, &[pubs.hub.as_str()])
    }

    fn report_extra_cargo_locks(&mut self) -> Result<(), AdoptError> {
        for dir in self.lock_dirs(lock_of("cargo")?, manifest_of("cargo")?)? {
            let label = dir_label(&dir, lock_of("cargo")?);
            let named = self.files.iter().any(|file| {
                file.cargo_hubs().is_ok_and(|hubs| {
                    hubs.iter()
                        .any(|hub| hub.cargo_lock == Some(label.as_str()))
                })
            });
            if !dir.is_empty() && !named {
                self.notes.push(format!(
                    "{dir}/{} is not wired; add a crate.from_cargo for it",
                    lock_of("cargo")?
                ));
            }
        }
        Ok(())
    }

    fn report_missing_locks(&mut self) {
        let mut labels: Vec<String> = Vec::new();
        for file in self.files {
            for hub in file.cargo_hubs().unwrap_or_default() {
                labels.extend(hub.cargo_lock.map(str::to_owned));
            }
            for project in file.uv_projects().unwrap_or_default() {
                labels.push(project.lock.to_owned());
            }
            for lock in file.npm_translate_locks().unwrap_or_default() {
                labels.extend(lock.pnpm_lock.map(str::to_owned));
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

    fn root_file(&self, pattern: &str) -> Option<String> {
        root_match(self.root, pattern)
    }

    fn uv(&mut self) -> Result<(), AdoptError> {
        let uv = hub_of("uv")?;
        let dirs = self.lock_dirs(lock_of("uv")?, manifest_of("uv")?)?;
        if dirs.is_empty() {
            return Ok(());
        }
        let mut named: Vec<String> = Vec::new();
        let mut declared = false;
        for file in self.files {
            if binds_name(file, uv) {
                return Ok(());
            }
            let Ok(projects) = file.uv_projects() else {
                self.notes.push(format!(
                    "a uv.project has computed arguments; {} not wired",
                    lock_of("uv")?
                ));
                return Ok(());
            };
            named.extend(projects.iter().map(|project| project.lock.to_owned()));
            declared |= file
                .calls_named("uv.declare_hub")
                .any(|call| call.str("hub_name") == Some(uv.hub.as_str()));
        }
        let mut tags = Vec::new();
        for dir in dirs {
            let lock = dir_label(&dir, lock_of("uv")?);
            if named.contains(&lock) {
                continue;
            }
            tags.push(tag(
                "project",
                vec![
                    ("hub_name", string(&uv.hub)),
                    ("pyproject", string(&dir_label(&dir, manifest_of("uv")?))),
                    ("lock", string(&lock)),
                ],
            ));
        }
        if tags.is_empty() {
            return Ok(());
        }
        if !declared {
            tags.insert(0, tag("declare_hub", vec![("hub_name", string(&uv.hub))]));
        }
        self.add(uv, &tags, &[uv.hub.as_str()])
    }
}

fn skipped_dir(name: &str) -> bool {
    name.starts_with('.')
        || name.starts_with("bazel-")
        || matches!(
            name,
            "node_modules" | "target" | "testdata" | "fixtures" | "fixture" | "examples"
        )
}

fn in_dir(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

fn binds_name(file: &ModuleFile, eco: &Hub) -> bool {
    let bindings: Vec<&str> = file
        .hub_bindings(&eco.extension, &eco.ecosystem)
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
    plan_with(tree, |plan| {
        plan.report_missing_locks();
        plan.cargo()?;
        plan.uv()?;
        plan.npm()?;
        plan.pub_()?;
        plan.go()?;
        plan.maven()?;
        for ecosystem in LOCK_TAG_ECOSYSTEMS {
            plan.lock_tag(ecosystem)?;
        }
        Ok(())
    })
}

#[inline]
pub fn plan_pnpm_settings(tree: &SourceTree) -> Result<Vec<String>, AdoptError> {
    let mut paths = Vec::new();
    drop(plan_with(tree, |plan| {
        paths = plan.pnpm_settings();
        Ok(())
    })?);
    Ok(paths)
}

#[inline]
pub fn plan_pnpm_tool(tree: &SourceTree) -> Result<LockHubs, AdoptError> {
    plan_with(tree, add_pnpm)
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
    let root = tree.root();
    let Some(text) = read_if_exists(root, MODULE_FILE)? else {
        return Ok(LockHubs::default());
    };
    let read_include = |label: &str| -> Result<String, DxError> {
        let rel = dx_module_bazel::include_rel("", label).map_err(DxError::failure)?;
        fs::read_to_string(root.join(&rel))
            .map_err(|error| DxError::failure(format!("cannot read {rel}: {error}")))
    };
    let loaded = dx_module_bazel::load_with_includes_labeled(&text, &read_include)
        .map_err(|error| refuse_at(error.into_error(|problem| problem)))?;
    let files: Vec<&ModuleFile> = loaded.iter().map(|entry| &entry.1).collect();

    let mut plan = Planner {
        files: &files,
        notes: Vec::new(),
        repo: rules_dx_repo(root)?,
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
