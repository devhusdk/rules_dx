use crate::AdoptError;
use crate::dependency_sets;
use crate::module_pin::ModuleEdit;
use core::fmt;
use dx_error::DxError;
use dx_families::Hub;
use dx_module_bazel::{Arg, ModuleFile, NewTag, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const BUILD_SCRIPT_CC_ENV: [&str; 10] = [
    "CFLAGS",
    "CXXFLAGS",
    "HOST_AR",
    "HOST_CC",
    "HOST_CFLAGS",
    "HOST_CXX",
    "HOST_CXXFLAGS",
    "TARGET_AR",
    "TARGET_CC",
    "TARGET_CXX",
];

const BUILD_SCRIPT_CC_ENV_TOOLCHAIN: &str = "@rules_dx//rust:build_script_cc_env";

const LOCK_TAG_ECOSYSTEMS: [&str; 10] = [
    "composer", "luarocks", "dub", "zig", "swiftpm", "hex", "cabal", "opam", "cpan", "ruby",
];

const MODULE_FILE: &str = "MODULE.bazel";

/// Pnpm settings.
pub const PNPM_SETTINGS: &str = "packages:\n  - .\nallowBuilds: {}\n";

/// Resolver locks.
pub const RESOLVER_LOCKS: [&str; 5] = ["composer", "dub", "luarocks", "maven", "pub"];

/// Lock hubs.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct LockHubs {
    /// Edit.
    pub edit: Option<ModuleEdit>,
    /// Notes.
    pub notes: Vec<String>,
}

struct Planner<'plan> {
    files: &'plan [&'plan ModuleFile],
    notes: Vec<String>,
    root: &'plan Path,
    text: String,
}

/// Resolver set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolverSet {
    /// Dir.
    pub dir: String,
    /// Manifest.
    pub manifest: &'static str,
    /// Name.
    pub name: String,
    /// Resolver.
    pub resolver: &'static str,
}

impl Planner<'_> {
    fn add(&mut self, eco: &Hub, tags: &[NewTag], hubs: &[&str]) -> Result<(), AdoptError> {
        let file = ModuleFile::parse(&self.text).map_err(refuse)?;
        let binding = if let Some(first) = file
            .extension_bindings(&eco.extension, &eco.ecosystem)
            .first()
        {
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
        self.text = file
            .insert_extension_block(&binding, &eco.extension, &eco.ecosystem, tags, hubs)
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
                covered |= hub.cargo_lockfile == Some(lock.as_str());
                if hub.name == cargo.hub && hub.cargo_lockfile != Some(lock.as_str()) {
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
        let manifests = self.cargo_manifests()?;
        let tags = vec![
            tag(
                "from_cargo",
                vec![
                    ("name", string(&cargo.hub)),
                    ("cargo_lockfile", string(&lock)),
                    ("manifests", Arg::List(manifests)),
                ],
            ),
            build_script_cc_env_annotation(),
        ];
        self.add(cargo, &tags, &[cargo.hub.as_str()])
    }

    fn cargo_manifests(&mut self) -> Result<Vec<String>, AdoptError> {
        let manifest = manifest_of("cargo")?;
        let mut manifests = vec![root_label(manifest)];
        let parsed = fs::read_to_string(self.root.join(manifest))
            .ok()
            .and_then(|text| text.parse::<toml::Table>().ok());
        let members = parsed
            .as_ref()
            .and_then(|table| table.get("workspace"))
            .and_then(|workspace| workspace.get("members"))
            .and_then(|members| members.as_array());
        for member in members
            .into_iter()
            .flatten()
            .filter_map(|item| item.as_str())
        {
            let rel = clean_rel(member);
            if rel.contains(['*', '?', '[']) {
                self.notes.push(format!(
                    "{manifest} member \"{rel}\" is a glob; add its {manifest} to crate.from_cargo manifests"
                ));
            } else if rel != "." && self.exists(&format!("{rel}/{manifest}")) {
                manifests.push(format!("//{rel}:{manifest}"));
            } else if rel != "." {
                self.notes
                    .push(format!("{manifest} member \"{rel}\" has no {manifest}"));
            }
        }
        Ok(manifests)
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

    fn lock_dirs(&self, lock: &str, manifest: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut excluded: HashSet<String> = HashSet::new();
        let mut pending = vec![String::new()];
        while let Some(dir) = pending.pop() {
            let path = self.root.join(&dir);
            if !dir.is_empty() && (path.join(MODULE_FILE).is_file() || excluded.contains(&dir)) {
                continue;
            }
            excluded.extend(gazelle_excludes(self.root, &dir));
            if path.join(lock).is_file() && path.join(manifest).is_file() {
                found.push(dir.clone());
            }
            let Ok(entries) = fs::read_dir(&path) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let skip = name.starts_with('.')
                    || name.starts_with("bazel-")
                    || matches!(
                        name.as_str(),
                        "node_modules"
                            | "target"
                            | "testdata"
                            | "fixtures"
                            | "fixture"
                            | "examples"
                    );
                if !skip && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    pending.push(if dir.is_empty() {
                        name
                    } else {
                        format!("{dir}/{name}")
                    });
                }
            }
        }
        found.sort();
        found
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
        let dirs: Vec<String> = self
            .lock_dirs(lock_of("npm")?, npm_manifest)
            .into_iter()
            .filter(|dir| declares_dependency(&self.root.join(dir).join(npm_manifest)))
            .collect();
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

    fn pnpm(&mut self) -> Result<(), AdoptError> {
        let pnpm = hub_of("pnpm")?;
        if self.files.iter().any(|file| binds_name(file, pnpm)) {
            return Ok(());
        }
        self.add(pnpm, &[], &[pnpm.hub.as_str()])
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
        let dirs = self.lock_dirs(lock_of("pub")?, &pubs.manifest);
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
        for dir in self.lock_dirs(lock_of("cargo")?, manifest_of("cargo")?) {
            let label = dir_label(&dir, lock_of("cargo")?);
            let named = self.files.iter().any(|file| {
                file.cargo_hubs().is_ok_and(|hubs| {
                    hubs.iter()
                        .any(|hub| hub.cargo_lockfile == Some(label.as_str()))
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
                labels.extend(hub.cargo_lockfile.map(str::to_owned));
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
        let dirs = self.lock_dirs(lock_of("uv")?, manifest_of("uv")?);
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

fn build_script_cc_env_annotation() -> NewTag {
    let env = BUILD_SCRIPT_CC_ENV
        .iter()
        .map(|var| (var.to_string(), format!("$(DX_BS_{var})")))
        .collect();
    tag(
        "annotation",
        vec![
            ("build_script_env", Arg::Dict(env)),
            (
                "build_script_toolchains",
                Arg::List(vec![BUILD_SCRIPT_CC_ENV_TOOLCHAIN.to_owned()]),
            ),
            ("crate", string("*")),
        ],
    )
}

fn clean_rel(path: &str) -> &str {
    let mut rest = path.trim_matches('/');
    while let Some(stripped) = rest.strip_prefix("./") {
        rest = stripped.trim_start_matches('/');
    }
    if rest.is_empty() { "." } else { rest }
}

fn declares_dependency(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ]
    .iter()
    .any(|table| {
        json.get(table)
            .and_then(|deps| deps.as_object())
            .is_some_and(|deps| !deps.is_empty())
    })
}

fn dir_label(dir: &str, file: &str) -> String {
    format!("//{dir}:{file}")
}

/// Gazelle excludes.
#[inline]
#[must_use]
pub fn gazelle_excludes(root: &Path, dir: &str) -> Vec<String> {
    let Some(build) = ["BUILD.bazel", "BUILD"]
        .iter()
        .find_map(|name| fs::read_to_string(root.join(dir).join(name)).ok())
    else {
        return Vec::new();
    };
    build
        .lines()
        .filter_map(|line| line.trim().strip_prefix("# gazelle:exclude"))
        .filter_map(|rest| rest.split_whitespace().next().map(clean_rel))
        .map(|target| {
            if dir.is_empty() {
                target.to_owned()
            } else {
                format!("{dir}/{target}")
            }
        })
        .collect()
}

fn hub_of(ecosystem: &str) -> Result<&'static Hub, AdoptError> {
    dx_families::hub(ecosystem)
        .ok_or_else(|| refuse(format!("no setup.hubs entry for {ecosystem}")))
}

/// Lock of.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn lock_of(ecosystem: &str) -> Result<&'static str, AdoptError> {
    registry(ecosystem)?
        .lock
        .as_deref()
        .ok_or_else(|| refuse(format!("setup.hubs entry {ecosystem} has no lock")))
}

/// Manifest of.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn manifest_of(ecosystem: &str) -> Result<&'static str, AdoptError> {
    Ok(&registry(ecosystem)?.manifest)
}

pub(crate) fn pinned_by_rules_jvm_external(root: &Path, locks: &[String]) -> bool {
    locks.first().is_some_and(|lock| {
        fs::read(root.join(lock))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|value| value.get("__INPUT_ARTIFACTS_HASH").is_some())
    })
}

/// Plan lock hubs.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn plan_lock_hubs(root: &Path) -> Result<LockHubs, AdoptError> {
    plan_with(root, |plan| {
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

/// Plan pnpm settings.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn plan_pnpm_settings(root: &Path) -> Result<Vec<String>, AdoptError> {
    let mut paths = Vec::new();
    plan_with(root, |plan| {
        paths = plan.pnpm_settings();
        Ok(())
    })?;
    Ok(paths)
}

/// Plan pnpm tool.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn plan_pnpm_tool(root: &Path) -> Result<LockHubs, AdoptError> {
    plan_with(root, |plan| plan.pnpm())
}

fn plan_with(
    root: &Path,
    run: impl FnOnce(&mut Planner) -> Result<(), AdoptError>,
) -> Result<LockHubs, AdoptError> {
    let Ok(text) = fs::read_to_string(root.join(MODULE_FILE)) else {
        return Ok(LockHubs::default());
    };
    let read_include = |label: &str| -> Result<String, DxError> {
        let rel = dx_module_bazel::include_rel("", label).map_err(DxError::failure)?;
        fs::read_to_string(root.join(&rel))
            .map_err(|error| DxError::failure(format!("cannot read {rel}: {error}")))
    };
    let loaded =
        dx_module_bazel::load_with_includes_labeled(&text, &read_include).map_err(refuse)?;
    let files: Vec<&ModuleFile> = loaded.iter().map(|entry| &entry.1).collect();

    let mut plan = Planner {
        files: &files,
        notes: Vec::new(),
        root,
        text: text.clone(),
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

fn pubspec_declares_dependency(path: &Path) -> bool {
    !dx_depcheck::parse_dart_manifest_packages(path).is_ok_and(|deps| deps.is_empty())
}

fn refuse(detail: impl fmt::Display) -> AdoptError {
    AdoptError::ModulePin {
        path: MODULE_FILE.to_owned(),
        detail: detail.to_string(),
    }
}

fn registry(ecosystem: &str) -> Result<&'static Hub, AdoptError> {
    hub_of(ecosystem)
}

/// Resolver sets.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn resolver_sets(root: &Path) -> Result<Vec<ResolverSet>, AdoptError> {
    let Some(registry) = dependency_sets::load(root).map_err(refuse)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for set in registry.sets {
        let Some(hub) = dx_families::hub(set.ecosystem.name()) else {
            continue;
        };
        let Some(resolver) = hub.resolver.as_deref() else {
            continue;
        };
        if set.ecosystem.name() == "maven" && pinned_by_rules_jvm_external(root, &set.locks) {
            continue;
        }
        if dependency_sets::flutter_pub_set(root, set.ecosystem, &set.manifests) {
            continue;
        }
        let dir = dependency_sets::manifest_dir(&set.manifests);
        if root_match(&root.join(&dir), &hub.manifest).is_some() {
            out.push(ResolverSet {
                dir,
                manifest: &hub.manifest,
                name: set.name,
                resolver,
            });
        }
    }
    Ok(out)
}

fn root_label(file: &str) -> String {
    format!("//:{file}")
}

fn root_match(root: &Path, pattern: &str) -> Option<String> {
    let Some(suffix) = pattern.strip_prefix('*') else {
        return root.join(pattern).is_file().then(|| pattern.to_owned());
    };
    let mut names: Vec<String> = fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(suffix) && name != suffix)
        .collect();
    names.sort();
    names.into_iter().next()
}

/// State of.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn state_of(ecosystem: &str) -> Result<&'static str, AdoptError> {
    registry(ecosystem)?
        .state
        .as_deref()
        .ok_or_else(|| refuse(format!("setup.hubs entry {ecosystem} has no state")))
}

fn string(value: &str) -> Arg {
    Arg::Str(value.to_owned())
}

fn tag(name: &str, args: Vec<(&str, Arg)>) -> NewTag {
    NewTag {
        name: name.to_owned(),
        args: args
            .into_iter()
            .map(|(key, arg)| (key.to_owned(), arg))
            .collect(),
    }
}

/// Unlocked manifests.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn unlocked_manifests(root: &Path) -> Result<Vec<&'static str>, AdoptError> {
    let mut out = Vec::new();
    let cargo_lock = fs::metadata(root.join(lock_of("cargo")?));
    if root.join(manifest_of("cargo")?).is_file() && cargo_lock.map_or(true, |meta| meta.len() == 0)
    {
        out.push(manifest_of("cargo")?);
    }
    let pyproject = fs::read_to_string(root.join(manifest_of("uv")?))
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok());
    if let Some(table) = pyproject {
        let tool = table.get("tool").and_then(|tool| tool.as_table());
        let other =
            tool.is_some_and(|tool| tool.contains_key("poetry") || tool.contains_key("pdm"));
        if table.contains_key("project") && !other && !root.join(lock_of("uv")?).exists() {
            out.push(manifest_of("uv")?);
        }
    }
    if wants_pnpm_lock(root)? {
        out.push(manifest_of("npm")?);
    }
    for ecosystem in RESOLVER_LOCKS {
        if let Some(manifest) = root_match(root, manifest_of(ecosystem)?)
            && root_match(root, lock_of(ecosystem)?).is_none()
            && (ecosystem != "pub" || pubspec_declares_dependency(&root.join(manifest)))
        {
            out.push(manifest_of(ecosystem)?);
        }
    }
    Ok(out)
}

fn wants_pnpm_lock(root: &Path) -> Result<bool, AdoptError> {
    let Ok(text) = fs::read_to_string(root.join(manifest_of("npm")?)) else {
        return Ok(false);
    };
    let declared = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|json| json.get("packageManager")?.as_str().map(str::to_owned))
        .is_some_and(|manager| manager.starts_with("pnpm@"));
    let other_lock = ["package-lock.json", "yarn.lock", lock_of("npm")?]
        .iter()
        .any(|lock| root.join(lock).exists());
    let workspace = root.join("pnpm-workspace.yaml").is_file();
    let depends = declares_dependency(&root.join(manifest_of("npm")?));
    Ok(((declared && depends) || workspace) && !other_lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::{scratch, write};

    const MODULE: &str =
        "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

    #[test]
    fn a_go_mod_without_requirements_gets_no_go_tag() {
        let hubs = plan(&[(
            manifest_of("go").expect("hub"),
            "module example.com/app\n\ngo 1.24\n",
        )]);
        assert_eq!(hubs.edit, None);
    }

    #[test]
    fn a_hand_written_stanza_is_left_alone() {
        let module = format!(
            "{MODULE}\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(\n    name = \"web\",\n    pnpm_lock = \"//:{}\",\n)\nuse_repo(npm, \"web\")\n",
            lock_of("npm").expect("hub")
        );
        let dir = scratch("lock_hubs_manual").unwrap();
        write(dir.path(), MODULE_FILE, &module).unwrap();
        write(dir.path(), expand("<npm:lock>"), "").unwrap();
        write(
            dir.path(),
            expand("<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        )
        .unwrap();
        assert_eq!(
            plan_lock_hubs(dir.path()).expect("plan"),
            LockHubs::default()
        );
    }

    #[test]
    fn a_hub_without_lock_or_state_is_an_error() {
        let no_lock = dx_families::hubs()
            .iter()
            .find(|hub| hub.lock.is_none())
            .expect("a hub without lock");
        let error = lock_of(&no_lock.ecosystem).expect_err("no lock");
        assert!(error.to_string().contains("has no lock"), "{error}");
        let no_state = dx_families::hubs()
            .iter()
            .find(|hub| hub.state.is_none())
            .expect("a hub without state");
        let error = state_of(&no_state.ecosystem).expect_err("no state");
        assert!(error.to_string().contains("has no state"), "{error}");
    }

    #[test]
    fn a_lock_tag_lock_without_its_manifest_is_ignored() {
        let hubs = plan(&[(lock_of("hex").expect("hub"), "")]);
        assert_eq!(hubs.edit, None);
    }

    #[test]
    fn a_lock_without_its_manifest_is_ignored() {
        assert_eq!(
            plan(&[(expand("<cargo:lock>"), ""), (expand("<uv:lock>"), "")]),
            LockHubs::default()
        );
    }

    #[test]
    fn a_maven_manifest_without_its_lock_is_unlocked() {
        assert_eq!(
            unlocked(&[(expand("<maven:manifest>"), "")]),
            [expand("<maven:manifest>")]
        );
        assert_eq!(
            unlocked(&[
                (expand("<maven:manifest>"), ""),
                (expand("<maven:lock>"), "")
            ]),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_missing_or_empty_cargo_lock_is_unlocked() {
        assert_eq!(
            unlocked(&[(expand("<cargo:manifest>"), "")]),
            [expand("<cargo:manifest>")]
        );
        assert_eq!(
            unlocked(&[
                (expand("<cargo:manifest>"), ""),
                (expand("<cargo:lock>"), "")
            ]),
            [expand("<cargo:manifest>")]
        );
        assert_eq!(
            unlocked(&[
                (expand("<cargo:manifest>"), ""),
                (expand("<cargo:lock>"), "version = 4\n")
            ]),
            Vec::<&str>::new()
        );
        assert_eq!(
            unlocked(&[(expand("<cargo:lock>"), "")]),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_nested_exclude_resolves_from_its_package() {
        let hubs = plan(&[
            (
                "a/BUILD.bazel",
                "# gazelle:exclude web\n# gazelle:exclude *\n",
            ),
            (expand("a/web/<npm:lock>"), ""),
            (
                expand("a/web/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
        ]);
        assert_eq!(hubs, LockHubs::default());
    }

    #[test]
    fn a_nested_lock_beside_an_aspect_npm_binding_gets_its_own_binding() {
        let module = format!(
            "{MODULE}\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n"
        );
        let dir = scratch("lock_hubs_aspect_npm").unwrap();
        write(dir.path(), MODULE_FILE, &module).unwrap();
        write(dir.path(), expand("web/<npm:lock>"), "").unwrap();
        write(
            dir.path(),
            expand("web/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        )
        .unwrap();
        let first = plan_lock_hubs(dir.path()).expect("plan");
        let text = new_text(&first);
        assert!(text.contains("dx_npm = use_extension("), "{text}");
        let _file = ModuleFile::parse(text).expect("re-parses");
        write(dir.path(), MODULE_FILE, text).unwrap();
        assert_eq!(
            plan_lock_hubs(dir.path()).expect("plan"),
            LockHubs::default()
        );
    }

    #[test]
    fn a_nested_module_keeps_its_own_locks() {
        let hubs = plan(&[
            ("sub/MODULE.bazel", ""),
            (
                expand("sub/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
            (expand("sub/<npm:lock>"), ""),
            (expand("sub/<cargo:manifest>"), ""),
            (expand("sub/<cargo:lock>"), ""),
        ]);
        assert!(hubs.edit.is_none());
        assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
    }

    #[test]
    fn a_pnpm_lock_without_a_dependency_gets_no_hub() {
        let hubs = plan(&[(expand("<npm:lock>"), ""), (expand("<npm:manifest>"), "{}")]);
        assert_eq!(hubs, LockHubs::default());
    }

    #[test]
    fn a_pub_extension_from_this_repository_is_left_alone() {
        let dir = scratch("lock_hubs").unwrap();
        write(
            dir.path(),
            MODULE_FILE,
            &format!(
                "{MODULE}pub = use_extension(\"//dart:extensions.bzl\", \"pub\")\npub.from_lock(\n    name = \"pub_deps\",\n    lock = \"//:{}\",\n)\nuse_repo(pub, \"pub_deps\")\n",
                lock_of("pub").expect("hub")
            ),
        ).unwrap();
        write(dir.path(), lock_of("pub").expect("hub"), "").unwrap();
        write(dir.path(), manifest_of("pub").expect("hub"), "").unwrap();
        assert_eq!(plan_lock_hubs(dir.path()).expect("plan").edit, None);
    }

    #[test]
    fn a_pubspec_with_no_package_needs_no_lock() {
        for manifest in [
            "name: app\n",
            "name: app\ndependencies:\n",
            "name: app\ndependencies: {}\n",
            "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n",
        ] {
            assert_eq!(
                unlocked(&[(expand("<pub:manifest>"), manifest)]),
                Vec::<&str>::new(),
                "{manifest}"
            );
        }
    }

    #[test]
    fn a_pubspec_without_its_lock_is_unlocked() {
        let manifest = "name: app\ndependencies:\n  path: ^1.9.0\n";
        assert_eq!(
            unlocked(&[(expand("<pub:manifest>"), manifest)]),
            [expand("<pub:manifest>")]
        );
        assert_eq!(
            unlocked(&[(
                expand("<pub:manifest>"),
                "name: app\ndev_dependencies:\n  test: ^1.25.0\n"
            )]),
            [expand("<pub:manifest>")]
        );
        assert_eq!(
            unlocked(&[
                (expand("<pub:manifest>"), manifest),
                (expand("<pub:lock>"), "")
            ]),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_rockspec_without_its_lock_is_unlocked() {
        assert_eq!(
            unlocked(&[("app-1.0-1.rockspec", "")]),
            [expand("<luarocks:manifest>")]
        );
        assert_eq!(
            unlocked(&[("app-1.0-1.rockspec", ""), (expand("<luarocks:lock>"), "")]),
            Vec::<&str>::new()
        );
        assert_eq!(unlocked(&[(".rockspec", "")]), Vec::<&str>::new());
    }

    #[test]
    fn a_second_run_plans_nothing() {
        let dir = scratch("lock_hubs_twice").unwrap();
        write(dir.path(), MODULE_FILE, MODULE).unwrap();
        write(dir.path(), expand("<cargo:lock>"), "").unwrap();
        write(dir.path(), expand("<cargo:manifest>"), "").unwrap();
        write(dir.path(), expand("<uv:lock>"), "").unwrap();
        write(dir.path(), expand("<uv:manifest>"), "").unwrap();
        write(dir.path(), expand("<npm:lock>"), "").unwrap();
        write(
            dir.path(),
            expand("<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        )
        .unwrap();
        let first = plan_lock_hubs(dir.path()).expect("plan");
        write(dir.path(), MODULE_FILE, new_text(&first)).unwrap();
        assert_eq!(
            plan_lock_hubs(dir.path()).expect("plan"),
            LockHubs::default()
        );
    }

    #[test]
    fn a_stanza_for_a_gone_lock_is_reported_and_kept() {
        let module = format!(
            "{MODULE}\nuv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(\n    hub_name = \"pypi\",\n    lock = \"//svc:{}\",\n    pyproject = \"//svc:{}\",\n)\n",
            lock_of("uv").expect("hub"),
            manifest_of("uv").expect("hub")
        );
        let dir = scratch("lock_hubs_gone").unwrap();
        write(dir.path(), MODULE_FILE, &module).unwrap();
        let hubs = plan_lock_hubs(dir.path()).expect("plan");
        assert_eq!(hubs.edit, None);
        assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
        assert!(
            hubs.notes[0].contains(expand("svc/<uv:lock>")),
            "{:?}",
            hubs.notes
        );
    }

    #[test]
    fn a_wired_go_mod_is_left_alone() {
        let dir = scratch("lock_hubs").unwrap();
        write(
            dir.path(),
            MODULE_FILE,
            &format!(
                "{MODULE}go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//:{}\")\n",
                manifest_of("go").expect("hub")
            ),
        ).unwrap();
        write(
            dir.path(),
            manifest_of("go").expect("hub"),
            "module example.com/app\n",
        )
        .unwrap();
        assert_eq!(plan_lock_hubs(dir.path()).expect("plan").edit, None);
    }

    #[test]
    fn a_wired_lock_tag_ecosystem_is_left_alone() {
        let dir = scratch("lock_hubs").unwrap();
        let module = format!(
            "{MODULE}hex = use_extension(\"@rules_dx//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//:{}\")\nuse_repo(hex, \"deps\")\n",
            lock_of("hex").expect("hub")
        );
        write(dir.path(), MODULE_FILE, &module).unwrap();
        write(dir.path(), lock_of("hex").expect("hub"), "").unwrap();
        write(dir.path(), manifest_of("hex").expect("hub"), "").unwrap();
        assert_eq!(plan_lock_hubs(dir.path()).expect("plan").edit, None);
    }

    #[test]
    fn a_wired_pnpm_lock_without_allow_builds_gets_pnpm_settings() {
        assert_eq!(
            pnpm_settings(&[
                (expand("<npm:lock>"), ""),
                (expand("apps/web/<npm:lock>"), "")
            ]),
            ["pnpm-workspace.yaml", "apps/web/pnpm-workspace.yaml"]
        );
        assert_eq!(pnpm_settings(&[]), Vec::<String>::new());
        assert_eq!(
            pnpm_settings(&[
                (expand("<npm:lock>"), ""),
                ("pnpm-workspace.yaml", "packages: []\n"),
                (expand("apps/web/<npm:lock>"), ""),
            ]),
            ["apps/web/pnpm-workspace.yaml"]
        );
        for pnpm in ["allowBuilds\": {}", "onlyBuiltDependencies\": []"] {
            let manifest = format!("{{\"pnpm\": {{\"{pnpm}}}}}");
            assert!(
                pnpm_settings(&[
                    (expand("<npm:lock>"), ""),
                    (expand("<npm:manifest>"), &manifest)
                ])
                .is_empty(),
                "{manifest}"
            );
        }
    }

    #[test]
    fn an_aliased_pypi_hub_is_left_alone() {
        let module = format!(
            "{MODULE}\nuv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuse_repo(uv, pypi = \"dx_pypi\")\n"
        );
        let dir = scratch("lock_hubs_alias").unwrap();
        write(dir.path(), MODULE_FILE, &module).unwrap();
        write(dir.path(), expand("<uv:lock>"), "").unwrap();
        write(dir.path(), expand("<uv:manifest>"), "").unwrap();
        assert_eq!(
            plan_lock_hubs(dir.path()).expect("plan"),
            LockHubs::default()
        );
    }

    #[test]
    fn an_exclude_is_cleaned_like_gazelle_cleans_it() {
        for exclude in ["web/", "./web", "./web/"] {
            let hubs = plan(&[
                ("BUILD.bazel", &format!("# gazelle:exclude {exclude}\n")),
                (expand("web/<npm:lock>"), ""),
                (
                    expand("web/<npm:manifest>"),
                    "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
                ),
            ]);
            assert_eq!(hubs, LockHubs::default(), "{exclude}");
        }
    }

    #[test]
    fn an_excluded_folder_is_not_planned() {
        let hubs = plan(&[
            ("BUILD.bazel", "# gazelle:exclude web\n"),
            (expand("web/<npm:lock>"), ""),
            (
                expand("web/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
        ]);
        assert_eq!(hubs, LockHubs::default());
    }

    #[test]
    fn an_extra_cargo_lock_is_reported_not_wired() {
        let hubs = plan(&[
            (expand("tools/<cargo:lock>"), ""),
            (expand("tools/<cargo:manifest>"), ""),
        ]);
        assert_eq!(hubs.edit, None);
        assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
        assert!(
            hubs.notes[0].contains(expand("tools/<cargo:lock>")),
            "{:?}",
            hubs.notes
        );
    }

    #[test]
    fn an_unknown_ecosystem_is_an_error_not_a_panic() {
        for lookup in [lock_of, manifest_of, state_of] {
            let error = lookup("no-such-ecosystem").expect_err("unknown");
            assert!(
                error
                    .to_string()
                    .contains("no setup.hubs entry for no-such-ecosystem"),
                "{error}"
            );
        }
    }

    #[test]
    fn an_unparsable_pubspec_is_unlocked_so_the_resolver_reports_it() {
        assert_eq!(
            unlocked(&[(expand("<pub:manifest>"), "dependencies: [\n")]),
            [expand("<pub:manifest>")]
        );
    }

    #[test]
    fn cargo_lock_gets_a_crates_hub_with_workspace_members() {
        let hubs = plan(&[
            (expand("<cargo:lock>"), ""),
            (
                expand("<cargo:manifest>"),
                "[workspace]\nmembers = [\"app\", \"libs/*\", \"gone\"]\n",
            ),
            (expand("app/<cargo:manifest>"), ""),
        ]);
        let text = new_text(&hubs);
        assert!(text.starts_with(MODULE), "{text}");
        assert!(!text.contains("bazel_dep(name = \"rules_rust\""), "{text}");
        assert!(
            text.contains(
                expand("cargo.from_cargo(\n    name = \"crates\",\n    cargo_lockfile = \"//:<cargo:lock>\",\n    manifests = [\n        \"//:<cargo:manifest>\",\n        \"//app:<cargo:manifest>\",\n    ],\n)\ncargo.annotation(\n")
            ),
            "{text}"
        );
        assert!(
            text.contains("cargo.annotation(\n    build_script_env = {\n        \"CFLAGS\": \"$(DX_BS_CFLAGS)\",\n        \"CXXFLAGS\": \"$(DX_BS_CXXFLAGS)\",\n        \"HOST_AR\""),
            "{text}"
        );
        assert!(
            text.contains("        \"TARGET_CXX\": \"$(DX_BS_TARGET_CXX)\",\n    },\n    build_script_toolchains = [\"@rules_dx//rust:build_script_cc_env\"],\n    crate = \"*\",\n)\nuse_repo(cargo, \"crates\")\n"),
            "{text}"
        );
        assert_eq!(hubs.notes.len(), 2, "{:?}", hubs.notes);
        assert!(hubs.notes[0].contains("libs/*"), "{:?}", hubs.notes);
        assert!(hubs.notes[1].contains("gone"), "{:?}", hubs.notes);
    }

    #[test]
    fn cargo_members_with_a_dot_slash_get_clean_labels() {
        let hubs = plan(&[
            (expand("<cargo:lock>"), ""),
            (
                expand("<cargo:manifest>"),
                "[workspace]\nmembers = [\"./app\", \"./\"]\n",
            ),
            (expand("app/<cargo:manifest>"), ""),
        ]);
        let text = new_text(&hubs);
        assert!(
            text.contains(expand("\"//app:<cargo:manifest>\"")),
            "{text}"
        );
        assert!(!text.contains("//./"), "{text}");
        assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
    }

    #[test]
    fn composer_and_dub_manifests_without_their_lock_are_unlocked() {
        assert_eq!(
            unlocked(&[
                (expand("<composer:manifest>"), "{}"),
                (expand("<dub:manifest>"), "{}")
            ]),
            [expand("<composer:manifest>"), expand("<dub:manifest>")]
        );
        assert_eq!(
            unlocked(&[
                (expand("<composer:manifest>"), "{}"),
                (expand("<composer:lock>"), ""),
                (expand("<dub:manifest>"), "{}"),
                (expand("<dub:lock>"), "")
            ]),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn fixture_testdata_and_example_locks_are_ignored() {
        let hubs = plan(&[
            (expand("a/testdata/<uv:lock>"), ""),
            (expand("a/testdata/<uv:manifest>"), ""),
            (expand("fixtures/x/<npm:lock>"), ""),
            (
                expand("fixtures/x/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
            (expand("examples/app/<npm:lock>"), ""),
            (
                expand("examples/app/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
        ]);
        assert_eq!(hubs, LockHubs::default());
    }

    #[test]
    fn go_mod_gets_a_go_from_file_tag() {
        let hubs = plan(&[(
            manifest_of("go").expect("hub"),
            "module example.com/app\n\nrequire github.com/a/b v1.0.0\n",
        )]);
        let text = new_text(&hubs);
        assert!(
            text.contains(&format!(
                "go = use_extension(\"@rules_dx//go:extensions.bzl\", \"go\")\ngo.from_file(go_mod = \"//:{}\")\n",
                manifest_of("go").expect("hub")
            )) || text.contains(&format!("go.from_file(\n    go_mod = \"//:{}\",\n)\n", manifest_of("go").expect("hub"))),
            "{text}"
        );
        assert!(!text.contains("use_repo"), "{text}");
    }

    fn lock_stanza(ecosystem: &str, name: &str, dir: &str) -> String {
        let hub = dx_families::hub(ecosystem).expect("hub");
        format!(
            "{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"{name}\", lock = \"//{dir}:{lock}\")\n",
            e = hub.ecosystem,
            x = hub.extension,
            tag = hub.tag.as_deref().expect("tag"),
            lock = hub.lock.as_deref().expect("lock"),
        )
    }

    #[test]
    fn lock_tag_ecosystems_get_a_hub_each() {
        for ecosystem in LOCK_TAG_ECOSYSTEMS {
            let eco = hub_of(ecosystem).expect("hub");
            let lock = eco.lock.as_deref().expect("lock").replace('*', "app");
            let manifest = eco.manifest.replace('*', "app");
            let hubs = plan(&[(lock.as_str(), ""), (manifest.as_str(), "")]);
            let text = new_text(&hubs);
            let tag = eco.tag.as_deref().expect("tag");
            assert!(
                text.contains(&format!(
                    "{}.{tag}(\n    name = \"{}\",\n    lock = \"//:{lock}\",\n)\nuse_repo({}, \"{}\")\n",
                    eco.ecosystem, eco.hub, eco.ecosystem, eco.hub
                )),
                "{ecosystem}: {text}"
            );
        }
    }

    #[test]
    fn maven_manifest_and_lock_get_a_from_toml_hub_with_no_coordinate() {
        let hubs = plan(&[
            (
                manifest_of("maven").expect("hub"),
                "[libraries]\nguava = \"com.google.guava:guava:33.4.0-jre\"\n",
            ),
            (lock_of("maven").expect("hub"), "{}"),
        ]);
        let text = new_text(&hubs);
        assert!(
            text.contains(&format!(
                "maven.from_toml(\n    name = \"maven\",\n    libs_versions_toml = \"//:{}\",\n)\nmaven.install(\n    name = \"maven\",\n    lock_file = \"//:{}\",\n)\nuse_repo(maven, \"maven\")\n",
                manifest_of("maven").expect("hub"),
                lock_of("maven").expect("hub")
            )),
            "{text}"
        );
        assert!(!text.contains("guava"), "{text}");
    }

    fn maven_stanza(name: &str) -> String {
        format!(
            "maven.from_toml(name = \"{name}\", libs_versions_toml = \"//{name}:{}\")\nmaven.install(name = \"{name}\", lock_file = \"//{name}:{}\")\n",
            expand("<maven:manifest>"),
            expand("<maven:lock>"),
        )
    }

    #[test]
    fn nested_uv_and_pnpm_locks_get_their_own_projects() {
        let hubs = plan(&[
            (expand("<uv:lock>"), ""),
            (expand("<uv:manifest>"), ""),
            (expand("svc/<uv:lock>"), ""),
            (expand("svc/<uv:manifest>"), ""),
            (expand("web/app/<npm:lock>"), ""),
            (
                expand("web/app/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
            (expand("<npm:lock>"), ""),
            (
                expand("<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
            (expand("node_modules/x/<npm:lock>"), ""),
            (
                expand("node_modules/x/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
        ]);
        let text = new_text(&hubs);
        assert!(
            text.contains(expand("lock = \"//svc:<uv:lock>\"")),
            "{text}"
        );
        assert!(text.contains(expand("lock = \"//:<uv:lock>\"")), "{text}");
        assert_eq!(text.matches("declare_hub").count(), 1, "{text}");
        assert!(text.contains("name = \"npm_web_app\""), "{text}");
        assert!(
            text.contains(expand("pnpm_lock = \"//web/app:<npm:lock>\"")),
            "{text}"
        );
        assert!(
            text.contains("use_repo(npm, \"npm\", \"npm_web_app\")"),
            "{text}"
        );
        assert!(!text.contains("node_modules"), "{text}");
    }

    fn new_text(hubs: &LockHubs) -> &str {
        &hubs.edit.as_ref().expect("an edit").new
    }

    #[test]
    fn npm_folders_that_share_a_hub_name_plan_one_hub_and_note_the_other() {
        let manifest = "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}";
        let hubs = plan(&[
            (expand("web/app/<npm:lock>"), ""),
            (expand("web/app/<npm:manifest>"), manifest),
            (expand("web_app/<npm:lock>"), ""),
            (expand("web_app/<npm:manifest>"), manifest),
        ]);
        let text = new_text(&hubs);
        assert_eq!(text.matches("name = \"npm_web_app\"").count(), 1, "{text}");
        assert!(
            text.contains(expand("pnpm_lock = \"//web/app:<npm:lock>\"")),
            "{text}"
        );
        assert!(text.contains("use_repo(npm, \"npm_web_app\")"), "{text}");
        let _file = ModuleFile::parse(text).expect("re-parses");
        assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
        assert!(
            hubs.notes[0].contains("\"npm_web_app\"") && hubs.notes[0].contains("web_app"),
            "{:?}",
            hubs.notes
        );
    }

    #[test]
    fn only_pnpm_packages_without_a_lock_are_unlocked() {
        let pnpm =
            "{\"packageManager\": \"pnpm@9.1.0\", \"dependencies\": {\"left-pad\": \"1.3.0\"}}";
        assert_eq!(
            unlocked(&[(expand("<npm:manifest>"), pnpm)]),
            [expand("<npm:manifest>")]
        );
        assert_eq!(
            unlocked(&[
                (expand("<npm:manifest>"), "{}"),
                ("pnpm-workspace.yaml", "")
            ]),
            [expand("<npm:manifest>")]
        );
        assert_eq!(
            unlocked(&[(expand("<npm:manifest>"), "{}")]),
            Vec::<&str>::new()
        );
        assert_eq!(
            unlocked(&[(
                expand("<npm:manifest>"),
                "{\"packageManager\": \"pnpm@9.1.0\"}"
            )]),
            Vec::<&str>::new()
        );
        assert_eq!(
            unlocked(&[(expand("<npm:manifest>"), "{\"packageManager\": \"yarn@4\"}")]),
            Vec::<&str>::new()
        );
        for lock in [expand("<npm:lock>"), "package-lock.json", "yarn.lock"] {
            assert!(
                unlocked(&[(expand("<npm:manifest>"), pnpm), (lock, "")]).is_empty(),
                "{lock}"
            );
        }
    }

    #[test]
    fn only_uv_pyprojects_without_a_lock_are_unlocked() {
        let project = "[project]\nname = \"app\"\n";
        assert_eq!(
            unlocked(&[(expand("<uv:manifest>"), project)]),
            [expand("<uv:manifest>")]
        );
        assert_eq!(
            unlocked(&[
                (expand("<uv:manifest>"), project),
                (expand("<uv:lock>"), "")
            ]),
            Vec::<&str>::new()
        );
        assert_eq!(
            unlocked(&[(expand("<uv:manifest>"), "[tool.ruff]\n")]),
            Vec::<&str>::new()
        );
        for tool in ["[tool.poetry]\n", "[tool.pdm]\n"] {
            let text = format!("{project}{tool}");
            assert!(
                unlocked(&[(expand("<uv:manifest>"), &text)]).is_empty(),
                "{tool}"
            );
        }
    }

    fn plan(files: &[(&str, &str)]) -> LockHubs {
        let dir = scratch("lock_hubs").unwrap();
        write(dir.path(), MODULE_FILE, MODULE).unwrap();
        for entry in files {
            let (rel, text) = (&entry.0, &entry.1);
            write(dir.path(), rel, text).unwrap();
        }
        plan_lock_hubs(dir.path()).expect("plan")
    }

    #[test]
    fn pnpm_lock_gets_an_npm_hub() {
        let hubs = plan(&[
            (expand("<npm:lock>"), ""),
            (
                expand("<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
        ]);
        let text = new_text(&hubs);
        assert!(
            !text.contains("bazel_dep(name = \"aspect_rules_js\""),
            "{text}"
        );
        assert!(
            text.contains(expand("npm.npm_translate_lock(\n    name = \"npm\",\n    pnpm_lock = \"//:<npm:lock>\",\n)\nuse_repo(npm, \"npm\")\n")),
            "{text}"
        );
    }

    fn pnpm_settings(files: &[(&str, &str)]) -> Vec<String> {
        let module = format!(
            "{MODULE}\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:{}\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//apps/web:{}\")\nnpm.npm_translate_lock(name = \"ext\", pnpm_lock = \"@other//:{}\")\nuse_repo(npm, \"npm\", \"web\", \"ext\")\n",
            lock_of("npm").expect("hub"),
            lock_of("npm").expect("hub"),
            lock_of("npm").expect("hub"),
        );
        let dir = scratch("pnpm_settings").unwrap();
        write(dir.path(), MODULE_FILE, &module).unwrap();
        for entry in files {
            let (rel, text) = (&entry.0, &entry.1);
            write(dir.path(), rel, text).unwrap();
        }
        plan_pnpm_settings(dir.path()).expect("plan")
    }

    #[test]
    fn pubspec_lock_gets_a_pub_deps_hub() {
        let hubs = plan(&[
            (lock_of("pub").expect("hub"), ""),
            (manifest_of("pub").expect("hub"), ""),
        ]);
        let text = new_text(&hubs);
        assert!(!text.contains("bazel_dep(name = \"rules_dart\""), "{text}");
        assert!(
            text.contains(&format!("pub.from_lock(\n    name = \"pub_deps\",\n    lock = \"//:{}\",\n)\nuse_repo(pub, \"pub_deps\")\n", lock_of("pub").expect("hub"))),
            "{text}"
        );
    }

    #[test]
    fn pubspec_lock_without_its_manifest_is_left_alone() {
        assert_eq!(plan(&[(lock_of("pub").expect("hub"), "")]).edit, None);
    }

    #[test]
    fn resolver_sets_need_a_resolver_and_the_manifest() {
        let dir = scratch("resolver_sets").unwrap();
        let module = [
            lock_stanza("composer", "web", "php"),
            lock_stanza("composer", "gone", "old"),
            lock_stanza("pub", "dart", "dart"),
            lock_stanza("pub", "app", "app"),
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n"
                .to_owned(),
            maven_stanza("jvm"),
            maven_stanza("rje"),
        ]
        .concat();
        write(dir.path(), MODULE_FILE, &module).unwrap();
        write(
            dir.path(),
            &format!("dart/{}", expand("<pub:manifest>")),
            "",
        )
        .unwrap();
        write(
            dir.path(),
            &format!("app/{}", expand("<pub:manifest>")),
            "dependencies:\n  flutter:\n    sdk: flutter\n",
        )
        .unwrap();
        write(
            dir.path(),
            &format!("php/{}", expand("<composer:manifest>")),
            "{}",
        )
        .unwrap();
        for jvm in ["jvm", "rje"] {
            write(
                dir.path(),
                &format!("{jvm}/{}", expand("<maven:manifest>")),
                "",
            )
            .unwrap();
        }
        write(
            dir.path(),
            &format!("jvm/{}", expand("<maven:lock>")),
            "{\n  \"__DX_INPUTS_SHA256\": \"00\"\n}\n",
        )
        .unwrap();
        write(
            dir.path(),
            &format!("rje/{}", expand("<maven:lock>")),
            "{\n  \"__INPUT_ARTIFACTS_HASH\": 1\n}\n",
        )
        .unwrap();
        let sets = resolver_sets(dir.path()).expect("sets");
        let set = |name: &str, dir: &str, ecosystem: &str| {
            let hub = dx_families::hub(ecosystem).expect("hub");
            ResolverSet {
                name: name.to_owned(),
                dir: dir.to_owned(),
                manifest: &hub.manifest,
                resolver: hub.resolver.as_deref().expect("resolver"),
            }
        };
        assert_eq!(
            sets,
            [
                set("dart", "dart", "pub"),
                set("jvm", "jvm", "maven"),
                set("web", "php", "composer"),
            ]
        );
        let none = scratch("resolver_sets_none").unwrap();
        assert_eq!(resolver_sets(none.path()).expect("sets"), []);
    }

    fn expand(template: &str) -> &'static str {
        let mut text = template.to_owned();
        for eco in [
            "cargo", "npm", "uv", "composer", "dub", "luarocks", "maven", "pub",
        ] {
            text = text.replace(&format!("<{eco}:manifest>"), manifest_of(eco).expect("hub"));
            text = text.replace(&format!("<{eco}:lock>"), lock_of(eco).expect("hub"));
        }
        Box::leak(text.into_boxed_str())
    }

    #[test]
    fn the_pnpm_tool_gets_an_extension_once() {
        let dir = scratch("pnpm_tool").unwrap();
        write(dir.path(), "MODULE.bazel", MODULE).unwrap();
        let plan = plan_pnpm_tool(dir.path()).expect("plan");
        let edit = plan.edit.expect("edit");
        assert!(
            !edit.new.contains("bazel_dep(name = \"aspect_rules_js\""),
            "{}",
            edit.new
        );
        assert!(
            edit.new.contains("pnpm = use_extension(\"@rules_dx//javascript:extensions.bzl\", \"pnpm\")\nuse_repo(pnpm, \"pnpm\")\n"),
            "{}",
            edit.new
        );
        write(dir.path(), "MODULE.bazel", &edit.new).unwrap();
        assert_eq!(
            plan_pnpm_tool(dir.path()).expect("again"),
            LockHubs::default()
        );
    }

    fn unlocked(files: &[(&str, &str)]) -> Vec<&'static str> {
        let dir = scratch("unlocked").unwrap();
        for entry in files {
            let (rel, text) = (&entry.0, &entry.1);
            write(dir.path(), rel, text).unwrap();
        }
        unlocked_manifests(dir.path()).expect("hub")
    }

    #[test]
    fn uv_lock_gets_a_pypi_hub() {
        let hubs = plan(&[(expand("<uv:lock>"), ""), (expand("<uv:manifest>"), "")]);
        let text = new_text(&hubs);
        assert!(!text.contains("bazel_dep(name = \"rules_py\""), "{text}");
        assert!(
            text.contains("uv.declare_hub(\n    hub_name = \"pypi\",\n)"),
            "{text}"
        );
        assert!(text.contains(expand("lock = \"//:<uv:lock>\"")), "{text}");
        assert!(
            text.contains(expand("pyproject = \"//:<uv:manifest>\"")),
            "{text}"
        );
        assert!(text.ends_with("use_repo(uv, \"pypi\")\n"), "{text}");
    }
}
