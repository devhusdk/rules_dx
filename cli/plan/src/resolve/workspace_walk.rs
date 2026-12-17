use alloc::collections::BTreeSet;
use core::fmt::Write as _;
use core::num::NonZeroUsize;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use dx_adopt::load_graph;
use dx_path::state::{self, DX_DIR, LOCAL_DIR};
use dx_tree_digest::digest_table;
use dx_tree_digest::stamp_key::{self, Host};
use std::fs;
use std::panic;
use std::thread;

const FORMAT: &str = "dx-rule-graph-v15";

const OVERRIDE_CACHES: &str = "override_stat_caches";

const LOCAL_REPO_RULES: [&str; 2] = ["local_repository", "new_local_repository"];

const OUTPUT_BASE_MARKER: &str = "DO_NOT_BUILD_HERE";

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

pub(super) struct Bounds {
    ignores: Vec<String>,
    workspace: PathBuf,
}

impl Bounds {
    pub(super) fn new(workspace: &Path) -> Option<Self> {
        Some(Self {
            ignores: load_graph::read_bazelignore(workspace).ok()?,
            workspace: fs::canonicalize(workspace).ok()?,
        })
    }

    pub(super) fn stamp(&self, path: &Path) -> (String, bool) {
        let Ok(meta) = fs::metadata(path) else {
            return (String::from("?"), false);
        };
        if meta.is_dir() {
            let mut tree = Tree {
                bounds: self,
                open: Vec::new(),
                racy: false,
                text: String::new(),
            };
            tree.dir(path);
            return (dx_digest::sha256_hex(tree.text.as_bytes()), tree.racy);
        }
        file_stamp(path, &meta)
    }

    fn walked(&self, real: &Path) -> bool {
        real.strip_prefix(&self.workspace).is_ok_and(|rel| {
            !load_graph::is_ignored(&rel.to_string_lossy().replace('\\', "/"), &self.ignores)
        })
    }

    fn skips(&self, real: &Path) -> bool {
        let parts: Vec<&OsStr> = real.iter().collect();
        self.walked(real)
            || parts.contains(&OsStr::new(".git"))
            || parts
                .windows(2)
                .any(|pair| pair == [OsStr::new(DX_DIR), OsStr::new("local")])
    }

    fn builds_into(&self, dir: &Path) -> bool {
        fs::read_to_string(dir.join(OUTPUT_BASE_MARKER)).is_ok_and(|text| {
            let named = Path::new(text.trim());
            fs::canonicalize(named).is_ok_and(|real| real == self.workspace)
        })
    }
}

fn file_stamp(path: &Path, meta: &fs::Metadata) -> (String, bool) {
    let modified = meta.modified().ok();
    let nanos = modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_nanos());
    let change = dx_os_sys_core::fs::change(path, meta).ok();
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

struct Tree<'bounds> {
    bounds: &'bounds Bounds,
    open: Vec<PathBuf>,
    racy: bool,
    text: String,
}

impl Tree<'_> {
    fn dir(&mut self, dir: &Path) {
        let Ok(real) = fs::canonicalize(dir) else {
            self.racy = true;
            return;
        };
        if self.open.contains(&real) {
            self.line(format_args!("cycle"));
            return;
        }
        if self.bounds.skips(&real) {
            self.line(format_args!("skipped"));
            return;
        }
        if real
            .ancestors()
            .take_while(|step| Some(*step) != self.open.last().map(PathBuf::as_path))
            .any(|step| self.bounds.builds_into(step))
        {
            self.racy = true;
            return;
        }
        let Ok(names) = names(dir) else {
            self.racy = true;
            return;
        };
        self.open.push(real);
        for name in names {
            let path = dir.join(&name);
            match fs::metadata(&path) {
                Ok(meta) if meta.is_dir() => {
                    self.line(format_args!("> {} {}", name.len(), name.display()));
                    self.dir(&path);
                    self.line(format_args!("<"));
                }
                Ok(meta) => {
                    let (stamp, racy) = file_stamp(&path, &meta);
                    self.racy |= racy;
                    self.line(format_args!("- {} {} {stamp}", name.len(), name.display()));
                }
                Err(_) => self.line(format_args!("? {} {}", name.len(), name.display())),
            }
        }
        drop(self.open.pop());
    }

    fn line(&mut self, line: core::fmt::Arguments<'_>) {
        if writeln!(self.text, "{line}").is_err() {
            self.racy = true;
        }
    }
}

fn names(dir: &Path) -> io::Result<Vec<OsString>> {
    let mut names = fs::read_dir(dir)?
        .map(|entry| entry.map(|found| found.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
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

pub(super) struct Head {
    pub racy: bool,
    pub text: String,
}

pub(super) fn head_text(
    argv: &[String],
    workspace: &Path,
    bounds: &Bounds,
    startup: &[String],
    options: &[String],
    inputs: &[String],
    host: &Host,
) -> Option<Head> {
    let environment = stamp_key::environment(workspace, startup, host)?;
    let mut head = Head {
        racy: false,
        text: format!("{FORMAT}\n{}\nenvironment {environment}\n", argv.join("\0")),
    };
    let cache = state::input_stat_cache_path(workspace);
    digest_lines(&mut head.text, &cache, workspace, inputs)?;
    let env_get = |name: &str| host.var(name);
    let resolution = dx_process::rc::resolution_paths(
        &env_get,
        workspace,
        &dx_process::rc::read_file,
        startup,
        options,
    )?;
    for config in &resolution.downloader_configs {
        let digest = dx_digest::sha256_hex(&fs::read(config).ok()?);
        writeln!(head.text, "downloader {digest} {}", config.display()).ok()?;
    }
    let mut overrides = module_overrides(workspace)?;
    overrides.extend(resolution.override_dirs);
    for root in outside_roots(bounds, &overrides)? {
        let shown = root.dir.display().to_string();
        writeln!(head.text, "override {shown}").ok()?;
        let override_cache = state::local_dir(workspace)
            .join(OVERRIDE_CACHES)
            .join(dx_digest::sha256_hex(shown.as_bytes()));
        digest_lines(
            &mut head.text,
            &override_cache,
            &root.dir,
            &root.walked.inputs,
        )?;
        let stamps = par_map(&root.walked.files, |rel| bounds.stamp(&root.dir.join(rel)));
        for (rel, (stamp, racy)) in root.walked.files.iter().zip(stamps) {
            head.racy |= racy;
            writeln!(head.text, "- {rel} {stamp}").ok()?;
        }
    }
    Some(head)
}

fn digest_lines(text: &mut String, cache: &Path, root: &Path, inputs: &[String]) -> Option<()> {
    let digests = digest_table::digests_cached_in(cache, root, inputs)?;
    for (rel, digest) in inputs.iter().zip(digests) {
        writeln!(text, "{} {rel}", dx_digest::to_hex(&digest)).ok()?;
    }
    Some(())
}

fn module_overrides(workspace: &Path) -> Option<Vec<PathBuf>> {
    let text = match fs::read_to_string(workspace.join("MODULE.bazel")) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let read_include = |label: &str| {
        let rel = dx_module_bazel::label_path(label)?;
        fs::read_to_string(workspace.join(rel)).map_err(|error| error.to_string())
    };
    let files = dx_module_bazel::load_with_includes(&text, &read_include).ok()?;
    let mut dirs = Vec::new();
    for file in &files {
        let mut path_calls: Vec<&str> = file
            .calls_named("use_repo_rule")
            .filter(|call| {
                call.positional
                    .get(1)
                    .or_else(|| call.arg("repo_rule_name"))
                    .and_then(dx_module_bazel::Value::as_str_literal)
                    .is_some_and(|rule| LOCAL_REPO_RULES.contains(&rule.value.as_str()))
            })
            .filter_map(|call| call.binding.as_deref())
            .collect();
        path_calls.push("local_path_override");
        let reads = file.identifier_reads().ok()?;
        let aliased = ["include", "use_repo_rule"]
            .iter()
            .chain(&path_calls)
            .any(|name| {
                reads.get(*name).copied().unwrap_or_default() > file.calls_named(name).count()
            });
        if aliased {
            return None;
        }
        for call in path_calls.iter().flat_map(|name| file.calls_named(name)) {
            dirs.push(workspace.join(call.str("path")?));
        }
    }
    Some(dirs)
}

struct Root {
    dir: PathBuf,
    walked: Walked,
}

fn outside_roots(bounds: &Bounds, declared: &[PathBuf]) -> Option<Vec<Root>> {
    let mut dirs = BTreeSet::new();
    for dir in declared {
        let dir = fs::canonicalize(dir).ok()?;
        if !bounds.walked(&dir) {
            let _new = dirs.insert(dir);
        }
    }
    dirs.into_iter()
        .map(|dir| {
            let mut walked = walk(&dir)?;
            if let Ok(inside) = bounds.workspace.strip_prefix(&dir) {
                let own = format!("{}/", inside.to_string_lossy().replace('\\', "/"));
                walked.files.retain(|rel| !rel.starts_with(&own));
                walked.inputs.retain(|rel| !rel.starts_with(&own));
            }
            Some(Root { dir, walked })
        })
        .collect()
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
            head_text(
                &[],
                root,
                &Bounds::new(root).unwrap(),
                &[],
                &[],
                &strings(&["pkg/BUILD.bazel"]),
                &Host::current(),
            )
            .unwrap()
            .text
        };
        assert_ne!(
            input("one\n"),
            input("two\n"),
            "an input is keyed by content"
        );
        write_racy(root, "pkg/data.txt", "one\n");
        let data = root.join("pkg/data.txt");
        assert!(stamp(root, &data).1, "a future stamp is racy");
        let past = SystemTime::now()
            .checked_sub(Duration::from_hours(1))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&data)
            .unwrap()
            .set_modified(past)
            .unwrap();
        assert!(!stamp(root, &data).1, "a settled stamp is not racy");
    }

    fn head(root: &Path, options: &[String], vars: &[(&str, &str)]) -> Option<String> {
        let vars = vars
            .iter()
            .map(|&(name, value)| (OsString::from(name), OsString::from(value)))
            .collect();
        let bounds = Bounds::new(root)?;
        head_text(
            &[],
            root,
            &bounds,
            &[],
            options,
            &[],
            &Host::new(vars, None),
        )
        .map(|head| head.text)
    }

    fn stamp(root: &Path, path: &Path) -> (String, bool) {
        Bounds::new(root).unwrap().stamp(path)
    }

    #[test]
    fn a_linked_directory_is_stamped_by_its_whole_tree() {
        let scratch = workspace();
        let root = scratch.path();
        let outside = dx_test_scratch::tempdir("dx-resolve-linked-tree-");
        write(outside.path(), "lib/deep/a.ex", "defmodule A do end\n").unwrap();
        dx_os_sys_core::fs::link_dir(outside.path(), &root.join("linked")).unwrap();
        dx_os_sys_core::fs::link_dir(
            &outside.path().join("lib"),
            &outside.path().join("lib/deep/up"),
        )
        .unwrap();
        let link = root.join("linked");
        let (first, racy) = stamp(root, &link);
        assert!(!racy, "a settled tree is not racy");
        assert_eq!(
            stamp(root, &link).0,
            first,
            "a link cycle is stamped the same way twice"
        );
        write(outside.path(), "lib/deep/a.ex", "defmodule B do end\n").unwrap();
        let edited = stamp(root, &link).0;
        assert_ne!(edited, first, "a nested edit changes the stamp");
        write(outside.path(), "lib/deep/b.ex", "").unwrap();
        assert_ne!(
            stamp(root, &link).0,
            edited,
            "a nested file changes the stamp"
        );
        write(outside.path(), "lib/new.ex", "").unwrap();
        let future = UNIX_EPOCH
            .checked_add(Duration::from_hours(1_000_000))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(outside.path().join("lib/new.ex"))
            .unwrap()
            .set_modified(future)
            .unwrap();
        assert!(
            stamp(root, &link).1,
            "a racy nested file makes the tree racy"
        );
    }

    #[test]
    fn every_variable_is_keyed_with_or_without_a_lock() {
        let scratch = workspace();
        let root = scratch.path();
        for lock in [Some("{}\n"), None] {
            match lock {
                Some(text) => write(root, "MODULE.bazel.lock", text).unwrap(),
                None => fs::remove_file(root.join("MODULE.bazel.lock")).unwrap(),
            }
            let unset = head(root, &[], &[]).unwrap();
            let one = head(root, &[], &[("DX_UNRECORDED", "1")]).unwrap();
            assert_ne!(unset, one, "setting a variable changes the key");
            assert_ne!(
                head(root, &[], &[("DX_UNRECORDED", "2")]).unwrap(),
                one,
                "its value is keyed"
            );
        }
    }

    #[test]
    fn a_link_back_into_the_workspace_or_its_git_or_local_state_is_left_out() {
        let outer = dx_test_scratch::tempdir("dx-resolve-linked-bounds-");
        let dir = outer.path();
        let root = dir.join("ws");
        write(&root, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(&root, "pkg/a.py", "x = 1\n").unwrap();
        write(&root, ".git/info/exclude", "").unwrap();
        write(&root, ".dx/local/state", "").unwrap();
        write(dir, "up/note.txt", "one\n").unwrap();
        write(dir, "up/other/DO_NOT_BUILD_HERE", "/elsewhere\n").unwrap();
        write(dir, "up/other/execroot/_main/bazel-out/x", "").unwrap();
        let links = [
            ("root", root.clone()),
            ("up", dir.join("up")),
            ("local", root.join(".dx/local")),
            ("git", root.join(".git")),
        ];
        for (name, target) in &links {
            dx_os_sys_core::fs::link_dir(target, &root.join("pkg").join(name)).unwrap();
        }
        let stamps = || {
            links
                .iter()
                .map(|(name, _)| stamp(&root, &root.join("pkg").join(name)))
                .collect::<Vec<_>>()
        };
        let before = stamps();
        assert!(before.iter().all(|found| !found.1), "{before:?}");
        for rel in ["pkg/a.py", ".dx/local/state", ".git/info/new"] {
            write(&root, rel, "two\n").unwrap();
            assert_eq!(stamps(), before, "{rel} is not read through a link");
        }
        write(dir, "up/note.txt", "two\n").unwrap();
        let noted = stamps();
        assert_ne!(noted[1], before[1], "the linked tree's own files are read");
        assert_eq!(noted[0], before[0]);
        write(dir, "up/other/execroot/_main/bazel-out/y", "").unwrap();
        assert_ne!(
            stamps()[1],
            noted[1],
            "another workspace's output base is read"
        );
    }

    #[test]
    fn a_link_into_the_own_output_base_is_never_a_key() {
        let outer = dx_test_scratch::tempdir("dx-resolve-linked-base-");
        let dir = outer.path();
        let root = dir.join("ws");
        write(&root, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(&root, "pkg/a.py", "x = 1\n").unwrap();
        write(
            dir,
            "base/DO_NOT_BUILD_HERE",
            &format!("{}\n", root.display()),
        )
        .unwrap();
        write(dir, "base/execroot/_main/bazel-out/x", "").unwrap();
        for (name, target) in [
            ("out", dir.join("base/execroot/_main/bazel-out")),
            ("around", dir.to_path_buf()),
        ] {
            let link = root.join("pkg").join(name);
            dx_os_sys_core::fs::link_dir(&target, &link).unwrap();
            assert!(stamp(&root, &link).1, "{name} reaches the output base");
        }
    }

    #[test]
    fn an_override_outside_the_workspace_is_keyed_by_its_files() {
        let scratch = workspace();
        let root = scratch.path();
        let outside = dx_test_scratch::tempdir("dx-resolve-override-");
        let dir = outside.path();
        write(dir, "dep/MODULE.bazel", "module(name = \"dep\")\n").unwrap();
        write(dir, "dep/lang/gen.go", "package lang\n").unwrap();
        write(dir, "repo/BUILD.bazel", "").unwrap();
        write(dir, "repo/data.txt", "one\n").unwrap();
        write(dir, "flag/BUILD.bazel", "").unwrap();
        write(dir, "flag/x.bzl", "").unwrap();
        write(dir, "repo_flag/BUILD.bazel", "").unwrap();
        write(dir, "repo_flag/y.txt", "").unwrap();
        write(dir, "inject/BUILD.bazel", "").unwrap();
        write(dir, "inject/z.txt", "").unwrap();
        write(
            root,
            "MODULE.bazel",
            &format!(
                "module(name = \"w\")\nlocal_path_override(module_name = \"dep\", path = \"{}\")\nlocal = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:local.bzl\", \"local_repository\")\nlocal(name = \"repo\", path = \"{}\")\nlocal(name = \"inside\", path = \"pkg\")\n",
                dir.join("dep").display(),
                dir.join("repo").display()
            ),
        )
        .unwrap();
        let flag = strings(&[
            &format!("--override_module=flag={}", dir.join("flag").display()),
            &format!(
                "--override_repository=repo_flag={}",
                dir.join("repo_flag").display()
            ),
            &format!(
                "--inject_repository=inject={}",
                dir.join("inject").display()
            ),
        ]);
        let before = head(root, &flag, &[]).unwrap();
        assert!(
            !before.contains("pkg"),
            "a walked override is not listed twice: {before}"
        );
        for (rel, text) in [
            (
                "dep/MODULE.bazel",
                "module(name = \"dep\", version = \"1\")\n",
            ),
            ("dep/lang/gen.go", "package lang\n\nfunc F() {}\n"),
            ("dep/lang/new.go", "package lang\n"),
            ("repo/data.txt", "two\n"),
            ("flag/x.bzl", "X = 1\n"),
            ("repo_flag/y.txt", "y\n"),
            ("inject/z.txt", "z\n"),
        ] {
            let was = head(root, &flag, &[]).unwrap();
            write(dir, rel, text).unwrap();
            assert_ne!(
                head(root, &flag, &[]).unwrap(),
                was,
                "{rel} changes the key"
            );
        }
        assert_ne!(
            head(root, &[], &[]).unwrap(),
            head(root, &flag, &[]).unwrap(),
            "an overriding flag's directory is keyed"
        );
        for rel in ["dep", "repo", "flag", "repo_flag", "inject"] {
            assert!(!dir.join(rel).join(DX_DIR).exists(), "{rel} is only read");
        }
        write(
            root,
            "MODULE.bazel",
            "o = local_path_override\no(module_name = \"dep\", path = \"/x\")\n",
        )
        .unwrap();
        assert_eq!(head(root, &[], &[]), None, "an aliased override has no key");
    }

    #[test]
    fn an_override_around_the_workspace_leaves_out_the_workspace() {
        let outer = dx_test_scratch::tempdir("dx-resolve-override-outer-");
        let dir = outer.path();
        write(dir, "MODULE.bazel", "module(name = \"outer\")\n").unwrap();
        write(dir, "BUILD.bazel", "").unwrap();
        write(
            dir,
            "ws/MODULE.bazel",
            "module(name = \"w\")\nlocal_path_override(module_name = \"outer\", path = \"..\")\n",
        )
        .unwrap();
        write(dir, "ws/pkg/a.py", "x = 1\n").unwrap();
        let root = dir.join("ws");
        let text = head(&root, &[], &[]).unwrap();
        assert!(text.contains("override "), "{text}");
        assert!(
            !text.contains("ws/"),
            "the workspace is not walked again: {text}"
        );
    }

    #[test]
    fn a_downloader_config_is_keyed_by_content() {
        let scratch = workspace();
        let root = scratch.path();
        let outside = dx_test_scratch::tempdir("dx-resolve-downloader-");
        write(outside.path(), "dl.cfg", "rewrite a b\n").unwrap();
        let options = strings(&[&format!(
            "--downloader_config={}",
            outside.path().join("dl.cfg").display()
        )]);
        let before = head(root, &options, &[]).unwrap();
        write(outside.path(), "dl.cfg", "rewrite a c\n").unwrap();
        assert_ne!(head(root, &options, &[]).unwrap(), before);
    }
}
