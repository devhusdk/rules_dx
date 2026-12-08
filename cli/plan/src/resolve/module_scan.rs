use alloc::collections::BTreeSet;
use core::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use dx_module_bazel::ModuleFile;
use dx_path::state::LOCAL_DIR;

use super::graph_cache::{Walked, data_lines, input_lines, request_text, walk};

/// Everything `bazel mod deps` can read, scanned once: graph inputs by content and other files
/// by size and mtime, in the workspace and in every override directory the walk does not cover.
#[derive(Debug)]
pub struct ModuleScan {
    body: Option<String>,
    workspace: PathBuf,
}

impl ModuleScan {
    /// The key for `argv`, or `None` when the scan could not read everything.
    pub(super) fn key(&self, argv: &[String]) -> Option<String> {
        let mut text = request_text(argv);
        text.push_str(self.body.as_deref()?);
        Some(dx_digest::sha256_hex(text.as_bytes()))
    }

    /// New. `flags` are the places besides the workspace that may carry `--override_module`:
    /// the command line and the text of the user-level `bazelrc` files. A scan that cannot
    /// name its override directories has no key, so nothing is cached.
    #[inline]
    #[must_use]
    pub fn new(workspace: &Path, flags: &[String]) -> Self {
        Self {
            body: scan(workspace, flags),
            workspace: workspace.to_path_buf(),
        }
    }

    pub(super) fn workspace(&self) -> &Path {
        &self.workspace
    }
}

fn scan(workspace: &Path, flags: &[String]) -> Option<String> {
    let walked = walk(workspace)?;
    let mut body = String::new();
    input_lines(&mut body, workspace, "", &walked.inputs)?;
    data_lines(&mut body, workspace, "", &walked.files)?;
    let canonical = fs::canonicalize(workspace).ok()?;
    for declared in override_dirs(workspace, &walked, flags)? {
        let dir = fs::canonicalize(declared).ok()?;
        if covered(&canonical, &dir, &walked) {
            continue;
        }
        let mut other = walk(&dir)?;
        // The workspace's own `.dx/local` holds the cache file, so it cannot be part of the key.
        if let Ok(inside) = canonical.strip_prefix(&dir) {
            let own = format!("{}/{LOCAL_DIR}/", inside.display());
            other.files.retain(|rel| !rel.starts_with(&own));
        }
        let prefix = format!("{}/", dir.display());
        writeln!(body, "override {}", dir.display()).ok()?;
        input_lines(&mut body, &dir, &prefix, &other.inputs)?;
        data_lines(&mut body, &dir, &prefix, &other.files)?;
    }
    Some(body)
}

/// Whether the workspace walk already saw files under `dir`.
fn covered(workspace: &Path, dir: &Path, walked: &Walked) -> bool {
    let Ok(rel) = dir.strip_prefix(workspace) else {
        return false;
    };
    if rel.as_os_str().is_empty() {
        return true;
    }
    let under = format!("{}/", rel.display());
    walked
        .files
        .iter()
        .chain(&walked.inputs)
        .any(|file| file.starts_with(&under))
}

/// The `local_path_override` and `--override_module` directories, or `None` when one is unreadable.
fn override_dirs(workspace: &Path, walked: &Walked, flags: &[String]) -> Option<BTreeSet<PathBuf>> {
    let mut dirs = BTreeSet::new();
    let mut add = |declared: &str| {
        let expanded = declared.replace("%workspace%", &workspace.display().to_string());
        let _new = dirs.insert(workspace.join(expanded));
    };
    for rel in &walked.inputs {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let is_module =
            rel == "MODULE.bazel" || (rel.ends_with(".MODULE.bazel") && name != ".MODULE.bazel");
        if is_module {
            let file = ModuleFile::parse(&fs::read_to_string(workspace.join(rel)).ok()?).ok()?;
            for call in file.calls_named("local_path_override") {
                add(call.str("path")?);
            }
        }
        if name.ends_with("bazelrc") {
            flag_paths(&fs::read_to_string(workspace.join(rel)).ok()?, &mut add);
        }
    }
    for flag in flags {
        flag_paths(flag, &mut add);
    }
    Some(dirs)
}

fn flag_paths(text: &str, add: &mut impl FnMut(&str)) {
    let mut tokens = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace);
    while let Some(token) = tokens.next() {
        let flag_value = match token.strip_prefix("--override_module") {
            Some("") => tokens.next(),
            Some(rest) => rest.strip_prefix('='),
            None => None,
        };
        if let Some((_, path)) = flag_value.and_then(|pair| pair.split_once('=')) {
            add(path.trim_matches(['"', '\'']));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::GraphCache;
    use dx_test_scratch::write;
    use dx_testing::cli::strings;

    const ARGV: &[&str] = &["mod", "deps"];

    fn key(root: &Path, flags: &[&str]) -> Option<String> {
        ModuleScan::new(root, &strings(flags)).key(&strings(ARGV))
    }

    fn outer() -> tempfile::TempDir {
        let scratch = dx_test_scratch::scratch("dx-resolve-module-scan-").unwrap();
        write(scratch.path(), "MODULE.bazel", "module(name = \"rules\")\n").unwrap();
        write(scratch.path(), "cuda/pins.json", "{}\n").unwrap();
        write(scratch.path(), "cuda/tool.rs", "fn f() {}\n").unwrap();
        write(
            scratch.path(),
            "e2e/MODULE.bazel",
            "module(name = \"e2e\")\nlocal_path_override(module_name = \"rules\", path = \"..\")\n",
        )
        .unwrap();
        write(scratch.path(), "e2e/BUILD.bazel", "").unwrap();
        write(scratch.path(), ".bazelignore", "e2e\n").unwrap();
        scratch
    }

    #[test]
    fn an_override_outside_the_walk_is_part_of_the_key() {
        let scratch = outer();
        let e2e = scratch.path().join("e2e");
        let before = key(&e2e, &[]).unwrap();
        assert_eq!(key(&e2e, &[]).unwrap(), before);
        for (rel, text) in [
            (
                "MODULE.bazel",
                "module(name = \"rules\", version = \"1\")\n",
            ),
            ("cuda/pins.json", "{\"a\": 1}\n"),
            ("cuda/new.json", "{}\n"),
        ] {
            let was = key(&e2e, &[]).unwrap();
            write(scratch.path(), rel, text).unwrap();
            assert_ne!(key(&e2e, &[]).unwrap(), was, "{rel} invalidates");
        }
        let was = key(&e2e, &[]).unwrap();
        write(scratch.path(), "cuda/tool.rs", "fn g() {}\n").unwrap();
        assert_eq!(key(&e2e, &[]).unwrap(), was, "code does not");
    }

    #[test]
    fn a_cached_check_misses_after_an_edit_under_the_override() {
        let scratch = outer();
        let e2e = scratch.path().join("e2e");
        let argv = strings(ARGV);
        let cache = || GraphCache::for_module_scan(&ModuleScan::new(&e2e, &[]), "fresh", &argv);
        cache().write(b"current\n");
        assert_eq!(cache().read().as_deref(), Some(&b"current\n"[..]));
        write(
            scratch.path(),
            "MODULE.bazel",
            "module(name = \"rules\", version = \"2\")\n",
        )
        .unwrap();
        assert_eq!(cache().read(), None);
    }

    #[test]
    fn the_workspace_state_inside_an_override_is_not_a_source() {
        let scratch = outer();
        write(scratch.path(), ".bazelignore", "").unwrap();
        let e2e = scratch.path().join("e2e");
        let before = key(&e2e, &[]).unwrap();
        write(&e2e, ".dx/local/module_fresh/check", "current\n").unwrap();
        assert_eq!(key(&e2e, &[]).unwrap(), before);
    }

    #[test]
    fn an_override_module_flag_adds_its_directory() {
        let scratch = outer();
        write(
            scratch.path(),
            "e2e/MODULE.bazel",
            "module(name = \"e2e\")\n",
        )
        .unwrap();
        let e2e = scratch.path().join("e2e");
        let root = scratch.path().display().to_string();
        let flag = format!("--override_module=rules={root}");
        let before = key(&e2e, &[flag.as_str()]).unwrap();
        assert_ne!(before, key(&e2e, &[]).unwrap());
        write(scratch.path(), "cuda/pins.json", "{\"a\": 1}\n").unwrap();
        assert_ne!(key(&e2e, &[flag.as_str()]).unwrap(), before);
        write(&e2e, ".bazelrc", "# note\n").unwrap();
        let commented = key(&e2e, &[]).unwrap();
        let rc = format!("# note\ncommon --override_module rules={root}\n");
        write(&e2e, ".bazelrc", &rc).unwrap();
        write(scratch.path(), "cuda/pins.json", "{\"a\": 2}\n").unwrap();
        let read = key(&e2e, &[]).unwrap();
        write(scratch.path(), "cuda/pins.json", "{\"a\": 3}\n").unwrap();
        assert_ne!(
            key(&e2e, &[]).unwrap(),
            read,
            "a bazelrc entry names a directory"
        );
        assert_ne!(read, commented);
    }

    #[test]
    fn an_override_inside_the_walk_is_not_walked_twice() {
        let scratch = outer();
        write(
            scratch.path(),
            "MODULE.bazel",
            "local_path_override(module_name = \"x\", path = \"cuda\")\n",
        )
        .unwrap();
        let body = scan(scratch.path(), &[]).unwrap();
        assert!(!body.contains("override "), "{body}");
    }

    #[test]
    fn an_override_that_cannot_be_read_has_no_key() {
        let scratch = outer();
        let e2e = scratch.path().join("e2e");
        write(
            &e2e,
            "MODULE.bazel",
            "local_path_override(module_name = \"r\", path = \"../missing\")\n",
        )
        .unwrap();
        assert_eq!(key(&e2e, &[]), None, "a missing directory");
        write(
            &e2e,
            "MODULE.bazel",
            "P = \"..\"\nlocal_path_override(module_name = \"r\", path = P)\n",
        )
        .unwrap();
        assert_eq!(key(&e2e, &[]), None, "a path that is not a literal");
    }
}
