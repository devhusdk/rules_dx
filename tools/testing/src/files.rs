use crate::rootpath::RootPath;
use core::fmt::Write as _;
use dx_os_sys_core::fs::{link_dir, link_file};
use dx_path::without_verbatim;
use std::collections::BTreeMap;
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
use std::io::Result as IoResult;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::PoisonError;

#[derive(Debug)]
pub struct Staged {
    root: PathBuf,
    _scratch: dx_test_scratch::TempDir,
}

impl Staged {
    #[must_use]
    #[track_caller]
    #[inline]
    pub fn copy(files: &[RootPath]) -> Self {
        let (scratch, root) = canonical_tempdir("staged");
        for file in files {
            let _path = write_at(&root, file.as_str(), read_bytes(&file.resolve()));
        }
        Self {
            root,
            _scratch: scratch,
        }
    }

    #[must_use]
    #[inline]
    pub fn path(&self, file: &RootPath) -> String {
        let path: PathBuf = self.root.join(file.as_str()).components().collect();
        path_text(&path)
    }
}

#[must_use]
pub fn canonical_tempdir(prefix: &str) -> (dx_test_scratch::TempDir, PathBuf) {
    let dir = dx_test_scratch::tempdir(prefix);
    let canonical = fs::canonicalize(dir.path()).expect("canonicalize");
    let root = without_verbatim(&canonical);
    (dir, root)
}

fn collect_test_logs(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_test_logs(&path, found);
        } else if path.file_name().is_some_and(|name| name == "test.log") {
            found.push(path);
        }
    }
}

#[track_caller]
#[inline]
pub fn copy_executable(from: &Path, to: &Path) {
    #[cfg(unix)]
    {
        use crate::process::CommandExt as _;
        use std::process::Command;
        let status = Command::new("/bin/cp")
            .arg(from)
            .arg(to)
            .run_status()
            .expect("spawn cp");
        assert!(status.success(), "cp {}: {status}", from.display());
    }
    #[cfg(not(unix))]
    let _unused = fs::copy(from, to).expect("copy executable");
}

#[must_use]
#[inline]
pub fn copy_test_logs(testlogs: &Path, dest: &Path) -> String {
    let mut found = Vec::new();
    collect_test_logs(testlogs, &mut found);
    found.sort();
    let mut text = String::new();
    for path in found {
        let Ok(rel) = path.strip_prefix(testlogs) else {
            continue;
        };
        let Ok(content) = fs::read(&path) else {
            continue;
        };
        let target = dest.join(rel);
        if let Some(parent) = target.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            drop(writeln!(
                std::io::stderr(),
                "cannot create {}: {err}",
                parent.display()
            ));
        }
        dx_atomic_fs::write_hint(&target, &content);
        let lossy = String::from_utf8_lossy(&content);
        let head: Vec<&str> = lossy.lines().take(40).collect();
        write!(
            text,
            "\nconsumer test log {}:\n{}",
            rel.display(),
            head.join("\n")
        )
        .unwrap_or_default();
    }
    text
}

#[track_caller]
pub fn cached_tree(key: &'static str, build: impl FnOnce(&Path)) -> &'static Path {
    static TREES: Mutex<BTreeMap<&'static str, &'static dx_test_scratch::TempDir>> =
        Mutex::new(BTreeMap::new());
    let mut trees = TREES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(tree) = trees.get(key) {
        return tree.path();
    }
    let scratch = dx_test_scratch::tempdir(key);
    build(scratch.path());
    let tree: &'static dx_test_scratch::TempDir = Box::leak(Box::new(scratch));
    let _prior = trees.insert(key, tree);
    tree.path()
}

#[track_caller]
#[inline]
pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap_or_else(|error| panic!("create {}: {error}", to.display()));
    for entry in
        fs::read_dir(from).unwrap_or_else(|error| panic!("read {}: {error}", from.display()))
    {
        let entry = entry.unwrap_or_else(|error| panic!("entry of {}: {error}", from.display()));
        let source = entry.path();
        let target = to.join(entry.file_name());
        let kind = entry
            .file_type()
            .unwrap_or_else(|error| panic!("type of {}: {error}", source.display()));
        if kind.is_symlink() {
            let destination = fs::read_link(&source)
                .unwrap_or_else(|error| panic!("readlink {}: {error}", source.display()));
            symlink(&destination, &target, &source);
        } else if kind.is_dir() {
            copy_tree(&source, &target);
        } else {
            let _unused = fs::copy(&source, &target)
                .unwrap_or_else(|error| panic!("copy {}: {error}", source.display()));
            make_writable(&target);
        }
    }
}

#[cfg(unix)]
#[track_caller]
fn make_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = fs::metadata(path)
        .unwrap_or_else(|error| panic!("stat {}: {error}", path.display()))
        .permissions()
        .mode();
    fs::set_permissions(path, Permissions::from_mode(mode | 0o200))
        .unwrap_or_else(|error| panic!("chmod {}: {error}", path.display()));
}

#[cfg(not(unix))]
#[track_caller]
fn make_writable(path: &Path) {
    dx_tool_sys::fs::make_writable(path);
    let readonly = fs::metadata(path)
        .unwrap_or_else(|error| panic!("stat {}: {error}", path.display()))
        .permissions()
        .readonly();
    assert!(!readonly, "cannot make {} writable", path.display());
}

#[track_caller]
#[inline]
pub fn empty_git_repo(dir: &Path) {
    let git = dir.join(".git");
    for sub in ["objects", "refs"] {
        fs::create_dir_all(git.join(sub)).expect("git dir");
    }
    fs::write(git.join("HEAD"), "ref: refs/heads/main\n").expect("git HEAD");
}

#[cfg(unix)]
#[track_caller]
#[inline]
pub fn executable_script(path: &Path, body: &str) {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| panic!("mkdir {}: {error}", parent.display()));
    }
    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(
            "{ while IFS= read -r l; do printf '%s\\n' \"$l\"; done; printf '%s' \"$l\"; } > \"$1\"",
        )
        .arg("sh")
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn sh");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(body.as_bytes())
        .expect("write script body");
    let status = child.wait().expect("wait sh");
    assert!(status.success(), "write {}: {status}", path.display());
    dx_os_sys_core::fs::set_executable(path).expect("chmod script");
}

#[cfg(not(unix))]
#[track_caller]
pub fn executable_script(path: &Path, body: &str) {
    write(path, body);
}

#[must_use]
#[inline]
pub fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(windows)]
#[must_use]
#[track_caller]
#[inline]
pub fn pinned_dir(paths: &[PathBuf]) -> (Option<dx_test_scratch::TempDir>, PathBuf) {
    let scratch = dx_test_scratch::tempdir("pinned");
    for path in paths {
        let name = path.file_name().expect("pinned file name");
        let _bytes = fs::copy(path, scratch.path().join(name))
            .unwrap_or_else(|error| panic!("copy {}: {error}", path.display()));
    }
    let dir = scratch.path().to_path_buf();
    (Some(scratch), dir)
}

#[cfg(not(windows))]
#[must_use]
#[track_caller]
#[inline]
pub fn pinned_dir(paths: &[PathBuf]) -> (Option<dx_test_scratch::TempDir>, PathBuf) {
    let dir = paths
        .first()
        .and_then(|path| path.parent())
        .expect("pinned files have a directory")
        .to_path_buf();
    (None, dir)
}

#[must_use]
#[track_caller]
#[inline]
pub fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

#[must_use]
#[track_caller]
#[inline]
pub fn read_bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

#[inline]
pub fn read_json(path: &Path) -> Result<serde_json::Value, String> {
    dx_atomic_fs::json::read_json(path).map_err(|err| err.to_string())
}

pub(super) fn read_lines(path: &Path) -> IoResult<Vec<String>> {
    let bytes = fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(text.split('\n').map(str::to_owned).collect())
}

#[cfg(unix)]
#[track_caller]
#[inline]
pub fn shell_script(path: &Path, body: &str) {
    executable_script(path, &format!("#!/bin/sh\n{body}"));
}

#[track_caller]
fn symlink(destination: &Path, link: &Path, source: &Path) {
    let made = if source.is_dir() {
        link_dir(destination, link)
    } else if cfg!(windows) {
        link_file(source, link)
    } else {
        link_file(destination, link)
    };
    made.unwrap_or_else(|error| panic!("link {}: {error}", source.display()));
}

#[track_caller]
#[inline]
pub fn shadow_tree(from: &Path, to: &Path, rel: &Path, text: &str) {
    let mut components = rel.components();
    let first = components
        .next()
        .unwrap_or_else(|| panic!("shadow_tree: empty path"));
    let rest = components.as_path();
    fs::create_dir_all(to).unwrap_or_else(|error| panic!("create {}: {error}", to.display()));
    for entry in
        fs::read_dir(from).unwrap_or_else(|error| panic!("read {}: {error}", from.display()))
    {
        let name = entry
            .unwrap_or_else(|error| panic!("entry of {}: {error}", from.display()))
            .file_name();
        let skipped = name.to_string_lossy().starts_with("bazel-") || name == ".git";
        if name != first.as_os_str() && !skipped {
            let source = from.join(&name);
            symlink(&source, &to.join(&name), &source);
        }
    }
    if rest.as_os_str().is_empty() {
        write(&to.join(first), text);
    } else {
        shadow_tree(&from.join(first), &to.join(first), rest, text);
    }
}

#[track_caller]
#[inline]
pub fn write(path: &Path, contents: impl AsRef<[u8]>) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| panic!("mkdir {}: {error}", parent.display()));
    }
    fs::write(path, contents).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

#[must_use]
#[track_caller]
#[inline]
pub fn write_at(root: &Path, rel: &str, contents: impl AsRef<[u8]>) -> PathBuf {
    let path: PathBuf = root.join(rel).components().collect();
    write(&path, contents);
    path
}

#[inline]
pub fn write_json(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    dx_atomic_fs::json::write_json(path, value).map_err(|err| err.to_string())
}
