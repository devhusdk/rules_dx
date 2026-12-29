use alloc::collections::{BTreeMap, BTreeSet};
use dx_atomic_fs::commit::{TreeSwap, publish_tree_swap};
use dx_atomic_fs::path_io::if_exists;
use dx_error::{DxError, Location};
use dx_lockfiles::uv;
use dx_module_bazel::{ExtensionImports, label_path, workspace_module_files};
use std::path::{Path, PathBuf};

use crate::link::link_exact;
use crate::{Ctx, Needs, Plugin, link};
use core::iter;
use std::ffi::OsString;
use std::{fs, io};

const SITE_PACKAGES: &str = "site-packages";
const INSTALL_DIRS: &str = "install_dirs";
const GROUPS: &str = "groups.json";

type Groups = BTreeMap<String, Vec<PathBuf>>;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Hub {
    pub(crate) lock: String,
    pub(crate) name: String,
}

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "python",
    needs: Needs::Languages(&["python"]),
    commands: &[("python", "python_tool")],
    targets: &[],
    outputs: &["python", SITE_PACKAGES],
    write,
};

fn hub_name() -> &'static str {
    dx_families::hub("uv").map_or_else(Default::default, |hub| hub.hub.as_str())
}

pub(crate) fn lock_name() -> &'static str {
    dx_families::hub("uv")
        .and_then(|hub| hub.lock.as_deref())
        .unwrap_or_default()
}

pub(crate) fn root_hub() -> Hub {
    Hub {
        lock: lock_name().to_owned(),
        name: hub_name().to_owned(),
    }
}

pub(crate) fn folder_hubs(workspace: &Path) -> Result<BTreeSet<Hub>, DxError> {
    let files = workspace_module_files(workspace)?;
    let imports = ExtensionImports::of(&files);
    let prefix = format!("{}_", hub_name());
    let mut hubs = BTreeSet::new();
    for file in &files {
        let projects = file
            .uv_projects()
            .map_err(|error| DxError::failure(error.to_string()))?;
        for project in projects {
            let Ok(lock) = label_path(project.lock) else {
                continue;
            };
            hubs.extend(
                imports
                    .of_tag(file, project.line)
                    .iter()
                    .filter(|import| {
                        import.repo == project.hub_name && import.alias.starts_with(&prefix)
                    })
                    .map(|import| Hub {
                        lock: lock.clone(),
                        name: import.alias.clone(),
                    }),
            );
        }
    }
    Ok(hubs)
}

fn write(ctx: &Ctx<'_>) -> Result<(), DxError> {
    let interpreter = ctx
        .outputs
        .iter()
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("python"))
        })
        .ok_or_else(|| DxError::failure("the Python interpreter was not built"))?;
    link(ctx.dir, "python", interpreter).map_err(|error| {
        DxError::from_io(format!("linking the Python interpreter: {error}"), &error)
    })?;
    write_site_packages(ctx)
}

fn write_site_packages(ctx: &Ctx<'_>) -> Result<(), DxError> {
    let record = ctx.dir.join(GROUPS);
    let mut linked = read_groups(&record);
    let mut groups = Groups::new();
    let mut failed = Vec::new();
    let mut targets = BTreeSet::new();
    for hub in iter::once(root_hub()).chain(folder_hubs(ctx.workspace)?) {
        if locks_packages(ctx.workspace, &hub.lock)? {
            let _new = targets.insert(format!("@{}//:{INSTALL_DIRS}", hub.name));
        }
    }
    if !targets.is_empty() {
        let targets: Vec<_> = targets.into_iter().collect();
        let expression = format!("labels(srcs, {})", targets.join(" + "));
        let labels = ctx.runner.query(&expression).map_err(|error| {
            DxError::infra(format!("listing the Python dependency groups: {error}"))
        })?;
        for label in labels {
            match ctx.runner.build_label(&label) {
                Ok(installs) => drop(groups.insert(label, installs)),
                Err(error) => {
                    failed.push(format!("{label}: {error}"));
                    if let Some(installs) = linked.remove(&label) {
                        drop(groups.insert(label, installs));
                    }
                }
            }
        }
    }
    let target = ctx.dir.join(SITE_PACKAGES);
    publish(&groups, &target)
        .and_then(|()| {
            let text = serde_json::to_string_pretty(&groups)?;
            dx_atomic_fs::write_dx_file(&record, text.as_bytes())
        })
        .map_err(|error| {
            DxError::from_io(
                format!("linking packages into {}: {error}", target.display()),
                &error,
            )
        })?;
    if failed.is_empty() {
        return Ok(());
    }
    Err(DxError::infra(format!(
        "building the locked Python packages: {}",
        failed.join("; ")
    )))
}

fn read_groups(record: &Path) -> Groups {
    fs::read(record)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn publish(groups: &Groups, target: &Path) -> io::Result<()> {
    let mut sites = Vec::new();
    for install in groups.values().flatten() {
        sites.extend(site_packages_dirs(install)?);
    }
    let stage = target.with_extension("new");
    clear_dir(&stage)?;
    merge(&sites, &stage)?;
    publish_tree_swap(&TreeSwap {
        current: target.to_path_buf(),
        retired: target.with_extension("old"),
        stage,
    })
    .map_err(io::Error::other)
}

fn clear_dir(dir: &Path) -> io::Result<()> {
    if_exists(fs::remove_dir_all(dir)).map(drop)
}

fn locks_packages(workspace: &Path, name: &str) -> Result<bool, DxError> {
    let lock = workspace.join(name);
    let text = if_exists(fs::read_to_string(&lock))
        .map_err(|error| DxError::from_io(format!("reading {}: {error}", lock.display()), &error))?
        .unwrap_or_default();
    let failed = |detail: String, line| {
        DxError::failure(format!("{}: {detail}", lock.display()))
            .with_location(Some(Location::new(name).with_line(line)))
    };
    if text.is_empty() {
        return Ok(false);
    }
    Ok(uv::lock(&text)
        .map_err(|error| failed(error.to_string(), error.line()))?
        .packages
        .iter()
        .any(|package| package.source.source_tree().is_none()))
}

fn site_packages_dirs(install: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for lib in if_exists(fs::read_dir(install.join("lib")))?
        .into_iter()
        .flatten()
    {
        let site = lib?.path().join("site-packages");
        if site.is_dir() {
            found.push(site);
        }
    }
    Ok(found)
}

fn merge(sources: &[PathBuf], target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    let mut portions: BTreeMap<OsString, Vec<PathBuf>> = BTreeMap::new();
    for source in sources {
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let paths = portions.entry(entry.file_name()).or_default();
            if !paths.contains(&entry.path()) {
                paths.push(entry.path());
            }
        }
    }
    for (name, paths) in portions {
        let mut regular = None;
        for path in &paths {
            if regular.is_none() && !is_namespace(path)? {
                regular = Some(path);
            }
        }
        match (regular, paths.as_slice()) {
            (Some(path), _) | (None, [path]) => link_exact(target, &name, path)?,
            (None, _) => merge(&paths, &target.join(&name))?,
        }
    }
    Ok(())
}

// Why: Python takes the first package with an `__init__.py` whole, and joins the directories of a name only when
// none has one. The `__init__.py` of a pkgutil or pkg_resources namespace asks for the same join.
fn is_namespace(path: &Path) -> io::Result<bool> {
    if !path.is_dir() {
        return Ok(false);
    }
    Ok(
        if_exists(fs::read(path.join("__init__.py")))?.is_none_or(|bytes| {
            let text = String::from_utf8_lossy(&bytes);
            text.contains("extend_path(") || text.contains("declare_namespace(")
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_of_only_workspace_projects_has_no_packages_to_link() {
        let scratch = dx_test_scratch::tempdir("dx-ide-lock-");
        let lock = scratch.path().join(lock_name());
        let projects = "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"lib\"\nversion = \"0.1\"\nsource = { virtual = \"libs/lib\" }\n";
        fs::write(&lock, projects).expect("lock");
        assert!(!locks_packages(scratch.path(), lock_name()).expect("projects"));
        fs::write(
            &lock,
            format!("{projects}\n[[package]]\nname = \"requests\"\nversion = \"2\"\nsource = {{ registry = \"https://mirror.example/pypi-virtual/simple\" }}\n"),
        )
        .expect("lock");
        assert!(locks_packages(scratch.path(), lock_name()).expect("requests"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_lock_it_cannot_read_is_an_error_and_an_absent_one_is_not() {
        let scratch = dx_test_scratch::tempdir("dx-ide-lock-");
        let lock = scratch.path().join(lock_name());
        assert!(!locks_packages(scratch.path(), lock_name()).expect("absent"));
        fs::write(&lock, b"[[package]]\nname = \"\xff\"\n").expect("lock");
        let message = locks_packages(scratch.path(), lock_name())
            .unwrap_err()
            .message()
            .to_owned();
        assert!(message.contains(lock_name()), "{message}");
        fs::write(&lock, "version = 1\n[[package]]\nname = \"a\"\n").expect("lock");
        let broken = locks_packages(scratch.path(), lock_name()).unwrap_err();
        assert!(broken.message().contains(lock_name()), "{broken:?}");
        assert_eq!(
            broken.location().map(|place| (place.file(), place.line())),
            Some((lock_name(), Some(2)))
        );
        scratch.close().expect("cleanup");
    }
}
