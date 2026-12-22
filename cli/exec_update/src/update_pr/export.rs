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

fn write_record(dir: &Path, branch: &str, record: &serde_json::Value) -> Result<PathBuf, DxError> {
    let folder = dir.join(branch);
    let file = folder.join("update.json");
    fs::create_dir_all(&folder)
        .and_then(|()| dx_atomic_fs::write_scratch(&file, record.to_string().as_bytes()))
        .map_err(|error| DxError::from_io(format!("cannot write {}", file.display()), &error))?;
    Ok(folder)
}

pub(super) fn close(dir: &Path, branch: &str, comment: &str) -> Result<String, DxError> {
    write_record(dir, branch, &serde_json::json!({ "close": comment }))
        .map(|folder| format!("exported to {}", folder.display()))
}

pub(super) fn update(
    dir: &Path,
    git: &Git<'_>,
    (branch, sha): (&str, &str),
    record: &serde_json::Value,
) -> Result<String, DxError> {
    let folder = write_record(dir, branch, record)?;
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
    Ok(format!("exported to {}", folder.display()))
}
