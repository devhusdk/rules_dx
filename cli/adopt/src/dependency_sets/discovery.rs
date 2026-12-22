use super::file_checks::in_dir;
use super::lock_files::{
    cabal_freeze, composer_lock, cpanfile_snapshot, dub_manifests, dub_selections, gemfile_lock,
    julia_manifest, mix_lock, package_resolved, paket_lock,
};
use super::types::{DependencySet, DependencySetsError, Registry};
use super::validation::{beside, check_conflicts, hub_set, manifest_dir};
use super::{MODULE_BAZEL, REBAR_CONFIG, REBAR_LOCK, STACK_LOCK};
use crate::lock_hubs::{lock_of, manifest_of};
use crate::source_tree::SourceTree;
use core::slice;
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::Ecosystem;
use globset::GlobBuilder;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

#[inline]
pub fn load(workspace: &Path) -> Result<Option<Registry>, DependencySetsError> {
    let root = match fs::read_to_string(workspace.join(MODULE_BAZEL)) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(DependencySetsError::Read {
                detail: error.to_string(),
                rel: MODULE_BAZEL.to_owned(),
            });
        }
        Ok(text) => text,
    };
    discover_with_dirs(
        &root,
        &|rel: &str| {
            fs::read_to_string(workspace.join(rel)).map_err(|error| format!("{rel}: {error}"))
        },
        &subdirs(workspace),
        &file_names(workspace),
    )
}

#[inline]
pub fn discover(
    root: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
) -> Result<Option<Registry>, DependencySetsError> {
    discover_with_dirs(root, read, &|_: &str| Vec::new(), &|_: &str| Ok(Vec::new()))
}

#[inline]
pub fn discover_with_dirs(
    root: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
    dirs: &dyn Fn(&str) -> Vec<String>,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Result<Option<Registry>, DependencySetsError> {
    let module_error = |detail: String| DependencySetsError::Module { detail };
    let read_include = |label: &str| read(&dx_module_bazel::include_rel("", label)?);
    let modules = dx_module_bazel::load_with_includes(root, &read_include)
        .map_err(|error| module_error(error.to_string()))?;
    let mut sets = Vec::new();
    for module in &modules {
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
    module: &dx_module_bazel::ModuleFile,
    read: &dyn Fn(&str) -> Result<String, String>,
    dirs: &dyn Fn(&str) -> Vec<String>,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    cargo_maven_sets(module, read, dirs, sets)?;
    npm_uv_go_ruby_sets(module, sets)?;
    cpan_pub_hex_composer_sets(module, read, sets)?;
    fpm_dub_zig_luarocks_sets(module, read, sets)?;
    opam_cabal_ansible_bicep_sets(module, files, sets)?;
    julia_swiftpm_nuget_sets(module, sets)
}

const fn module_failure(detail: String) -> DependencySetsError {
    DependencySetsError::Module { detail }
}

fn cargo_maven_sets(
    module: &dx_module_bazel::ModuleFile,
    read: &dyn Fn(&str) -> Result<String, String>,
    dirs: &dyn Fn(&str) -> Vec<String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for cargo in module.cargo_hubs().map_err(hub)? {
        let (Some(cargo_lock), Some(cargo_toml)) = (cargo.cargo_lock, cargo.cargo_toml) else {
            continue;
        };
        let manifests = cargo_manifests(&path(cargo_toml)?, read, dirs);
        sets.push(hub_set(
            cargo.name,
            Ecosystem::Cargo,
            manifests,
            vec![path(cargo_lock)?],
        )?);
    }
    let from_tomls = module.maven_from_tomls();
    for install in module.maven_installs().map_err(hub)? {
        let Some(lock_label) = install.lock_file else {
            continue;
        };
        let lock = path(lock_label)?;
        let manifest = match from_tomls.iter().find(|entry| entry.0 == install.name) {
            Some(entry) => path(entry.1)?,
            None => MODULE_BAZEL.to_owned(),
        };
        sets.push(hub_set(
            install.name,
            Ecosystem::Maven,
            vec![manifest],
            vec![lock],
        )?);
    }
    Ok(())
}

fn npm_uv_go_ruby_sets(
    module: &dx_module_bazel::ModuleFile,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for npm in module.npm_translate_locks().map_err(hub)? {
        let Some(lock_label) = npm.pnpm_lock else {
            continue;
        };
        let lock = path(lock_label)?;
        let manifest = beside(&lock, manifest_of("npm")?);
        sets.push(hub_set(
            npm.name,
            Ecosystem::Npm,
            vec![manifest],
            vec![lock],
        )?);
    }
    for project in module.uv_projects().map_err(hub)? {
        let manifest = path(project.pyproject)?;
        let dir = manifest_dir(slice::from_ref(&manifest));
        let name = match dir.rsplit('/').next() {
            Some(".") | None => project.hub_name.to_owned(),
            Some(base) => format!("{}-{base}", project.hub_name),
        };
        sets.push(hub_set(
            &name,
            Ecosystem::Uv,
            vec![manifest],
            vec![path(project.lock)?],
        )?);
    }
    for go in module.go_deps_files().map_err(hub)? {
        let manifest = path(go.go_mod)?;
        let lock = beside(&manifest, lock_of("go")?);
        sets.push(hub_set("go", Ecosystem::Go, vec![manifest], vec![lock])?);
    }
    for tag in module.ruby_locks().map_err(hub)? {
        let lock = path(tag.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            tag.name,
            Ecosystem::Ruby,
            vec![in_dir(&dir, manifest_of("ruby")?)],
            vec![lock, in_dir(&dir, gemfile_lock()?)],
        )?);
    }
    Ok(())
}

fn cpan_pub_hex_composer_sets(
    module: &dx_module_bazel::ModuleFile,
    read: &dyn Fn(&str) -> Result<String, String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for cpan in module.cpan_installs().map_err(hub)? {
        let lock = path(cpan.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            cpan.name,
            Ecosystem::Cpan,
            vec![in_dir(&dir, manifest_of("cpan")?)],
            vec![in_dir(&dir, cpanfile_snapshot()?), lock],
        )?);
    }
    for pub_lock in module.pub_locks().map_err(hub)? {
        let dir = manifest_dir(slice::from_ref(&path(pub_lock.lock)?));
        sets.push(hub_set(
            pub_lock.name,
            Ecosystem::Pub,
            vec![in_dir(&dir, manifest_of("pub")?)],
            vec![in_dir(&dir, lock_of("pub")?)],
        )?);
    }
    for entry in module.mix_locks().map_err(hub)? {
        let lock = path(entry.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        let mix = in_dir(&dir, manifest_of("hex")?);
        let rebar = in_dir(&dir, REBAR_CONFIG);
        let (manifest, state) = if read(&mix).is_err() && read(&rebar).is_ok() {
            (rebar, REBAR_LOCK)
        } else {
            (mix, mix_lock()?)
        };
        sets.push(hub_set(
            entry.name,
            Ecosystem::Hex,
            vec![manifest],
            vec![in_dir(&dir, state), lock],
        )?);
    }
    for tag in module.composer_locks().map_err(hub)? {
        let lock = path(tag.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            tag.name,
            Ecosystem::Composer,
            vec![in_dir(&dir, manifest_of("composer")?)],
            vec![lock, in_dir(&dir, composer_lock()?)],
        )?);
    }
    Ok(())
}

fn fpm_dub_zig_luarocks_sets(
    module: &dx_module_bazel::ModuleFile,
    read: &dyn Fn(&str) -> Result<String, String>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for fpm in module.fpm_locks().map_err(hub)? {
        let lock = path(fpm.lock)?;
        let manifest = in_dir(&manifest_dir(slice::from_ref(&lock)), manifest_of("fpm")?);
        sets.push(hub_set(
            fpm.name,
            Ecosystem::Fpm,
            vec![manifest],
            vec![lock],
        )?);
    }
    for dub in module.dub_locks().map_err(hub)? {
        let lock = path(dub.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        let dub_manifest = manifest_of("dub")?;
        let manifest = dub_manifests()?
            .map(|file| in_dir(&dir, file))
            .find(|candidate| read(candidate).is_ok())
            .unwrap_or_else(|| in_dir(&dir, dub_manifest));
        sets.push(hub_set(
            dub.name,
            Ecosystem::Dub,
            vec![manifest],
            vec![lock, in_dir(&dir, dub_selections()?)],
        )?);
    }
    for zig in module.zig_locks().map_err(hub)? {
        let lock = path(zig.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            zig.name,
            Ecosystem::Zig,
            vec![in_dir(&dir, manifest_of("zig")?)],
            vec![lock],
        )?);
    }
    for luarocks in module.luarocks_locks().map_err(hub)? {
        let lock = path(luarocks.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            luarocks.name,
            Ecosystem::LuaRocks,
            vec![in_dir(&dir, "*.rockspec")],
            vec![lock],
        )?);
    }
    Ok(())
}

fn opam_cabal_ansible_bicep_sets(
    module: &dx_module_bazel::ModuleFile,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    let list = |dir: &str| {
        files(dir).map_err(|error| DependencySetsError::Read {
            detail: error.to_string(),
            rel: dir.to_owned(),
        })
    };
    for opam in module.opam_packages().map_err(hub)? {
        let lock = path(opam.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        let names = list(&dir)?;
        let ending = |suffix: &str| -> Vec<String> {
            names
                .iter()
                .filter(|name| {
                    name.strip_suffix(suffix)
                        .is_some_and(|stem| !stem.is_empty())
                })
                .map(|name| in_dir(&dir, name))
                .collect()
        };
        let mut locks = ending(".opam.locked");
        locks.push(lock);
        sets.push(hub_set(opam.name, Ecosystem::Opam, ending(".opam"), locks)?);
    }
    for haskell in module.haskell_packages().map_err(hub)? {
        let deps = path(haskell.lock)?;
        let dir = manifest_dir(slice::from_ref(&deps));
        let mut locks = vec![in_dir(&dir, cabal_freeze()?), deps];
        if list(&dir)?.iter().any(|name| name == STACK_LOCK) {
            locks.push(in_dir(&dir, STACK_LOCK));
        }
        sets.push(hub_set(
            haskell.name,
            Ecosystem::Cabal,
            vec![in_dir(&dir, manifest_of("cabal")?)],
            locks,
        )?);
    }
    for ansible in module.ansible_collections().map_err(hub)? {
        let lock = path(ansible.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            ansible.name,
            Ecosystem::Ansible,
            vec![in_dir(&dir, manifest_of("ansible")?)],
            vec![lock],
        )?);
    }
    for bicep in module.bicep_locks().map_err(hub)? {
        let lock = path(bicep.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            bicep.name,
            Ecosystem::Bicep,
            vec![in_dir(&dir, manifest_of("bicep")?)],
            vec![lock],
        )?);
    }
    Ok(())
}

fn julia_swiftpm_nuget_sets(
    module: &dx_module_bazel::ModuleFile,
    sets: &mut Vec<DependencySet>,
) -> Result<(), DependencySetsError> {
    let path = |label: &str| dx_module_bazel::label_path(label).map_err(module_failure);
    let hub = |error: dx_module_bazel::ModuleError| module_failure(error.to_string());
    for julia in module.julia_manifests().map_err(hub)? {
        let dir = manifest_dir(slice::from_ref(&path(julia.lockfile)?));
        sets.push(hub_set(
            julia.name,
            Ecosystem::Julia,
            vec![in_dir(&dir, manifest_of("julia")?)],
            vec![
                in_dir(&dir, julia_manifest()?),
                in_dir(&dir, lock_of("julia")?),
            ],
        )?);
    }
    for swift in module.swiftpm_locks().map_err(hub)? {
        let lock = path(swift.lock)?;
        sets.push(hub_set(
            swift.name,
            Ecosystem::SwiftPm,
            vec![beside(&lock, manifest_of("swiftpm")?)],
            vec![beside(&lock, package_resolved()?), lock],
        )?);
    }
    for nuget in module.nuget_locks().map_err(hub)? {
        let lock = path(nuget.lock)?;
        let dir = manifest_dir(slice::from_ref(&lock));
        sets.push(hub_set(
            nuget.name,
            Ecosystem::Nuget,
            vec![in_dir(&dir, manifest_of("nuget")?)],
            vec![lock, in_dir(&dir, paket_lock()?)],
        )?);
    }
    Ok(())
}

pub(super) fn cargo_manifests(
    cargo_toml: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
    dirs: &dyn Fn(&str) -> Vec<String>,
) -> Vec<String> {
    let dir = manifest_dir(&[cargo_toml.to_owned()]);
    let parsed = read(cargo_toml)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok());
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
        let rels = if member.contains(GLOB_META) {
            glob_dirs(&dir, member, dirs)
                .into_iter()
                .filter(|rel| !excluded.iter().any(|ex| under(rel, ex)))
                .collect()
        } else {
            vec![member.to_owned()]
        };
        for rel in rels {
            let manifest = in_dir(&in_dir(&dir, &rel), Ecosystem::Cargo.manifest_name());
            if !manifests.contains(&manifest) && read(&manifest).is_ok() {
                manifests.push(manifest);
            }
        }
    }
    manifests
}

const GLOB_META: [char; 4] = ['*', '?', '[', '{'];

fn glob_dirs(dir: &str, pattern: &str, dirs: &dyn Fn(&str) -> Vec<String>) -> Vec<String> {
    let Ok(glob) = GlobBuilder::new(pattern).literal_separator(true).build() else {
        return Vec::new();
    };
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
            for name in dirs(&base) {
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
    found
}

fn under(rel: &str, dir: &str) -> bool {
    rel == dir
        || rel
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

pub(super) fn subdirs(workspace: &Path) -> impl Fn(&str) -> Vec<String> + '_ {
    move |rel: &str| {
        let Ok(entries) = fs::read_dir(workspace.join(rel)) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect()
    }
}

fn file_names(workspace: &Path) -> impl Fn(&str) -> io::Result<Vec<String>> + '_ {
    move |rel: &str| {
        let Some(entries) = if_exists(fs::read_dir(workspace.join(rel)))? else {
            return Ok(Vec::new());
        };
        let mut names = Vec::new();
        for result in entries {
            let entry = result?;
            if !entry.path().is_dir() {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort();
        Ok(names)
    }
}

#[inline]
#[must_use]
pub fn unbuilt_cargo_packages(tree: &SourceTree) -> Vec<String> {
    let Ok(Some(registry)) = tree.dependency_sets() else {
        return Vec::new();
    };
    let workspace = tree.root();
    let mut dirs = Vec::new();
    let manifests = registry
        .sets
        .iter()
        .filter(|set| set.ecosystem == Ecosystem::Cargo)
        .flat_map(|set| &set.manifests);
    for manifest in manifests {
        let dir = manifest_dir(slice::from_ref(manifest));
        let built = ["BUILD.bazel", "BUILD"]
            .iter()
            .any(|name| workspace.join(in_dir(&dir, name)).exists());
        if built || dirs.contains(&dir) {
            continue;
        }
        let is_package = fs::read_to_string(workspace.join(manifest))
            .ok()
            .and_then(|text| text.parse::<toml::Table>().ok())
            .is_some_and(|table| table.contains_key("package"));
        if is_package {
            dirs.push(dir);
        }
    }
    dirs
}
