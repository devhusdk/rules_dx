use dx_output::TestOutcome;
use std::io::ErrorKind;
use std::path::Path;

const PYTHON_OPENER: &str = "FileNotFoundError: [Errno 2] No such file or directory: '";
const NODE_OPENER: &str = "ENOENT: no such file or directory, ";

pub(crate) fn missing_data(
    workspace: &Path,
    reported: &[TestOutcome],
) -> Result<Option<String>, String> {
    for outcome in reported.iter().filter(|outcome| !outcome.superseded) {
        let Some((package, _)) = outcome
            .target
            .trim_start_matches('@')
            .strip_prefix("//")
            .and_then(|label| label.split_once(':'))
        else {
            continue;
        };
        let Some(log) = outcome.log_tail.as_deref() else {
            continue;
        };
        for path in log.lines().filter_map(opened) {
            for file in candidates(workspace, package, &path) {
                if is_file(workspace, &file)? {
                    return Ok(Some(next(workspace, package, &outcome.target, &file)?));
                }
            }
        }
    }
    Ok(None)
}

fn opened(line: &str) -> Option<String> {
    let rest = match line.split_once(PYTHON_OPENER) {
        Some((_, rest)) => rest,
        None => line.split_once(NODE_OPENER)?.1.split_once('\'')?.1,
    };
    let path = rest.split_once('\'')?.0;
    Some(path.replace("\\\\", "/").replace('\\', "/"))
}

fn candidates(workspace: &Path, package: &str, path: &str) -> Vec<String> {
    if let Some((_, inside)) = path.rsplit_once(".runfiles/_main/") {
        return vec![inside.to_owned()];
    }
    if let Some((_, inside)) = path.rsplit_once("/execroot/_main/") {
        return vec![inside.to_owned()];
    }
    let root = workspace.to_string_lossy().replace('\\', "/");
    if let Some(inside) = path.strip_prefix(&format!("{root}/")) {
        return vec![inside.to_owned()];
    }
    if path.starts_with('/') || path.contains(':') {
        return Vec::new();
    }
    let relative = path.trim_start_matches("./");
    let mut found = vec![relative.to_owned()];
    if !package.is_empty() {
        found.push(format!("{package}/{relative}"));
    }
    found
}

fn is_file(workspace: &Path, file: &str) -> Result<bool, String> {
    if file.split('/').any(|part| part == "..") || file.starts_with("bazel-") {
        return Ok(false);
    }
    match std::fs::metadata(workspace.join(file)) {
        Ok(found) => Ok(found.is_file()),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(false)
        }
        Err(error) => Err(format!("could not read {file}: {error}")),
    }
}

fn package_of<'file>(
    workspace: &Path,
    file: &'file str,
) -> Result<(&'file str, &'file str), String> {
    for (at, _) in file.rmatch_indices('/') {
        let (folder, name) = file.split_at(at);
        for build in ["BUILD.bazel", "BUILD"] {
            if is_file(workspace, &format!("{folder}/{build}"))? {
                return Ok((folder, name.trim_start_matches('/')));
            }
        }
    }
    Ok(("", file))
}

fn next(workspace: &Path, package: &str, target: &str, file: &str) -> Result<String, String> {
    let (owner, name) = package_of(workspace, file)?;
    let entry = if owner == package {
        format!("add `data = [\"{name}\"]` to {target}")
    } else {
        format!(
            "add `data = [\"//{owner}:{name}\"]` to {target}, and list the file in `exports_files` in the BUILD file of `//{owner}`"
        )
    };
    Ok(format!(
        "fix the failed tests listed above and run the command again. A test could not open `{file}`, which is in the repository, and a test sees only the files its target declares: {entry}."
    ))
}
