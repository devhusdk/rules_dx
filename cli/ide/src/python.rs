use dx_atomic_fs::path_io::if_exists;
use dx_error::DxError;
use std::path::{Path, PathBuf};

use crate::{Ctx, Plugin, link};
use std::fs;

const SITE_PACKAGES: &str = "site-packages";
const OUTPUT_GROUP: &str = "install_dir";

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
    let labels = locked_labels(&ctx.workspace.join(lock_name()))?;
    let target = ctx.dir.join(SITE_PACKAGES);
    dx_atomic_fs::discard_dir(&target);
    fs::create_dir_all(&target).map_err(|error| {
        DxError::from_io(format!("creating {}: {error}", target.display()), &error)
    })?;
    if labels.is_empty() {
        return Ok(());
    }
    let installs = ctx
        .runner
        .build_group(&labels, OUTPUT_GROUP)
        .map_err(|error| DxError::infra(format!("building the locked Python packages: {error}")))?;
    for install in installs {
        for site in site_packages_dirs(&install) {
            link_entries(&site, &target)
                .map_err(|error| DxError::infra(format!("linking {}: {error}", site.display())))?;
        }
    }
    Ok(())
}

fn locked_labels(lock: &Path) -> Result<Vec<String>, DxError> {
    let text = if_exists(fs::read_to_string(lock))
        .map_err(|error| DxError::from_io(format!("reading {}: {error}", lock.display()), &error))?
        .unwrap_or_default();
    let mut names = Vec::new();
    let mut name: Option<String> = None;
    for line in text.lines().chain(["[[package]]"]) {
        if line == "[[package]]" {
            names.extend(name.take());
        } else if let Some(value) = line.strip_prefix("name = \"") {
            name = value.strip_suffix('"').map(normalize);
        } else if let Some(source) = line.strip_prefix("source = {") {
            let kind = source.trim_start();
            if ["editable", "virtual", "directory"].iter().any(|key| {
                kind.strip_prefix(key)
                    .is_some_and(|rest| rest.trim_start().starts_with('='))
            }) {
                name = None;
            }
        }
    }
    names.sort();
    names.dedup();
    let hub = hub_name();
    Ok(names
        .into_iter()
        .map(|package| format!("@{hub}//{package}"))
        .collect())
}

fn normalize(name: &str) -> String {
    dx_ecosystems::pep503_name(name).replace('-', "_")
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
    fn locked_labels_skip_the_workspace_projects() {
        let scratch = dx_test_scratch::tempdir("dx-ide-lock-");
        let lock = scratch.path().join(lock_name());
        fs::write(
            &lock,
            "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"Typing-Extensions\"\nversion = \"4\"\nsource = { registry = \"https://pypi.org/simple\" }\n\n[[package]]\nname = \"requests\"\nversion = \"2\"\nsource = { registry = \"https://mirror.example/pypi-virtual/simple\" }\n\n[[package]]\nname = \"lib\"\nversion = \"0.1\"\nsource = { virtual = \"libs/lib\" }\n",
        )
        .expect("lock");
        let hub = hub_name();
        assert_eq!(
            locked_labels(&lock).expect("labels"),
            [
                format!("@{hub}//requests"),
                format!("@{hub}//typing_extensions")
            ]
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_lock_it_cannot_read_is_an_error_and_an_absent_one_is_not() {
        let scratch = dx_test_scratch::tempdir("dx-ide-lock-");
        let lock = scratch.path().join(lock_name());
        assert_eq!(locked_labels(&lock).expect("absent"), Vec::<String>::new());
        fs::write(&lock, b"[[package]]\nname = \"\xff\"\n").expect("lock");
        let message = locked_labels(&lock).unwrap_err().message().to_owned();
        assert!(message.contains(lock_name()), "{message}");
        scratch.close().expect("cleanup");
    }
}
