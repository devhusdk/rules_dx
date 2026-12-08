use core::fmt::{self, Write as _};
use core::num::NonZeroUsize;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::module_scan::ModuleScan;
use super::rule_graph::is_graph_query;
use super::{QueryResult, QueryRunner};
use crate::stamp_key::{self, Host};
use dx_adopt::load_graph;
use dx_path::state;
use dx_path::state::DX_DIR;
use dx_path::state::LOCAL_DIR;
use dx_path::state::RULE_GRAPH;
use std::collections::HashMap;
use std::fs;
use std::panic;
use std::sync::{LazyLock, Mutex};
use std::thread;

const FORMAT: &str = "dx-rule-graph-v3";

/// Entries kept per cache; a rule graph entry can be tens of megabytes.
const KEEP: usize = 4;

static DIGESTS: LazyLock<Mutex<HashMap<PathBuf, (String, String)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Persistent graph query.
pub struct PersistentGraphQuery<'runner> {
    inner: &'runner dyn QueryRunner,
}

impl fmt::Debug for PersistentGraphQuery<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistentGraphQuery")
            .finish_non_exhaustive()
    }
}

impl<'runner> PersistentGraphQuery<'runner> {
    /// New.
    #[inline]
    #[must_use]
    pub fn new(inner: &'runner dyn QueryRunner) -> Self {
        PersistentGraphQuery { inner }
    }
}

/// Graph cache: one entry per key under the cache's own directory, so answers for other
/// scopes survive until [`KEEP`] newer ones replace them.
#[derive(Debug)]
pub struct GraphCache {
    dir: PathBuf,
    key: Option<String>,
}

impl GraphCache {
    /// New, keyed on `scan`, which already covers everything `bazel mod deps` can read.
    #[inline]
    #[must_use]
    pub fn for_module_scan(scan: &ModuleScan, file: &str, argv: &[String]) -> Self {
        Self {
            dir: state::local_dir(scan.workspace()).join(file),
            key: scan.key(argv),
        }
    }

    /// New.
    #[inline]
    #[must_use]
    pub fn new(workspace: &Path, file: &str, argv: &[String]) -> Self {
        Self {
            dir: state::local_dir(workspace).join(file),
            key: names_key(argv, workspace),
        }
    }

    /// Read.
    #[inline]
    #[must_use]
    pub fn read(&self) -> Option<Vec<u8>> {
        let key = self.key.as_deref()?;
        let bytes = fs::read(self.dir.join(key)).ok()?;
        let (head, body) = bytes.split_at_checked(key.len().saturating_add(1))?;
        (head.strip_suffix(b"\n")? == key.as_bytes()).then(|| body.to_vec())
    }

    /// Write.
    #[inline]
    pub fn write(&self, body: &[u8]) {
        let Some(key) = self.key.as_deref() else {
            return;
        };
        let mut content =
            Vec::with_capacity(key.len().saturating_add(1).saturating_add(body.len()));
        content.extend_from_slice(key.as_bytes());
        content.push(b'\n');
        content.extend_from_slice(body);
        // Before keyed entries the cache was a single file at the directory's path.
        if self.dir.is_file() {
            drop(fs::remove_file(&self.dir));
        }
        let entry = self.dir.join(key);
        let written = fs::create_dir_all(&self.dir)
            .and_then(|()| dx_atomic_fs::write_atomic(&entry, &content));
        if written.is_ok() {
            prune(&self.dir);
        }
    }
}

impl QueryRunner for PersistentGraphQuery<'_> {
    #[inline]
    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        self.inner.fetch_registry_file(url)
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }
    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if !is_graph_query(argv) {
            return self.inner.run_query(argv, cwd);
        }
        let cache = GraphCache::new(cwd, RULE_GRAPH, argv);
        if let Some(stdout) = cache.read() {
            return Ok(QueryResult {
                code: Some(0),
                stdout,
                stderr: Vec::new(),
            });
        }
        let result = self.inner.run_query(argv, cwd)?;
        if result.code == Some(0i32) {
            cache.write(&result.stdout);
        }
        Ok(result)
    }
}

/// The workspace files that make up a cache key.
pub(super) struct Walked {
    /// Every other file.
    pub files: Vec<String>,
    /// Graph inputs, read by content.
    pub inputs: Vec<String>,
}

/// Whether a module extension has no reason to read `name`, so an edit cannot change what
/// `bazel mod deps` answers.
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
            | "WORKSPACE"
            | "WORKSPACE.bazel"
            | "WORKSPACE.bzlmod"
            | ".bazelignore"
            | ".bazelversion"
    ) || name.as_bytes().ends_with(b".bzl")
        || name.as_bytes().ends_with(b".scl")
        || name.ends_with(".MODULE.bazel")
        || name.ends_with("bazelrc")
}

/// Bazel's `bazel-*` symlinks appear in the workspace root once any build ran. They are not
/// sources and Bazel ignores them, so they must not change the key: a job that built its tools
/// first would otherwise never share a graph with one that fetched them.
pub(super) fn is_convenience_link(name: &str, dir: &str) -> bool {
    dir.is_empty() && name.starts_with("bazel-")
}

/// The size, mtime, inode and ctime of `path`, and whether the mtime is too recent to record.
pub(super) fn stamp_of(path: &Path) -> (String, bool) {
    let Ok(meta) = fs::metadata(path) else {
        return (String::from("?"), false);
    };
    let modified = meta.modified().ok();
    let nanos = modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_nanos());
    let racy = modified.is_none_or(load_graph::is_racy);
    let mut stamp = format!("{} {nanos}", meta.len());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let _ok = write!(
            stamp,
            " {} {}.{}",
            meta.ino(),
            meta.ctime(),
            meta.ctime_nsec()
        );
    }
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

/// Maps `work` over `items` on every core, keeping the results in item order.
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

/// One line each for the request, the environment key and every graph input's content.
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

/// One line per graph input of `root`: its content digest and its path under `prefix`.
pub(super) fn input_lines(
    text: &mut String,
    root: &Path,
    prefix: &str,
    inputs: &[String],
) -> Option<()> {
    let digests = par_map(inputs, |rel| input_digest(&root.join(rel)));
    for (rel, digest) in inputs.iter().zip(digests) {
        writeln!(text, "{} {prefix}{rel}", digest?).ok()?;
    }
    Some(())
}

/// One line per file of `root` that code cannot be: its path under `prefix` and stamp; `None`
/// when a stamp is racy.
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

fn names_key(argv: &[String], workspace: &Path) -> Option<String> {
    let Walked { inputs, files } = walk(workspace)?;
    let mut text = head_text(argv, workspace, stamp_key::startup_of(argv), &inputs)?;
    for rel in &files {
        writeln!(text, "- {rel}").ok()?;
    }
    Some(dx_digest::sha256_hex(text.as_bytes()))
}

/// Removes all but the [`KEEP`] newest keyed entries of `dir`.
fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut aged: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            // Skip a concurrent writer's staging file.
            let name = entry.file_name();
            if !name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    aged.sort_by(|left, right| right.cmp(left));
    for (_, stale) in aged.into_iter().skip(KEEP) {
        drop(fs::remove_file(stale));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::FakeQuery;
    use crate::resolve::rule_graph;
    use core::time::Duration;
    use std::time::SystemTime;
    // Fixtures are settled, so a key of them is recorded.
    use dx_test_scratch::write_settled as write;
    use dx_testing::cli::strings;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    fn graph_argv() -> Vec<String> {
        rule_graph::query_argv(Path::new("/w"), &[])
    }

    fn workspace() -> tempfile::TempDir {
        let scratch = dx_test_scratch::scratch("dx-resolve-graph-cache-").unwrap();
        write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
        write(scratch.path(), "pkg/defs.bzl", "").unwrap();
        write(scratch.path(), "pkg/a.py", "x = 1\n").unwrap();
        scratch
    }

    /// Writes `text` with an mtime far in the future, so its stamp stays racy.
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

    fn answers() -> FakeQuery {
        FakeQuery::new(vec![
            FakeQuery::ok("one\n"),
            FakeQuery::ok("two\n"),
            FakeQuery::ok("three\n"),
        ])
    }

    #[test]
    fn a_warm_run_skips_the_query_until_a_graph_input_changes() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let argv = graph_argv();
        let first = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        let warm = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(first.stdout, b"one\n");
        assert_eq!(warm.stdout, b"one\n");
        assert_eq!(warm.code, Some(0i32));
        assert_eq!(fake.calls().len(), 1);

        write(root, "pkg/a.py", "x = 2\n").unwrap();
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        assert_eq!(fake.calls().len(), 1, "a source edit keeps the graph");

        for (rel, text) in [
            ("pkg/BUILD.bazel", "# edit\n"),
            ("pkg/defs.bzl", "# edit\n"),
        ] {
            let before = fake.calls().len();
            write(root, rel, text).unwrap();
            let got = PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap();
            assert_eq!(fake.calls().len(), before + 1, "{rel} invalidates");
            assert_ne!(got.stdout, b"one\n");
        }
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

    #[cfg(unix)]
    #[test]
    fn bazel_convenience_links_in_the_root_keep_the_graph() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let argv = graph_argv();
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        symlink("/nonexistent", root.join("bazel-bin")).unwrap();
        let warm = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(warm.stdout, b"one\n");
        assert_eq!(fake.calls().len(), 1);
    }

    #[test]
    fn adding_or_deleting_a_source_file_invalidates() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let argv = graph_argv();
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        assert_eq!(fake.calls().len(), 1);

        write(root, "pkg/new.py", "y = 1\n").unwrap();
        let added = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(fake.calls().len(), 2, "an added file can match a glob");
        assert_eq!(added.stdout, b"two\n");

        fs::remove_file(root.join("pkg/new.py")).unwrap();
        let deleted = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(
            fake.calls().len(),
            2,
            "the first tree's graph is still kept"
        );
        assert_eq!(deleted.stdout, b"one\n");
    }

    #[test]
    fn alternating_scopes_keep_each_answer() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let scoped = graph_argv();
        let mut other = graph_argv();
        other.insert(1, "--output_base=/o".to_owned());
        let mut got = Vec::new();
        for argv in [&scoped, &other, &scoped, &other] {
            let result = PersistentGraphQuery::new(&fake)
                .run_query(argv, root)
                .unwrap();
            got.push(result.stdout);
        }
        assert_eq!(got, [&b"one\n"[..], b"two\n", b"one\n", b"two\n"]);
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn a_write_keeps_the_newest_entries_and_replaces_a_single_file_cache() {
        let scratch = workspace();
        let root = scratch.path();
        let dir = state::local_dir(root).join(RULE_GRAPH);
        write(root, ".dx/local/rule_graph", "old single-file cache\n").unwrap();
        let cache =
            |scope: usize| GraphCache::new(root, RULE_GRAPH, &strings(&[&scope.to_string()]));
        cache(0).write(b"0\n");
        assert_eq!(cache(0).read().as_deref(), Some(&b"0\n"[..]));
        write(root, ".dx/local/rule_graph/.staging", "").unwrap();
        let first = dir.join(cache(0).key.unwrap());
        let oldest = UNIX_EPOCH.checked_add(Duration::from_secs(1)).unwrap();
        fs::File::options()
            .write(true)
            .open(&first)
            .unwrap()
            .set_modified(oldest)
            .unwrap();
        for scope in 1..=KEEP {
            cache(scope).write(b"n\n");
        }
        assert_eq!(cache(0).read(), None, "the oldest entry is pruned");
        for scope in 1..=KEEP {
            assert!(cache(scope).read().is_some(), "{scope}");
        }
        assert!(
            dir.join(".staging").exists(),
            "a staging file is not an entry"
        );
    }

    #[test]
    fn module_inputs_ignore_code_and_track_everything_else() {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "pkg/Cargo.toml", "[package]\n").unwrap();
        let argv = graph_argv();
        let cache =
            || GraphCache::for_module_scan(&ModuleScan::new(root, &[], &[]), "fresh", &argv);
        cache().write(b"current\n");
        assert_eq!(cache().read().as_deref(), Some(&b"current\n"[..]));
        for (rel, text) in [
            ("pkg/a.py", "x = 22\n"),
            ("pkg/new.rs", "fn f() {}\n"),
            ("pkg/notes.md", "# notes\n"),
        ] {
            write(root, rel, text).unwrap();
            assert!(cache().read().is_some(), "{rel} keeps the key");
        }
        write(root, "registry/bazel_registry.json", "{}\n").unwrap();
        let registry_rc = format!(
            "common --registry=file://{}\n",
            root.join("registry").display()
        );
        for (rel, text) in [
            ("pkg/Cargo.toml", "[package]\nname = \"x\"\n"),
            ("pkg/Cargo.lock", "version = 3\n"),
            ("cargo-bazel-lock.json", "{}\n"),
            ("pkg/BUILD.bazel", "# edit\n"),
            ("pkg/defs.bzl", "# edit\n"),
            ("MODULE.bazel", "module(name = \"w\", version = \"1\")\n"),
            ("MODULE.bazel.lock", "{}\n"),
            (".bazelrc", &registry_rc),
            ("user.bazelrc", "build --jobs=3\n"),
            (".bazelversion", "9.4.0\n"),
        ] {
            write(root, rel, text).unwrap();
            assert_eq!(cache().read(), None, "{rel} invalidates");
            cache().write(b"current\n");
            assert!(cache().read().is_some(), "{rel} settles");
        }
        let other = GraphCache::for_module_scan(
            &ModuleScan::new(root, &[], &[]),
            "fresh",
            &strings(&["other"]),
        );
        assert_eq!(other.read(), None, "the request is part of the key");
    }

    #[test]
    fn other_argv_and_failures_are_not_cached() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![
            FakeQuery::failed("boom"),
            FakeQuery::ok("fine\n"),
            FakeQuery::ok("again\n"),
        ]);
        let mut argv = graph_argv();
        assert_eq!(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap()
                .code,
            Some(2i32)
        );
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        argv.insert(1, "--output_base=/o".to_owned());
        let got = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(
            got.stdout, b"again\n",
            "startup options are part of the key"
        );
        assert_eq!(fake.calls().len(), 3);
    }

    #[test]
    fn repository_options_above_the_cache_key_separate_graphs() {
        let cases: [(&[&str], &[&str], usize); 3] = [
            (&["--deleted_packages=//foo"], &[], 2),
            (&["--package_path=a"], &["--package_path=b"], 2),
            (&["--lockfile_mode=error"], &["--lockfile_mode=error"], 1),
        ];
        for (first, second, calls) in cases {
            let scratch = workspace();
            let root = scratch.path();
            let fake = answers();
            let argv = graph_argv();
            for options in [first, second] {
                let cache = PersistentGraphQuery::new(&fake);
                drop(
                    crate::resolve::RepositoryOptionsQuery::new(&cache, &strings(options))
                        .run_query(&argv, root)
                        .unwrap(),
                );
            }
            assert_eq!(fake.calls().len(), calls, "{first:?} then {second:?}");
        }
    }
}
