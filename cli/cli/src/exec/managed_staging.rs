use dx_atomic_fs::lease::{GenerationUse, SharedLease};
use dx_setup::{ENVIRONMENTS_DIR_NAME, GENERATED_DIR_NAME};
use std::io;
use std::path::{Path, PathBuf};
use dx_path::state;
use std::fs;
use std::time::Duration;

fn generation_use(dir_name: &str) -> Result<GenerationUse, dx_error::DxError> {
    if dir_name == ENVIRONMENTS_DIR_NAME {
        Ok(GenerationUse::Environment)
    } else if dir_name == GENERATED_DIR_NAME {
        Ok(GenerationUse::Generated)
    } else {
        Err(dx_error::DxError::failure(format!(
            "{dir_name} is not a managed directory; expected {ENVIRONMENTS_DIR_NAME} or {GENERATED_DIR_NAME}"
        )))
    }
}

pub(in crate) fn ensure_generation_dir(
    workspace: &Path,
    dir_name: &str,
    hex: &str,
) -> Result<(PathBuf, SharedLease), dx_error::DxError> {
    if !workspace.is_dir() {
        return Err(dx_error::DxError::failure(format!(
            "workspace root {} is not a directory",
            workspace.display()
        )));
    }
    let lease = dx_atomic_fs::lease::acquire_shared(
        &state::local_dir(workspace),
        generation_use(dir_name)?,
        hex,
        Duration::from_secs(10),
    )
    .map_err(|error| {
        dx_error::DxError::failure(format!("cannot lease generation {hex}: {error}"))
    })?;
    let dir = state::local_dir(workspace)
        .join(dir_name)
        .join(hex);
    match fs::symlink_metadata(&dir) {
        Ok(meta) => {
            if !meta.file_type().is_dir() || meta.file_type().is_symlink() {
                return Err(dx_error::DxError::failure(format!(
                    "{} is not a managed generation directory; refusing to adopt foreign state",
                    dir.display()
                )));
            }
        }
        Err(_) => {
            fs::create_dir_all(&dir).map_err(|err| {
                dx_error::DxError::failure(format!("cannot create {}: {err}", dir.display()))
            })?;
        }
    }
    Ok((dir, lease))
}

pub(in crate) fn symlink_leaf(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link)
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link)
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;
    use dx_setup::GENERATED_DIR_NAME;
    use dx_path::state;
    use std::fs;

    #[test]
    fn managed_generation_dir_guards_foreign_state() {
        let workspace = temp_dir("managed-gendir-ws");
        let workspace_3 = workspace.path();
        let hex = "ab".repeat(32);
        let (first, _lease) =
            ensure_generation_dir(workspace_3, GENERATED_DIR_NAME, &hex).expect("create");
        assert!(first.is_dir());
        let (second, _held) =
            ensure_generation_dir(workspace_3, GENERATED_DIR_NAME, &hex).expect("reuse");
        assert_eq!(first, second);
        let other = "0".repeat(64);
        fs::write(
            state::local_dir(workspace_3)
                .join(GENERATED_DIR_NAME)
                .join(&other),
            "foreign",
        )
        .expect("foreign file");
        let message = ensure_generation_dir(workspace_3, GENERATED_DIR_NAME, &other)
            .expect_err("refuse")
            .to_string();
        assert!(
            message.contains("not a managed generation directory"),
            "{message}"
        );
        let file_workspace = workspace_3.join("ws-file");
        fs::write(&file_workspace, "not a dir").expect("workspace file");
        let message_2 = ensure_generation_dir(&file_workspace, GENERATED_DIR_NAME, &other)
            .expect_err("workspace file")
            .to_string();
        assert!(message_2.contains("is not a directory"), "{message_2}");
    }

    #[test]
    fn managed_generation_dir_create_failure_surfaces() {
        let workspace = temp_dir("managed-gendir-create-ws");
        let workspace_2 = workspace.path();
        fs::create_dir_all(state::local_dir(workspace_2)).expect("dx dir");
        fs::write(
            state::local_dir(workspace_2).join(GENERATED_DIR_NAME),
            "file",
        )
        .expect("blocker");
        let message = ensure_generation_dir(workspace_2, GENERATED_DIR_NAME, &"1".repeat(64))
            .expect_err("create fails")
            .to_string();
        assert!(message.contains("cannot create"), "{message}");
    }
}
