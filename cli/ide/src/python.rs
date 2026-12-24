use dx_atomic_fs::path_io::if_exists;
use dx_error::{DxError, Location};
use dx_lockfiles::uv;
use std::path::{Path, PathBuf};

use crate::{Ctx, Plugin, link};
use std::fs;

const SITE_PACKAGES: &str = "site-packages";
const INSTALL_DIRS: &str = "install_dirs";

pub(crate) const PLUGIN: Plugin = Plugin {
    name: "python",
    extensions: &["py"],
    commands: &[("python", "python_tool")],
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
    let locked = locks_packages(&ctx.workspace.join(lock_name()))?;
    let target = ctx.dir.join(SITE_PACKAGES);
    dx_atomic_fs::discard_dir(&target);
    fs::create_dir_all(&target).map_err(|error| {
        DxError::from_io(format!("creating {}: {error}", target.display()), &error)
    })?;
    if !locked {
        return Ok(());
    }
    let installs = ctx
        .runner
        .build_label(&format!("@{}//:{INSTALL_DIRS}", hub_name()))
        .map_err(|error| DxError::infra(format!("building the locked Python packages: {error}")))?;
    for install in installs {
        for site in site_packages_dirs(&install) {
            link_entries(&site, &target)
                .map_err(|error| DxError::infra(format!("linking {}: {error}", site.display())))?;
        }
    }
    Ok(())
}

fn locks_packages(lock: &Path) -> Result<bool, DxError> {
    let text = if_exists(fs::read_to_string(lock))
        .map_err(|error| DxError::from_io(format!("reading {}: {error}", lock.display()), &error))?
        .unwrap_or_default();
    let failed = |detail: String, line| {
        DxError::failure(format!("{}: {detail}", lock.display()))
            .with_location(Some(Location::new(lock_name()).with_line(line)))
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

fn site_packages_dirs(install: &Path) -> Vec<PathBuf> {
    let Ok(libs) = fs::read_dir(install.join("lib")) else {
        return Vec::new();
    };
    libs.flatten()
        .map(|entry| entry.path().join("site-packages"))
        .filter(|path| path.is_dir())
        .collect()
}

fn link_entries(site: &Path, target: &Path) -> Result<(), DxError> {
    let entries =
        fs::read_dir(site).map_err(|error| DxError::from_io(error.to_string(), &error))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if target.join(&name).symlink_metadata().is_ok() {
            continue;
        }
        link(target, &name, &entry.path())
            .map_err(|error| DxError::from_io(error.to_string(), &error))?;
    }
    Ok(())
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
        assert!(!locks_packages(&lock).expect("projects"));
        fs::write(
            &lock,
            format!("{projects}\n[[package]]\nname = \"requests\"\nversion = \"2\"\nsource = {{ registry = \"https://mirror.example/pypi-virtual/simple\" }}\n"),
        )
        .expect("lock");
        assert!(locks_packages(&lock).expect("requests"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_lock_it_cannot_read_is_an_error_and_an_absent_one_is_not() {
        let scratch = dx_test_scratch::tempdir("dx-ide-lock-");
        let lock = scratch.path().join(lock_name());
        assert!(!locks_packages(&lock).expect("absent"));
        fs::write(&lock, b"[[package]]\nname = \"\xff\"\n").expect("lock");
        let message = locks_packages(&lock).unwrap_err().message().to_owned();
        assert!(message.contains(lock_name()), "{message}");
        fs::write(&lock, "version = 1\n[[package]]\nname = \"a\"\n").expect("lock");
        let broken = locks_packages(&lock).unwrap_err();
        assert!(broken.message().contains(lock_name()), "{broken:?}");
        assert_eq!(
            broken.location().map(|place| (place.file(), place.line())),
            Some((lock_name(), Some(2)))
        );
        scratch.close().expect("cleanup");
    }
}
