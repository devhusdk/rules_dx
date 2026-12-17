use core::fmt::Write as _;
use core::num::NonZeroUsize;
use std::path::Path;
use std::time::UNIX_EPOCH;

use dx_adopt::load_graph;
use dx_path::state::{DX_DIR, LOCAL_DIR};
use dx_tree_digest::digest_table;
use dx_tree_digest::stamp_key::{self, Host};
use std::fs;
use std::panic;
use std::thread;

const FORMAT: &str = "dx-rule-graph-v13";

pub(super) struct Walked {
    pub files: Vec<String>,
    pub inputs: Vec<String>,
}

fn is_graph_input(name: &str) -> bool {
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

fn is_convenience_link(name: &str, dir: &str) -> bool {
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
    let environment = stamp_key::environment(workspace, startup, &Host::current())?;
    let mut text = format!("{FORMAT}\n{}\nenvironment {environment}\n", argv.join("\0"));
    for (rel, digest) in inputs
        .iter()
        .zip(digest_table::digests_of(workspace, inputs)?)
    {
        writeln!(text, "{} {rel}", dx_digest::to_hex(&digest)).ok()?;
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::time::Duration;
    use dx_test_scratch::write_settled as write;
    use dx_testing::cli::strings;
    use std::time::SystemTime;

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-resolve-workspace-walk-");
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
            head_text(&[], root, &[], &strings(&["pkg/BUILD.bazel"])).unwrap()
        };
        assert_ne!(
            input("one\n"),
            input("two\n"),
            "an input is keyed by content"
        );
        write_racy(root, "pkg/data.txt", "one\n");
        let data = root.join("pkg/data.txt");
        assert!(stamp_of(&data).1, "a future stamp is racy");
        let past = SystemTime::now()
            .checked_sub(Duration::from_hours(1))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&data)
            .unwrap()
            .set_modified(past)
            .unwrap();
        assert!(!stamp_of(&data).1, "a settled stamp is not racy");
    }
}
