use std::fs::{self, DirEntry};
use std::io::{Error, ErrorKind};
use std::path::Path;

const PREFIX: &str = "command-";

const SUFFIX: &str = ".profile.gz";

#[inline]
pub fn collect_nested_profiles(workspace: &Path, profiles: &Path) -> Result<(), Vec<String>> {
    let outputs = workspace.join("bazel-out");
    let kept = profiles.join("nested");
    let mut problems = Vec::new();
    for config in entries(&outputs, true, &mut problems) {
        if is_dir(&config, &mut problems) {
            let testlogs = config.path().join("testlogs");
            for entry in entries(&testlogs, true, &mut problems) {
                collect(&entry, &outputs, &kept, &mut problems);
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

fn entries(dir: &Path, may_be_absent: bool, problems: &mut Vec<String>) -> Vec<DirEntry> {
    let mut found = Vec::new();
    match fs::read_dir(dir) {
        Ok(listed) => {
            for entry in listed {
                match entry {
                    Ok(file) => found.push(file),
                    Err(error) => problems.push(unreadable(dir, &error)),
                }
            }
        }
        Err(error) if may_be_absent && error.kind() == ErrorKind::NotFound => {}
        Err(error) => problems.push(unreadable(dir, &error)),
    }
    found
}

fn unreadable(path: &Path, error: &Error) -> String {
    format!("cannot read {}: {error}", path.display())
}

fn is_dir(entry: &DirEntry, problems: &mut Vec<String>) -> bool {
    match entry.file_type() {
        Ok(kind) => kind.is_dir(),
        Err(error) => {
            problems.push(unreadable(&entry.path(), &error));
            false
        }
    }
}

fn collect(entry: &DirEntry, outputs: &Path, kept: &Path, problems: &mut Vec<String>) {
    if !is_dir(entry, problems) {
        return;
    }
    let holds_outputs = entry.file_name() == "test.outputs";
    for inner in entries(&entry.path(), false, problems) {
        if !holds_outputs {
            collect(&inner, outputs, kept, problems);
        } else if is_profile(&inner) {
            let path = inner.path();
            let saved = kept.join(path.strip_prefix(outputs).unwrap_or(&path));
            if let Err(error) = copy(&path, &saved) {
                problems.push(format!("cannot copy {}: {error}", path.display()));
            }
        }
    }
}

fn is_profile(entry: &DirEntry) -> bool {
    entry
        .file_name()
        .to_str()
        .is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(SUFFIX))
}

fn copy(from: &Path, to: &Path) -> Result<(), Error> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(from, to).map(drop)
}
