use super::pull_request::Git;
use dx_error::DxError;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

pub(super) fn directory(root: &Path, dir: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(dir);
    if path.is_relative() || path.starts_with(root) {
        return Err(format!(
            "--export={dir} is not an absolute path outside the workspace"
        ));
    }
    Ok(path)
}

fn create_folder(dir: &Path, branch: &str) -> Result<PathBuf, DxError> {
    let folder = dir.join(branch);
    fs::create_dir_all(&folder)
        .map_err(|error| DxError::from_io(format!("cannot create {}", folder.display()), &error))?;
    Ok(folder)
}

fn write_record(folder: &Path, record: &serde_json::Value) -> Result<String, DxError> {
    let file = folder.join("update.json");
    dx_atomic_fs::write_scratch(&file, record.to_string().as_bytes())
        .map_err(|error| DxError::from_io(format!("cannot write {}", file.display()), &error))?;
    Ok(format!("exported to {}", folder.display()))
}

pub(super) fn close(dir: &Path, branch: &str, comment: &str) -> Result<String, DxError> {
    let folder = create_folder(dir, branch)?;
    write_record(&folder, &serde_json::json!({ "close": comment }))
}

pub(super) fn update(
    dir: &Path,
    git: &Git<'_>,
    (branch, sha): (&str, &str),
    record: &serde_json::Value,
) -> Result<String, DxError> {
    let folder = create_folder(dir, branch)?;
    let output = format!("--output={}", folder.join("changes.patch").display());
    let _written = git(&[
        "diff-tree",
        "-p",
        "--binary",
        "--full-index",
        "--no-renames",
        &output,
        sha,
        "HEAD",
    ])?;
    write_record(&folder, record)
}
