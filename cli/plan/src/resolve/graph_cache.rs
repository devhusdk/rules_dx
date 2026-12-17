use core::fmt::Write as _;
use core::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use dx_adopt::load_graph;
use dx_path::state::DX_DIR;
use dx_path::state::LOCAL_DIR;
use dx_tree_digest::digest_table;
use dx_tree_digest::stamp_key::{self, Host};
use std::collections::HashMap;
use std::fs;
use std::panic;
use std::sync::{LazyLock, Mutex};
use std::thread;

const FORMAT: &str = "dx-rule-graph-v13";

static DIGESTS: LazyLock<Mutex<HashMap<PathBuf, (String, String)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) struct Walked {
    pub files: Vec<String>,
    pub inputs: Vec<String>,
}

pub(super) fn is_code(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| dx_families::source_extensions().contains(extension))
}

pub(super) fn is_graph_input(name: &str) -> bool {
    matches!(
        name,
        "BUILD"
            | "BUILD.bazel"
            | "MODULE.bazel"
            | "MODULE.bazel.lock"
            | "REPO.bazel"
            | ".bazelignore"
            | ".bazelversion"
    ) || name.as_bytes().ends_with(b".bzl")
        || name.as_bytes().ends_with(b".scl")
        || name.ends_with(".MODULE.bazel")
        || name.ends_with("bazelrc")
}

pub(super) fn is_convenience_link(name: &str, dir: &str) -> bool {
    dir.is_empty() && name.starts_with("bazel-")
}

pub(super) fn stamp_of(path: &Path) -> (String, bool) {
    let Ok(meta) = fs::metadata(path) else {
        return (String::from("?"), false);
    };
    let modified = meta.modified().ok();
    let nanos = modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_nanos());
    let change = dx_os_sys_core::fs::change(path, &meta).ok();
    let racy = modified.is_none_or(load_graph::is_racy) || change.is_none();
    let identity = change.map_or_else(String::new, |found| {
        format!(
            " {} {}.{}",
            found.file_id,
            found.ctime_nanos / 1_000_000_000,
            found.ctime_nanos % 1_000_000_000
        )
    });
    let stamp = format!("{} {nanos}{identity}", meta.len());
    (stamp, racy)
}

fn input_digest(path: &Path) -> Option<String> {
    let (stamp, racy) = stamp_of(path);
    if let Ok(known) = DIGESTS.lock()
        && let Some(entry) = known.get(path)
        && entry.0 == stamp
    {
        return Some(entry.1.clone());
    }
    let digest = dx_digest::sha256_hex(&load_graph::read_cached(path).ok()?);
    if !racy && let Ok(mut known) = DIGESTS.lock() {
        let _unused = known.insert(path.to_path_buf(), (stamp, digest.clone()));
    }
    Some(digest)
}

pub(super) fn par_map<T, R, F>(items: &[T], work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    let workers = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let size = items.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(size)
            .map(|chunk| {
                let each = &work;
                scope.spawn(move || chunk.iter().map(each).collect::<Vec<R>>())
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|payload| panic::resume_unwind(payload))
            })
            .collect()
    })
}

pub(super) fn walk(workspace: &Path) -> Option<Walked> {
    let mut inputs: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    let local = format!("{LOCAL_DIR}/");
    load_graph::walk_workspace(workspace, &[".git"], |name, rel, dir| {
        let graph_input = is_graph_input(name);
        if graph_input {
            inputs.push(rel.to_owned());
        }
        if !graph_input && !rel.starts_with(&local) && !is_convenience_link(name, dir) {
            files.push(rel.to_owned());
        }
        false
    })
    .ok()?;
    let dx_rc = format!("{DX_DIR}/bazelrc");
    if workspace.join(&dx_rc).is_file() {
        inputs.push(dx_rc);
    }
    inputs.sort();
    inputs.dedup();
    files.sort();
    Some(Walked { files, inputs })
}

pub(super) fn head_text(
    argv: &[String],
    workspace: &Path,
    startup: &[String],
    inputs: &[String],
) -> Option<String> {
    let mut text = request_text(argv);
    environment_line(&mut text, workspace, startup)?;
    input_lines(&mut text, workspace, "", inputs)?;
    Some(text)
}

pub(super) fn environment_line(
    text: &mut String,
    workspace: &Path,
    startup: &[String],
) -> Option<()> {
    let key = stamp_key::environment(workspace, startup, &Host::current())?;
    writeln!(text, "environment {key}").ok()
}

pub(super) fn request_text(argv: &[String]) -> String {
    format!("{FORMAT}\n{}\n", argv.join("\0"))
}

pub(super) fn input_lines(
    text: &mut String,
    root: &Path,
    prefix: &str,
    inputs: &[String],
) -> Option<()> {
    let digests: Vec<String> = if prefix.is_empty() {
        digest_table::digests_of(root, inputs)?
            .iter()
            .map(|digest| dx_digest::to_hex(digest))
            .collect()
    } else {
        par_map(inputs, |rel| input_digest(&root.join(rel)))
            .into_iter()
            .collect::<Option<_>>()?
    };
    for (rel, digest) in inputs.iter().zip(digests) {
        writeln!(text, "{digest} {prefix}{rel}").ok()?;
    }
    Some(())
}

pub(super) fn data_lines(
    text: &mut String,
    root: &Path,
    prefix: &str,
    files: &[String],
) -> Option<()> {
    let data: Vec<&String> = files
        .iter()
        .filter(|rel| !is_code(rel.rsplit('/').next().unwrap_or(rel)))
        .collect();
    let stamps = par_map(&data, |rel| stamp_of(&root.join(rel.as_str())));
    for (rel, (stamp, racy)) in data.iter().zip(stamps) {
        if racy {
            return None;
        }
        writeln!(text, "- {prefix}{rel} {stamp}").ok()?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::time::Duration;
    use dx_test_scratch::write_settled as write;
    use dx_testing::cli::strings;
    use std::time::SystemTime;

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-resolve-graph-cache-");
        write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
        write(scratch.path(), "pkg/defs.bzl", "").unwrap();
        write(scratch.path(), "pkg/a.py", "x = 1\n").unwrap();
        scratch
    }

    fn write_racy(root: &Path, rel: &str, text: &str) {
        write(root, rel, text).unwrap();
        let future = UNIX_EPOCH
            .checked_add(Duration::from_hours(1_000_000))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(root.join(rel))
            .unwrap()
            .set_modified(future)
            .unwrap();
    }

    #[test]
    fn a_racy_stamp_is_never_a_key() {
        let scratch = workspace();
        let root = scratch.path();
        let input = |text: &str| {
            write_racy(root, "pkg/BUILD.bazel", text);
            let mut lines = String::new();
            input_lines(&mut lines, root, "", &strings(&["pkg/BUILD.bazel"])).unwrap();
            lines
        };
        assert_ne!(
            input("one\n"),
            input("two\n"),
            "an input is keyed by content"
        );
        write_racy(root, "pkg/data.txt", "one\n");
        let data = strings(&["pkg/data.txt"]);
        assert_eq!(data_lines(&mut String::new(), root, "", &data), None);
        let past = SystemTime::now()
            .checked_sub(Duration::from_hours(1))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(root.join("pkg/data.txt"))
            .unwrap()
            .set_modified(past)
            .unwrap();
        assert_eq!(data_lines(&mut String::new(), root, "", &data), Some(()));
    }
}
