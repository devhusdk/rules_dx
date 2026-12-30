use super::MODULE_BAZEL;
use super::file_checks::{in_dir, optional_toml, read_failed, read_or};
use super::lock_files::{
    cabal_freeze, composer_lock, cpanfile_snapshot, dub_manifests, dub_selections, gemfile_lock,
    julia_manifest, mix_lock, package_resolved,
};
use super::npm::npm_member_manifests;
use super::types::{DependencySet, DependencySetsError, Registry, RepoHub, UnreadCargo};
use super::validation::{beside, check_conflicts, hub_set, manifest_dir, pattern_matches};
use crate::go_work::read_go_work;
use crate::lock_hubs::{hub_name, lock_of, manifest_of, sources_of};
use crate::source_tree::SourceTree;
use alloc::rc::Rc;
use core::slice;
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::Ecosystem;
use dx_error::{DxError, Location};
use dx_module_bazel::{ExtensionImports, ModuleError, RULES_DX, RepoImport, is_lock_extension};
use globset::{Glob, GlobBuilder};
use std::collections::BTreeSet;
use std::fs::{self, DirEntry};
use std::io;
use std::path::Path;

#[inline]
pub fn load(workspace: &Path) -> Result<Option<Registry>, DependencySetsError> {
    let read = |rel: &str| fs::read_to_string(workspace.join(rel));
    let Some(root) = if_exists(read(MODULE_BAZEL)).map_err(read_failed(MODULE_BAZEL))? else {
        return Ok(None);
    };
    discover_with_dirs(&root, &read, &subdirs(workspace), &file_names(workspace))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnlockedHub {
    pub ecosystem: Ecosystem,
    pub location: Location,
    pub missing: &'static str,
    pub name: String,
}

fn workspace_modules(workspace: &Path) -> Result<Vec<Module>, DependencySetsError> {
    let read = |rel: &str| fs::read_to_string(workspace.join(rel));
    if_exists(read(MODULE_BAZEL))
        .map_err(read_failed(MODULE_BAZEL))?
        .map_or_else(|| Ok(Vec::new()), |root| modules_of(&root, &read))
}

fn own_repo_name(modules: &[Module]) -> Option<&str> {
    modules
        .iter()
        .find_map(|module| module.file.own_repo_name())
}

#[inline]
pub fn named_files(workspace: &Path) -> Result<BTreeSet<String>, DependencySetsError> {
    let modules = workspace_modules(workspace)?;
    let own = own_repo_name(&modules);
    let is_file =
        |rel: &str| fs::symlink_metadata(workspace.join(rel)).is_ok_and(|found| !found.is_dir());
    Ok(modules
        .iter()
        .flat_map(|module| module.file.main_repo_files(own, &is_file))
        .collect())
}

#[inline]
pub fn lock_extension_imports(workspace: &Path) -> Result<Vec<RepoImport>, DependencySetsError> {
    Ok(workspace_modules(workspace)?
        .iter()
        .flat_map(Module::lock_extension_imports)
        .collect())
}

pub const GO_CONFIG_REPOSITORY: &str = "bazel_gazelle_go_repository_config";

#[must_use]
#[inline]
pub fn is_go_config_repository(canonical: &str) -> bool {
    extension_repository(canonical).is_some_and(|(_module, extension, repo)| {
        extension == "go_deps" && repo == GO_CONFIG_REPOSITORY
    })
}

fn extension_repository(canonical: &str) -> Option<(&str, &str, &str)> {
    let mut parts = canonical.splitn(4, '+');
    let (module, _version) = (parts.next()?, parts.next()?);
    let (extension, rest) = (parts.next()?, parts.next()?);
    let (extension, repo) = match extension.strip_prefix('_') {
        Some(isolated) => (isolated, rest.splitn(4, '+').nth(3)?),
        None => (extension, rest),
    };
    let name = extension.trim_end_matches(|digit: char| digit.is_ascii_digit());
    Some((module, name, repo))
}

#[must_use]
#[inline]
pub fn is_lock_repository(canonical: &str) -> bool {
    let Some((module, extension, _repo)) = extension_repository(canonical) else {
        return false;
    };
    is_lock_extension(module, extension)
        || (module == RULES_DX
            && dx_families::hubs()
                .iter()
                .any(|hub| hub.extension_name() == extension))
}

#[inline]
pub fn unlocked_hubs(workspace: &Path) -> Result<Vec<UnlockedHub>, DependencySetsError> {
    let mut hubs = Vec::new();
    for module in &workspace_modules(workspace)? {
        let problem = |error: ModuleError| module.problem(&error);
        let mut add = |ecosystem, missing, name: &str, line| {
            hubs.push(UnlockedHub {
                ecosystem,
                location: Location::new(module.rel.as_str()).with_line(Some(line)),
                missing,
                name: name.to_owned(),
            });
        };
        for cargo in module.file.cargo_hubs().map_err(problem)? {
            if cargo.cargo_lock.is_none() {
                add(Ecosystem::Cargo, "cargo_lock", cargo.name, cargo.line);
            } else if cargo.cargo_toml.is_none() {
                add(Ecosystem::Cargo, "cargo_toml", cargo.name, cargo.line);
            }
        }
        for (name, line, missing) in module.file.maven_incomplete().map_err(problem)? {
            add(Ecosystem::Maven, missing, name, line);
        }
        for npm in module.file.npm_translate_locks().map_err(problem)? {
            if npm.pnpm_lock.is_none() {
                add(Ecosystem::Npm, "pnpm_lock", npm.name, npm.line);
            }
        }
    }
    Ok(hubs)
}

fn modules_of(
    root: &str,
    read: &dyn Fn(&str) -> io::Result<String>,
) -> Result<Vec<Module>, DependencySetsError> {
    let module_error = |detail: DxError| DependencySetsError::Module { detail };
    let read_include = |label: &str| {
        let rel = dx_module_bazel::include_rel("", label)
            .map_err(|error| module_error(DxError::failure(error)))?;
        read(&rel).map_err(read_or(&rel, |error| {
            module_error(
                DxError::failure(format!("{rel}: {error}"))
                    .with_location(Some(Location::new(rel.as_str()))),
            )
        }))
    };
    let files = dx_module_bazel::load_with_includes_labeled(root, &read_include)
        .map_err(|error| error.into_error(module_error))?;
    let imports = Rc::new(ExtensionImports::of(files.iter().map(|(_, file)| file)));
    Ok(files
        .into_iter()
        .map(|(label, file)| Module {
            file,
            imports: Rc::clone(&imports),
            rel: label
                .and_then(|include| dx_module_bazel::label_path(&include).ok())
                .unwrap_or_else(|| MODULE_BAZEL.to_owned()),
        })
        .collect())
}

#[inline]
pub fn discover(
    root: &str,
    read: &dyn Fn(&str) -> io::Result<String>,
) -> Result<Option<Registry>, DependencySetsError> {
    discover_with_dirs(root, read, &|_: &str| Ok(Vec::new()), &|_: &str| {
        Ok(Vec::new())
    })
}

#[inline]
pub fn discover_with_dirs(
    root: &str,
    read: &dyn Fn(&str) -> io::Result<String>,
    dirs: &dyn Fn(&str) -> io::Result<Vec<String>>,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Result<Option<Registry>, DependencySetsError> {
    let mut sets = Vec::new();
    for module in &modules_of(root, read)? {
        module_sets(module, read, dirs, files, &mut sets)?;
    }
    if sets.is_empty() {
        return Ok(None);
    }
    check_conflicts(&sets)?;
    sets.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(Some(Registry { sets }))
}

fn module_sets(
    module: &Module,
    read: &dyn Fn(&str) -> io::Result<String>,
    dirs: &dyn Fn(&str) -> io::Result<Vec<String>>,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    cargo_maven_sets(module, read, dirs, sets)?;
    npm_sets(module, read, dirs, sets)?;
    uv_ruby_sets(module, sets)?;
    go_sets(module, read, sets)?;
    cpan_pub_hex_composer_sets(module, read, sets)?;
    fpm_dub_zig_luarocks_powershell_sets(module, read, files, sets)?;
    opam_cabal_ansible_bicep_terraform_sets(module, files, sets)?;
    julia_swiftpm_nuget_deno_sets(module, read, sets)
}

struct Module {
    file: dx_module_bazel::ModuleFile,
    imports: Rc<ExtensionImports>,
    rel: String,
}

impl Module {
    fn label_path(&self, label: &str) -> Result<String, DependencySetsError> {
        dx_module_bazel::label_path(label).map_err(|detail| self.failure(detail, None))
    }

    fn failure(&self, detail: String, line: Option<usize>) -> DependencySetsError {
        DependencySetsError::Module {
            detail: DxError::failure(detail)
                .with_location(Some(Location::new(self.rel.as_str()).with_line(line))),
        }
    }

    fn hub_set(
        &self,
        line: usize,
        name: &str,
        ecosystem: Ecosystem,
        manifests: Vec<String>,
        locks: Vec<String>,
    ) -> Result<DependencySet, DependencySetsError> {
        Ok(DependencySet {
            hub: RepoHub {
                imports: self.imports.of_tag(&self.file, line).to_vec(),
                name: Some(name.to_owned()),
            },
            ..hub_set(name, ecosystem, manifests, locks)?
        })
    }

    fn lock_extension_imports(&self) -> Vec<RepoImport> {
        let file = &self.file;
        let mut bindings = file.lock_extension_bindings();
        for hub in dx_families::hubs() {
            bindings.extend(file.hub_bindings(&hub.extension, hub.extension_name()));
        }
        bindings
            .into_iter()
            .flat_map(|(binding, line)| self.imports.of_binding(file, binding, line))
            .cloned()
            .collect()
    }

    fn problem(&self, error: &ModuleError) -> DependencySetsError {
        self.failure(error.to_string(), error.line())
    }
}

fn cargo_maven_sets(
    module: &Module,
    read: &dyn Fn(&str) -> io::Result<String>,
    dirs: &dyn Fn(&str) -> io::Result<Vec<String>>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| module.label_path(label);
    let hub = |error: ModuleError| module.problem(&error);
    for cargo in module.file.cargo_hubs().map_err(hub)? {
        let (Some(cargo_lock), Some(cargo_toml)) = (cargo.cargo_lock, cargo.cargo_toml) else {
            continue;
        };
        let cargo_toml = path(cargo_toml)?;
        let (manifests, unread) = match cargo_manifests(&cargo_toml, read, dirs) {
            Ok(manifests) => (manifests, None),
            Err(error) => (vec![cargo_toml], Some(error)),
        };
        sets.push(DependencySet {
            unread,
            ..module.hub_set(
                cargo.line,
                cargo.name,
                Ecosystem::Cargo,
                manifests,
                vec![path(cargo_lock)?],
            )?
        });
    }
    let from_tomls = module.file.maven_from_tomls();
    for install in module.file.maven_installs().map_err(hub)? {
        let Some(lock_label) = install.lock_file else {
            continue;
        };
        let Some(&(_, catalog)) = from_tomls.iter().find(|entry| entry.0 == install.name) else {
            continue;
        };
        sets.push(module.hub_set(
            install.line,
            install.name,
            Ecosystem::Maven,
            vec![path(catalog)?],
            vec![path(lock_label)?],
        )?);
    }
    Ok(())
}

fn named_after(hub: &str, dir: &str) -> bool {
    dx_families::hub("uv").is_some_and(|uv| hub_name(&uv.hub, dir, &|_| false) == hub)
}

fn npm_sets(
    module: &Module,
    read: &dyn Fn(&str) -> io::Result<String>,
    dirs: &dyn Fn(&str) -> io::Result<Vec<String>>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let hubs = module
        .file
        .npm_translate_locks()
        .map_err(|error| module.problem(&error))?;
    let mut roots = Vec::new();
    for npm in hubs {
        if let Some(lock_label) = npm.pnpm_lock {
            let lock = module.label_path(lock_label)?;
            let manifest = beside(&lock, manifest_of("npm")?);
            roots.push((npm, lock, manifest));
        }
    }
    let owned: BTreeSet<&str> = roots.iter().map(|root| root.2.as_str()).collect();
    for (npm, lock, manifest) in &roots {
        let mut manifests = vec![manifest.clone()];
        let unread = match npm_member_manifests(manifest, read, dirs) {
            Ok(members) => {
                manifests.extend(
                    members
                        .into_iter()
                        .filter(|member| !owned.contains(member.as_str())),
                );
                None
            }
            Err(error) => Some(error),
        };
        sets.push(DependencySet {
            unread,
            ..module.hub_set(
                npm.line,
                npm.name,
                Ecosystem::Npm,
                manifests,
                vec![lock.clone()],
            )?
        });
    }
    Ok(())
}

fn uv_ruby_sets(module: &Module, sets: &mut Vec<DependencySet>) -> Result<(), DependencySetsError> {
    let path = |label: &str| module.label_path(label);
    let hub = |error: ModuleError| module.problem(&error);
    for project in module.file.uv_projects().map_err(hub)? {
        let manifest = path(project.pyproject)?;
        let dir = manifest_dir(slice::from_ref(&manifest));
        let name = match dir.rsplit('/').next() {
            Some(".") | None => project.hub_name.to_owned(),
            Some(_) if named_after(project.hub_name, &dir) => project.hub_name.to_owned(),
            Some(base) => format!("{}-{base}", project.hub_name),
        };
        let set = module.hub_set(
            project.line,
            &name,
            Ecosystem::Uv,
            vec![manifest],
            vec![path(project.lock)?],
        )?;
        sets.push(DependencySet {
            hub: RepoHub {
                name: Some(project.hub_name.to_owned()),
                ..set.hub
            },
            ..set
        });
    }
    for tag in module.file.ruby_locks().map_err(hub)? {
        let lock = path(tag.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            tag.line,
            tag.name,
            Ecosystem::Ruby,
            vec![in_dir(&dir, manifest_of("ruby")?)],
            vec![lock, in_dir(&dir, gemfile_lock()?)],
        )?);
    }
    Ok(())
}

type GoFiles<'module> = (usize, Option<&'module str>, Vec<String>, Vec<String>);

fn go_sets(
    module: &Module,
    read: &dyn Fn(&str) -> io::Result<String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let hub = |error: ModuleError| module.problem(&error);
    let mut found: Vec<GoFiles<'_>> = Vec::new();
    for go in module.file.go_deps_files().map_err(hub)? {
        let manifest = module.label_path(go.go_mod)?;
        let lock = beside(&manifest, lock_of("go")?);
        match found.iter_mut().find(|entry| entry.1 == go.isolated) {
            Some((_, _, manifests, locks)) => {
                manifests.push(manifest);
                locks.push(lock);
            }
            None => found.push((go.line, go.isolated, vec![manifest], vec![lock])),
        }
    }
    for go in module.file.go_work_files().map_err(hub)? {
        let work = module.label_path(go.go_work)?;
        let text = read(&work).map_err(read_failed(&work))?;
        let folders = read_go_work(&work, &text)
            .map_err(|detail| DependencySetsError::InvalidToml {
                detail,
                line: None,
                rel: work.clone(),
            })?
            .folders;
        let manifests = folders
            .iter()
            .map(|dir| Ok(in_dir(dir, manifest_of("go")?)))
            .collect::<Result<Vec<_>, DependencySetsError>>()?;
        let mut locks = vec![format!("{work}.sum")];
        for manifest in &manifests {
            locks.push(beside(manifest, lock_of("go")?));
        }
        locks.retain(|lock| present(read, lock));
        found.push((go.line, go.isolated, manifests, locks));
    }
    for (line, isolated, manifests, locks) in found {
        let set = module.hub_set(line, go_set_name(isolated), Ecosystem::Go, manifests, locks)?;
        sets.push(DependencySet {
            hub: RepoHub {
                name: None,
                ..set.hub
            },
            ..set
        });
    }
    Ok(())
}

pub(super) fn go_set_name(isolated: Option<&str>) -> &str {
    isolated.unwrap_or("go")
}

fn cpan_pub_hex_composer_sets(
    module: &Module,
    read: &dyn Fn(&str) -> io::Result<String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| module.label_path(label);
    let hub = |error: ModuleError| module.problem(&error);
    for cpan in module.file.cpan_installs().map_err(hub)? {
        let lock = path(cpan.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            cpan.line,
            cpan.name,
            Ecosystem::Cpan,
            vec![in_dir(&dir, manifest_of("cpan")?)],
            vec![in_dir(&dir, cpanfile_snapshot()?), lock],
        )?);
    }
    for pub_lock in module.file.pub_locks().map_err(hub)? {
        let dir = manifest_dir(slice::from_ref(&path(pub_lock.lock)?));
        let manifest = in_dir(&dir, manifest_of("pub")?);
        let unread = if_exists(read(&manifest))
            .map_err(read_failed(&manifest))
            .err();
        sets.push(DependencySet {
            unread,
            ..module.hub_set(
                pub_lock.line,
                pub_lock.name,
                Ecosystem::Pub,
                vec![manifest],
                vec![in_dir(&dir, lock_of("pub")?)],
            )?
        });
    }
    for entry in module.file.mix_locks().map_err(hub)? {
        let lock = path(entry.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            entry.line,
            entry.name,
            Ecosystem::Hex,
            vec![in_dir(&dir, manifest_of("hex")?)],
            vec![in_dir(&dir, mix_lock()?), lock],
        )?);
    }
    for tag in module.file.composer_locks().map_err(hub)? {
        let lock = path(tag.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            tag.line,
            tag.name,
            Ecosystem::Composer,
            vec![in_dir(&dir, manifest_of("composer")?)],
            vec![lock, in_dir(&dir, composer_lock()?)],
        )?);
    }
    Ok(())
}

pub(super) fn matching(
    dir: &str,
    pattern: &str,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Result<Vec<String>, DependencySetsError> {
    Ok(files(dir)
        .map_err(read_failed(dir))?
        .iter()
        .filter(|name| pattern_matches(pattern, name))
        .map(|name| in_dir(dir, name))
        .collect())
}

fn fpm_dub_zig_luarocks_powershell_sets(
    module: &Module,
    read: &dyn Fn(&str) -> io::Result<String>,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| module.label_path(label);
    let hub = |error: ModuleError| module.problem(&error);
    for fpm in module.file.fpm_locks().map_err(hub)? {
        let lock = path(fpm.lock)?;
        let manifest = in_dir(&manifest_dir(slice::from_ref(&lock)), manifest_of("fpm")?);
        sets.push(module.hub_set(
            fpm.line,
            fpm.name,
            Ecosystem::Fpm,
            vec![manifest],
            vec![lock],
        )?);
    }
    for dub in module.file.dub_locks().map_err(hub)? {
        let lock = path(dub.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        let dub_manifest = manifest_of("dub")?;
        let manifest = dub_manifests()?
            .map(|file| in_dir(&dir, file))
            .find(|candidate| present(read, candidate))
            .unwrap_or_else(|| in_dir(&dir, dub_manifest));
        sets.push(module.hub_set(
            dub.line,
            dub.name,
            Ecosystem::Dub,
            vec![manifest],
            vec![lock, in_dir(&dir, dub_selections()?)],
        )?);
    }
    for zig in module.file.zig_locks().map_err(hub)? {
        let lock = path(zig.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            zig.line,
            zig.name,
            Ecosystem::Zig,
            vec![in_dir(&dir, manifest_of("zig")?)],
            vec![lock],
        )?);
    }
    for luarocks in module.file.luarocks_locks().map_err(hub)? {
        let lock = path(luarocks.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            luarocks.line,
            luarocks.name,
            Ecosystem::LuaRocks,
            matching(&dir, manifest_of("luarocks")?, files)?,
            vec![lock],
        )?);
    }
    for powershell in module.file.powershell_locks().map_err(hub)? {
        let lock = path(powershell.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            powershell.line,
            powershell.name,
            Ecosystem::PowerShell,
            vec![in_dir(&dir, manifest_of("powershell")?)],
            vec![lock],
        )?);
    }
    Ok(())
}

fn opam_cabal_ansible_bicep_terraform_sets(
    module: &Module,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| module.label_path(label);
    let hub = |error: ModuleError| module.problem(&error);
    for opam in module.file.opam_packages().map_err(hub)? {
        let lock = path(opam.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        let mut locks = matching(&dir, "*.opam.locked", files)?;
        locks.push(lock);
        sets.push(module.hub_set(
            opam.line,
            opam.name,
            Ecosystem::Opam,
            matching(&dir, manifest_of("opam")?, files)?,
            locks,
        )?);
    }
    for haskell in module.file.haskell_packages().map_err(hub)? {
        let deps = path(haskell.lock)?;
        let dir = manifest_dir(slice::from_ref(&deps));
        let locks = vec![in_dir(&dir, cabal_freeze()?), deps];
        sets.push(module.hub_set(
            haskell.line,
            haskell.name,
            Ecosystem::Cabal,
            vec![in_dir(&dir, manifest_of("cabal")?)],
            locks,
        )?);
    }
    for ansible in module.file.ansible_collections().map_err(hub)? {
        let lock = path(ansible.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            ansible.line,
            ansible.name,
            Ecosystem::Ansible,
            vec![in_dir(&dir, manifest_of("ansible")?)],
            vec![lock],
        )?);
    }
    infra_sets(module, files, sets)
}

fn infra_sets(
    module: &Module,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| module.label_path(label);
    let hub = |error: ModuleError| module.problem(&error);
    for bicep in module.file.bicep_locks().map_err(hub)? {
        let lock = path(bicep.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(module.hub_set(
            bicep.line,
            bicep.name,
            Ecosystem::Bicep,
            matching(&dir, manifest_of("bicep")?, files)?,
            vec![lock],
        )?);
    }
    for apt in module.file.apt_locks().map_err(hub)? {
        sets.push(module.hub_set(
            apt.line,
            apt.name,
            Ecosystem::Apt,
            vec![Ecosystem::Apt.manifest_name().to_owned()],
            vec![path(apt.lock)?],
        )?);
    }
    for terraform in module.file.terraform_locks().map_err(hub)? {
        let lock = path(terraform.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        let mut manifests = matching(&dir, manifest_of("terraform")?, files)?;
        for pattern in sources_of("terraform")? {
            manifests.extend(matching(&dir, pattern, files)?);
        }
        sets.push(module.hub_set(
            terraform.line,
            terraform.name,
            Ecosystem::Terraform,
            manifests,
            vec![lock],
        )?);
    }
    Ok(())
}

fn julia_swiftpm_nuget_deno_sets(
    module: &Module,
    read: &dyn Fn(&str) -> io::Result<String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| module.label_path(label);
    let hub = |error: ModuleError| module.problem(&error);
    for julia in module.file.julia_manifests().map_err(hub)? {
        let dir = manifest_dir(slice::from_ref(&path(julia.lockfile)?));
        sets.push(module.hub_set(
            julia.line,
            julia.name,
            Ecosystem::Julia,
            vec![in_dir(&dir, manifest_of("julia")?)],
            vec![
                in_dir(&dir, julia_manifest()?),
                in_dir(&dir, lock_of("julia")?),
            ],
        )?);
    }
    for swift in module.file.swiftpm_locks().map_err(hub)? {
        let lock = path(swift.lock)?;
        sets.push(module.hub_set(
            swift.line,
            swift.name,
            Ecosystem::SwiftPm,
            vec![beside(&lock, manifest_of("swiftpm")?)],
            vec![beside(&lock, package_resolved()?), lock],
        )?);
    }
    for deno in module.file.deno_locks().map_err(hub)? {
        let lock = path(deno.lock)?;
        let config = beside(&lock, manifest_of("deno")?);
        let manifest = Ecosystem::Deno
            .alt_manifests()
            .iter()
            .map(|alt| beside(&lock, alt))
            .find(|alt| !present(read, &config) && present(read, alt))
            .unwrap_or(config);
        sets.push(module.hub_set(
            deno.line,
            deno.name,
            Ecosystem::Deno,
            vec![manifest],
            vec![lock],
        )?);
    }
    for nuget in module.file.nuget_locks().map_err(hub)? {
        let lock = path(nuget.lock)?;
        sets.push(module.hub_set(
            nuget.line,
            nuget.name,
            Ecosystem::Nuget,
            vec![beside(&lock, manifest_of("nuget")?)],
            vec![lock],
        )?);
    }
    Ok(())
}

pub(super) fn present(read: &dyn Fn(&str) -> io::Result<String>, rel: &str) -> bool {
    !matches!(if_exists(read(rel)), Ok(None))
}

pub(crate) fn cargo_workspace_manifests(
    workspace: &Path,
) -> Result<Vec<String>, DependencySetsError> {
    cargo_manifests(
        Ecosystem::Cargo.manifest_name(),
        &|rel| fs::read_to_string(workspace.join(rel)),
        &subdirs(workspace),
    )
}

pub(super) fn cargo_manifests(
    cargo_toml: &str,
    read: &dyn Fn(&str) -> io::Result<String>,
    dirs: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Result<Vec<String>, DependencySetsError> {
    let dir = manifest_dir(&[cargo_toml.to_owned()]);
    let parsed = optional_toml(cargo_toml, read(cargo_toml))?;
    let workspace = parsed.as_ref().and_then(|table| table.get("workspace"));
    let paths = |key: &str| -> Vec<&str> {
        workspace
            .and_then(|table| table.get(key))
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .map(|path| path.trim_matches('/').trim_start_matches("./"))
            .collect()
    };
    let excluded = paths("exclude");
    let mut manifests = vec![cargo_toml.to_owned()];
    for member in paths("members") {
        if member.is_empty() || member == "." {
            continue;
        }
        let is_glob = member.contains(GLOB_META);
        for rel in member_dirs(cargo_toml, &dir, member, dirs)? {
            if is_glob && excluded.iter().any(|ex| under(&rel, ex)) {
                continue;
            }
            let listed = in_dir(&in_dir(&dir, &rel), Ecosystem::Cargo.manifest_name());
            let manifest = dx_path_core::join_relative("", &listed).unwrap_or(listed);
            if !manifests.contains(&manifest) && present(read, &manifest) {
                manifests.push(manifest);
            }
        }
    }
    Ok(manifests)
}

pub(crate) const GLOB_META: [char; 4] = ['*', '?', '[', '{'];

pub(super) fn member_dirs(
    manifest: &str,
    dir: &str,
    member: &str,
    dirs: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Result<Vec<String>, DependencySetsError> {
    let path = member.trim_start_matches("./");
    if !path.contains(GLOB_META) {
        return Ok(vec![path.to_owned()]);
    }
    let glob = GlobBuilder::new(path)
        .literal_separator(true)
        .build()
        .map_err(|error| DependencySetsError::InvalidToml {
            detail: format!("workspace.members: {error}"),
            line: None,
            rel: manifest.to_owned(),
        })?;
    glob_dirs(dir, &glob, dirs)
}

pub(super) fn glob_dirs(
    dir: &str,
    glob: &Glob,
    dirs: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Result<Vec<String>, DependencySetsError> {
    let pattern = glob.glob();
    let matcher = glob.compile_matcher();
    let parts: Vec<&str> = pattern.split('/').collect();
    let literal = parts
        .iter()
        .take_while(|part| !part.contains(GLOB_META))
        .count();
    let depth = if pattern.contains("**") {
        usize::MAX
    } else {
        parts.len()
    };
    let mut found = Vec::new();
    let mut frontier = vec![
        parts
            .iter()
            .take(literal)
            .copied()
            .collect::<Vec<_>>()
            .join("/"),
    ];
    for _ in literal..depth {
        let mut next = Vec::new();
        for rel in &frontier {
            let base = if rel.is_empty() {
                dir.to_owned()
            } else {
                in_dir(dir, rel)
            };
            for name in dirs(&base).map_err(read_failed(&base))? {
                let child = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                if matcher.is_match(&child) {
                    found.push(child.clone());
                }
                next.push(child);
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    found.sort();
    Ok(found)
}

fn under(rel: &str, dir: &str) -> bool {
    rel == dir
        || rel
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

pub(super) fn subdirs(workspace: &Path) -> impl Fn(&str) -> io::Result<Vec<String>> {
    names_in(workspace, |entry| Ok(entry.file_type()?.is_dir()))
}

pub(super) fn file_names(workspace: &Path) -> impl Fn(&str) -> io::Result<Vec<String>> {
    names_in(workspace, |entry| Ok(!entry.path().is_dir()))
}

fn names_in(
    workspace: &Path,
    keep: fn(&DirEntry) -> io::Result<bool>,
) -> impl Fn(&str) -> io::Result<Vec<String>> {
    move |rel: &str| {
        let Some(entries) = if_exists(fs::read_dir(workspace.join(rel)))? else {
            return Ok(Vec::new());
        };
        let mut names = Vec::new();
        for result in entries {
            let entry = result?;
            if keep(&entry)? {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort();
        Ok(names)
    }
}

#[inline]
pub fn unbuilt_lock_packages(
    tree: &SourceTree,
) -> Result<Vec<Result<String, UnreadCargo>>, DependencySetsError> {
    let Some(registry) = tree.dependency_sets()? else {
        return Ok(Vec::new());
    };
    let workspace = tree.root();
    let modules = workspace_modules(workspace)?;
    let own = own_repo_name(&modules);
    let labelled: BTreeSet<String> = modules
        .iter()
        .flat_map(|module| module.file.main_repo_packages(own))
        .collect();
    let mut packages = Vec::new();
    let cargo_sets = registry
        .sets
        .iter()
        .filter(|set| set.ecosystem == Ecosystem::Cargo);
    for set in cargo_sets {
        let unread = |error: DependencySetsError| UnreadCargo {
            error,
            locks: set.locks.clone(),
        };
        if let Some(error) = set.unread.as_ref() {
            packages.push(Err(unread(error.clone())));
            continue;
        }
        for manifest in &set.manifests {
            let dir = manifest_dir(slice::from_ref(manifest));
            if has_build_file(workspace, &dir) {
                continue;
            }
            let holds_lock = labelled.contains(&dir)
                && set
                    .locks
                    .iter()
                    .any(|lock| manifest_dir(slice::from_ref(lock)) == dir);
            let package =
                match optional_toml(manifest, fs::read_to_string(workspace.join(manifest))) {
                    Ok(Some(table)) if holds_lock || table.contains_key("package") => Ok(dir),
                    Ok(_) => continue,
                    Err(error) => Err(unread(error)),
                };
            if !packages.contains(&package) {
                packages.push(package);
            }
        }
    }
    let named = registry
        .sets
        .iter()
        .filter(|set| set.ecosystem != Ecosystem::Cargo)
        .flat_map(|set| set.manifests.iter().chain(&set.locks));
    for file in named {
        let dir = manifest_dir(slice::from_ref(file));
        let package = Ok(dir.clone());
        if labelled.contains(&dir)
            && !has_build_file(workspace, &dir)
            && workspace.join(file).is_file()
            && !packages.contains(&package)
        {
            packages.push(package);
        }
    }
    Ok(packages)
}

fn has_build_file(workspace: &Path, dir: &str) -> bool {
    dx_path::bazel_package::is_package_dir(&workspace.join(dir))
}
