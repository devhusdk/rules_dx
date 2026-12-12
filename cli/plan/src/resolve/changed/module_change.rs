use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};

use super::git::{git_exit_detail, git_failure};
use super::types::{ModuleEdit, ModuleFiles, ROOT_LOCK, ROOT_MODULE};
use crate::resolve::QueryRunner;
use crate::resolve::extension_scope::{self, Names};
use crate::resolve::lock_inputs::{self, Hub, LockChange, LockKind};
use crate::resolve::module_diff::{self, Named};
use crate::resolve::module_inputs;

pub(super) fn show_at_base(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
    base: &str,
    path: &str,
) -> Result<Option<String>, dx_error::DxError> {
    let argv = vec![
        git.to_string_lossy().into_owned(),
        "show".to_owned(),
        format!("{base}:./{path}"),
    ];
    let result = runner
        .run_query(&argv, workspace)
        .map_err(|error| git_failure("show", &error.to_string()))?;
    if result.code != Some(0i32) {
        let stderr = String::from_utf8_lossy(&result.stderr);
        if stderr.contains("does not exist") || stderr.contains("exists on disk, but not in") {
            return Ok(None);
        }
        return Err(git_failure(
            "show",
            &git_exit_detail(&result.stderr, result.code),
        ));
    }
    String::from_utf8(result.stdout)
        .map(Some)
        .map_err(|error| git_failure("show", &format!("output is not UTF-8: {error}")))
}

pub(super) fn lock_change(
    path: &str,
    hubs: &[Hub],
    workspace: &Path,
    runner: &dyn QueryRunner,
    base: Option<(&Path, &str)>,
) -> Result<Vec<(String, LockChange)>, dx_error::DxError> {
    use std::fs;
    let workspace_input = || dx_error::DxError::failure(format!("workspace input {path}"));
    let kind = lock_inputs::classify(path, hubs);
    if kind == LockKind::Unknown {
        return Err(workspace_input());
    }
    let Some((git, base)) = base else {
        return Err(workspace_input());
    };
    if !workspace.join(path).is_file() {
        return Err(workspace_input());
    }
    let head = fs::read_to_string(workspace.join(path)).map_err(|error| {
        dx_error::DxError::from_io(format!("cannot read {path}: {error}"), &error)
    })?;
    let base = show_at_base(git, workspace, runner, base, path)
        .map_err(|detail| dx_error::DxError::infra(format!("cannot read {path}: {detail}")))?
        .ok_or_else(workspace_input)?;
    let changed = if matches!(kind, LockKind::Go(_)) {
        lock_inputs::changed_go(path, &base, &head)
    } else {
        kind.changed(&base, &head)
    }
    .map_err(|detail| dx_error::DxError::infra(format!("cannot read {path}: {detail}")))?;
    Ok(kind
        .hubs()
        .iter()
        .map(|hub| (hub.clone(), changed.clone()))
        .collect())
}

pub(super) fn module_text(
    path: &str,
    changed: bool,
    workspace: &Path,
    runner: &dyn QueryRunner,
    base: (&Path, &str),
) -> Result<(String, String), dx_error::DxError> {
    use std::fs;
    let workspace_input = || dx_error::DxError::failure(format!("workspace input {path}"));
    if !changed && path == ROOT_LOCK && !workspace.join(path).exists() {
        return Ok(("{}".to_owned(), "{}".to_owned()));
    }
    let head = fs::read_to_string(workspace.join(path))
        .map_err(|error| dx_error::DxError::failure(format!("workspace input {path}: {error}")))?;
    if !changed {
        return Ok((head.clone(), head));
    }
    let (git, base) = base;
    let before = show_at_base(git, workspace, runner, base, path)
        .map_err(|detail| dx_error::DxError::infra(format!("cannot read {path}: {detail}")))?
        .ok_or_else(workspace_input)?;
    Ok((before, head))
}

pub(super) fn module_files(
    text: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
) -> Result<ModuleFiles, dx_error::DxError> {
    let read_include = |label: &str| {
        let rel = dx_module_bazel::label_path(label)
            .map_err(|error| format!("workspace input {label}: {error}"))?;
        read(&rel)
    };
    dx_module_bazel::load_with_includes_labeled(text, &read_include)
        .map(|files| files.into_iter().unzip())
        .map_err(|error| {
            dx_error::DxError::failure(format!("workspace input {ROOT_MODULE}: {error}"))
        })
}

pub(super) fn module_change(
    paths: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    base: Option<(&Path, &str)>,
    startup_options: &[String],
) -> Result<ModuleEdit, dx_error::DxError> {
    use std::fs;
    let first = paths.first().map_or(ROOT_MODULE, String::as_str);
    let Some(base) = base else {
        return Err(dx_error::DxError::failure(format!(
            "workspace input {first}"
        )));
    };
    let changed = |path: &str| paths.iter().any(|changed| changed == path);
    let read_head = |rel: &str| {
        fs::read_to_string(workspace.join(rel))
            .map_err(|error| format!("workspace input {rel}: {error}"))
    };
    let read_base = |rel: &str| {
        if !changed(rel) {
            return read_head(rel);
        }
        show_at_base(base.0, workspace, runner, base.1, rel)
            .map_err(|detail| format!("cannot read {rel}: {detail}"))?
            .ok_or_else(|| format!("workspace input {rel}"))
    };
    let (base_module, head_module) =
        module_text(ROOT_MODULE, changed(ROOT_MODULE), workspace, runner, base)?;
    let (head_labels, head_files) = module_files(&head_module, &read_head)?;
    let (base_labels, base_files) = module_files(&base_module, &read_base)?;
    let diff = module_diff::module_diff(&base_files, &head_files)?;
    let mut modules: BTreeSet<String> = diff.deps.keys().cloned().collect();
    modules.extend(diff.modules);
    let mut scopes = diff.scopes;
    let includes: BTreeSet<String> = head_labels
        .iter()
        .chain(&base_labels)
        .flatten()
        .filter_map(|label| dx_module_bazel::label_path(label).ok())
        .collect();
    let mut named = module_diff::named_files(&head_files, &head_labels);
    for (path, targets) in module_diff::named_files(&base_files, &base_labels) {
        named.entry(path).or_default().extend(targets);
    }
    for path in paths {
        if path == ROOT_MODULE || path == ROOT_LOCK || includes.contains(path) {
            continue;
        }
        let targets = named
            .get(path)
            .ok_or_else(|| dx_error::DxError::failure(format!("workspace input {path}")))?;
        for target in targets {
            match *target {
                Named::Scope(ref scope) => {
                    scopes.extend([scope.clone()]);
                }
                Named::Module(ref module) => {
                    modules.extend([module.clone()]);
                }
            }
        }
    }
    let (base_lock, head_lock) =
        module_text(ROOT_LOCK, changed(ROOT_LOCK), workspace, runner, base)?;
    let lock = module_inputs::lock_changes(&base_lock, &head_lock)?;
    module_inputs::lock_pins(&head_lock, &diff.deps)?;
    modules.extend(lock.modules);
    scopes.extend(lock.scopes);
    let hub_names = Names::of(&head_files, extension_scope::ROOT);
    let mut affected = BTreeSet::new();
    if !modules.is_empty()
        || !lock.owned.is_empty()
        || scopes
            .iter()
            .any(|scope| scope.owner() != extension_scope::ROOT)
    {
        let head_registry = module_inputs::registry_files(&head_lock)?;
        let old: Vec<_> = module_inputs::registry_files(&base_lock)?
            .into_iter()
            .filter(|file| modules.contains(&file.name))
            .collect();
        let read = module_cache(workspace, startup_options, runner, &[&head_registry, &old]);
        let graph = module_inputs::module_graph(&head_registry, &read, &hub_names.multiple)?;
        let old_graph = module_inputs::module_graph(&old, &read, &hub_names.multiple)?;
        affected = module_inputs::closure(&modules, &graph.deps);
        if let Some(module) = affected.iter().find(|module| {
            graph.registers.contains(*module) || old_graph.registers.contains(*module)
        }) {
            return Err(dx_error::DxError::failure(format!(
                "changed module {module} registers toolchains"
            )));
        }
        for module in &modules {
            if graph.opaque.contains(module) || old_graph.opaque.contains(module) {
                return Err(dx_error::DxError::failure(format!(
                    "changed module {module} uses an extension outside its deps"
                )));
            }
            for usages in [&graph.usages, &old_graph.usages] {
                scopes.extend(usages.get(module).into_iter().flatten().cloned());
            }
        }
        for scope in scopes
            .iter()
            .filter(|scope| scope.owner() != extension_scope::ROOT)
        {
            if let Some(reason) = module_inputs::shared_scope(&graph, scope, &affected) {
                return Err(dx_error::DxError::failure(reason));
            }
            if let Some((module, _)) = old_graph.registered.iter().find(|entry| {
                let registered = &entry.1;
                registered.iter().any(|known| known.overlaps(scope))
            }) {
                return Err(dx_error::DxError::failure(format!(
                    "module {module} registers toolchains from {}",
                    scope.display()
                )));
            }
            if let Some(reason) = module_inputs::other_user(&old_graph, scope, &affected) {
                return Err(dx_error::DxError::failure(reason));
            }
        }
        let mut patched = affected.clone();
        if scopes
            .iter()
            .any(|scope| scope.owner() != extension_scope::ROOT)
        {
            patched.extend(graph.deps.keys().cloned());
        }
        let read_patch = |rel: &str| read_head(rel).ok();
        let original = module_inputs::module_file_of(&head_registry, &read);
        if let Some(reason) =
            module_inputs::overrides_that_widen(&head_files, &patched, &read_patch, &original)
        {
            return Err(dx_error::DxError::failure(reason));
        }
        if let Some(owner) = lock.owned.iter().find(|entry| {
            let module = &entry.1;
            !affected.contains(module)
        }) {
            let key = &owner.0;
            return Err(dx_error::DxError::failure(format!(
                "{ROOT_LOCK} changed {key}"
            )));
        }
    }
    if affected.is_empty() && scopes.is_empty() {
        return Ok(ModuleEdit {
            path: first.to_owned(),
            modules: affected,
            scopes,
            loads: Vec::new(),
        });
    }
    let owners = module_inputs::repo_owners(&head_files);
    let imported = module_diff::imported(&head_files, extension_scope::ROOT);
    let reached = |repo: &str| {
        owners
            .get(repo)
            .is_some_and(|owner| affected.contains(owner))
            || imported.get(repo).is_some_and(|scope| {
                scopes
                    .iter()
                    .any(|edited| module_diff::covers(edited, scope))
            })
    };
    for file in &head_files {
        for call in file.calls().iter().filter(|call| {
            matches!(
                call.name.as_str(),
                "register_toolchains" | "register_execution_platforms"
            )
        }) {
            if call.unpacked {
                return Err(dx_error::DxError::failure(format!(
                    "{ROOT_MODULE} {} has no literal target pattern",
                    call.name
                )));
            }
            for value in &call.positional {
                let dx_module_bazel::Value::Str(ref label) = *value else {
                    return Err(dx_error::DxError::failure(format!(
                        "{ROOT_MODULE} {} has no literal target pattern",
                        call.name
                    )));
                };
                if module_inputs::registered_repo(&label.value).is_some_and(|repo| {
                    reached(repo)
                        || affected
                            .iter()
                            .any(|module| repo.starts_with(&format!("{module}+")))
                        || scopes.iter().any(|scope| scope.matches(repo))
                }) {
                    return Err(dx_error::DxError::failure(format!(
                        "{ROOT_MODULE} registers {}",
                        label.value
                    )));
                }
            }
        }
    }
    let mut loads: BTreeSet<String> = owners
        .keys()
        .chain(imported.keys())
        .filter(|repo| reached(repo))
        .cloned()
        .collect();
    for module in &affected {
        loads.extend([format!("{module}+")]);
    }
    let path = if changed(ROOT_MODULE) {
        ROOT_MODULE
    } else if changed(ROOT_LOCK) {
        ROOT_LOCK
    } else {
        first
    };
    Ok(ModuleEdit {
        path: path.to_owned(),
        modules: affected,
        scopes,
        loads: loads.into_iter().collect(),
    })
}

pub(super) fn lock_repos(
    path: &str,
    readers: &BTreeSet<(String, String)>,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, dx_error::DxError> {
    use std::fs;
    let read_head = |rel: &str| {
        fs::read_to_string(workspace.join(rel))
            .map_err(|error| format!("workspace input {rel}: {error}"))
    };
    let text = read_head(ROOT_MODULE).map_err(dx_error::DxError::failure)?;
    let (_, files) = module_files(&text, &read_head)?;
    let names = Names::of(&files, extension_scope::ROOT);
    let mut scopes = BTreeSet::new();
    for entry in readers {
        let (bzl, name) = (&entry.0, &entry.1);
        scopes.extend([names.extension(bzl, name).ok_or_else(|| {
            dx_error::DxError::failure(format!("{path} feeds extension {name} of {bzl}"))
        })?]);
    }
    if scopes.is_empty() {
        return Err(dx_error::DxError::failure(format!(
            "{path} feeds no extension dx can name"
        )));
    }
    if scopes
        .iter()
        .any(|scope| scope.owner() != extension_scope::ROOT)
    {
        let lock = read_head(ROOT_LOCK).map_err(dx_error::DxError::failure)?;
        let registry = module_inputs::registry_files(&lock)?;
        let read = module_cache(workspace, startup_options, runner, &[&registry]);
        let graph = module_inputs::module_graph(&registry, &read, &names.multiple)?;
        for scope in &scopes {
            if let Some(reason) = module_inputs::shared_scope(&graph, scope, &BTreeSet::new()) {
                return Err(dx_error::DxError::failure(reason));
            }
        }
        let every: BTreeSet<String> = graph.deps.keys().cloned().collect();
        let read_patch = |rel: &str| read_head(rel).ok();
        let original = module_inputs::module_file_of(&registry, &read);
        if let Some(reason) =
            module_inputs::overrides_that_widen(&files, &every, &read_patch, &original)
        {
            return Err(dx_error::DxError::failure(reason));
        }
    }
    Ok(module_diff::imported(&files, extension_scope::ROOT)
        .into_iter()
        .filter(|entry| {
            let repo = &entry.1;
            scopes.iter().any(|scope| module_diff::covers(scope, repo))
        })
        .map(|(name, _)| name)
        .collect())
}

pub(super) fn module_cache<'a>(
    workspace: &Path,
    startup_options: &[String],
    runner: &'a dyn QueryRunner,
    registries: &[&[module_inputs::RegistryFile]],
) -> impl Fn(&str) -> Option<String> + 'a {
    use dx_path::host::Os;
    use dx_process::rc;
    use std::env;
    use std::fs;
    let caches = rc::repository_caches(
        &|name| env::var(name).ok(),
        workspace,
        &|path| fs::read_to_string(path).ok(),
        startup_options,
        Os::host(),
    );
    let urls: BTreeMap<String, String> = registries
        .iter()
        .flat_map(|files| files.iter())
        .map(|file| (file.hash.clone(), file.url.clone()))
        .collect();
    move |hash: &str| {
        module_inputs::cached(&caches, hash).or_else(|| {
            let bytes = runner.fetch_registry_file(urls.get(hash)?)?;
            module_inputs::verified(bytes, hash)
        })
    }
}
