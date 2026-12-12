use crate::process::CommandExt as _;
use core::fmt::Write as _;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[inline]
pub fn snapshot_diff(
    expected: &Path,
    actual: &Path,
    workspace_rel: Option<&str>,
) -> Result<(), String> {
    let expected_bytes =
        fs::read(expected).map_err(|err| format!("cannot read {}: {err}", expected.display()))?;
    let actual_bytes =
        fs::read(actual).map_err(|err| format!("cannot read {}: {err}", actual.display()))?;
    if expected_bytes == actual_bytes {
        return Ok(());
    }
    if update_expect() {
        if let Some(rel) = workspace_rel
            && let Some(root) = workspace_root()
            && root.is_dir()
        {
            let dest = root.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)
                    .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
            }
            let _unused = fs::copy(actual, &dest)
                .map_err(|err| format!("cannot refresh {}: {err}", dest.display()))?;
            return Ok(());
        }
        let expected_text = expected.to_string_lossy();
        if !expected_text.contains("/runfiles/") && fs::copy(actual, expected).is_ok() {
            return Ok(());
        }
        let label = expected
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("expected");
        if let Some(staged) = stage_update(actual, label) {
            let mut hint = format!(
                "snapshot UPDATE_EXPECT: staged refreshed golden at {}",
                staged.display()
            );
            if let Some(rel) = workspace_rel {
                write!(hint, "; copy it to {rel} in the checkout, then re-run").unwrap_or_default();
            }
            return Err(hint);
        }
        return Err("UPDATE_EXPECT staged refresh failed".to_owned());
    }
    let expected_text = String::from_utf8_lossy(&expected_bytes);
    let actual_text = String::from_utf8_lossy(&actual_bytes);
    let diff = unified_diff(&expected_text, &actual_text);
    Err(format!(
        "snapshot FAIL: {} differs from actual\n{diff}\nre-run with UPDATE_EXPECT=1 to refresh the golden, then review the diff before committing",
        expected.display()
    ))
}

fn stage_update(actual: &Path, label: &str) -> Option<PathBuf> {
    let out_dir = env::var("TEST_UNDECLARED_OUTPUTS_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var("TMPDIR").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    fs::create_dir_all(&out_dir).ok()?;
    let staged = out_dir.join(format!("{label}.expected.update"));
    let _unused = fs::copy(actual, &staged).ok()?;
    Some(staged)
}

fn unified_diff(expected: &str, actual: &str) -> String {
    let old: Vec<&str> = expected.lines().collect();
    let new: Vec<&str> = actual.lines().collect();
    let mut out = vec!["--- expected".to_owned(), "+++ actual".to_owned()];
    let max = old.len().max(new.len());
    for i in 0..max {
        let old_line = old.get(i).copied().unwrap_or("");
        let new_line = new.get(i).copied().unwrap_or("");
        if old_line != new_line {
            if i < old.len() {
                out.push(format!("-{old_line}"));
            }
            if i < new.len() {
                out.push(format!("+{new_line}"));
            }
        }
    }
    out.join("\n")
}

#[must_use]
#[inline]
pub fn update_expect() -> bool {
    env::var("UPDATE_EXPECT").as_deref() == Ok("1")
}

fn workspace_root() -> Option<PathBuf> {
    if let Ok(dir) = env::var("BUILD_WORKSPACE_DIRECTORY")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .run_output()
        .ok()?;
    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if text.is_empty() {
            None
        } else {
            Some(PathBuf::from(text))
        }
    } else {
        None
    }
}
