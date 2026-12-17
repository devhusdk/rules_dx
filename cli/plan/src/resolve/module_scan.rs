use alloc::collections::BTreeSet;
use core::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dx_module_bazel::{ModuleFile, include_rel};
use dx_path::state::DX_DIR;

use super::graph_cache::{Walked, data_lines, environment_line, input_lines, request_text, walk};
use crate::plan::without_quality_set;

#[derive(Debug)]
pub struct ModuleScan {
    body: Option<String>,
}

impl ModuleScan {
    #[inline]
    #[must_use]
    pub fn key(&self, argv: &[String]) -> Option<String> {
        let mut text = request_text(&without_quality_set(argv));
        text.push_str(self.body.as_deref()?);
        Some(dx_digest::sha256_hex(text.as_bytes()))
    }

    #[inline]
    #[must_use]
    pub fn new(workspace: &Path, startup: &[String], flags: &[String]) -> Self {
        Self {
            body: scan(workspace, startup, flags),
        }
    }

    #[inline]
    #[must_use]
    pub fn with_user_rcs(workspace: &Path, startup: &[String], options: &[String]) -> Self {
        let mut flags = options.to_vec();
        let home = dx_process::home_dir().map(|home| home.join(".bazelrc"));
        flags.extend(
            home.into_iter()
                .chain([PathBuf::from("/etc/bazel.bazelrc")])
                .filter_map(|rc| fs::read_to_string(rc).ok()),
        );
        Self::new(workspace, startup, &flags)
    }
}

#[derive(Default)]
struct Found {
    dirs: BTreeSet<PathBuf>,
    rcs: BTreeSet<PathBuf>,
}

enum Hit {
    Dir(String),
    Import(String),
}

impl Found {
    fn read(workspace: &Path, flags: &[String]) -> Option<Self> {
        let mut found = Self::default();
        let mut modules = vec![String::from("MODULE.bazel")];
        let mut seen = BTreeSet::new();
        while let Some(rel) = modules.pop() {
            if !seen.insert(rel.clone()) {
                continue;
            }
            let text = match fs::read_to_string(workspace.join(&rel)) {
                Ok(text) => text,
                Err(error) if error.kind() == io::ErrorKind::NotFound && seen.len() == 1 => {
                    continue;
                }
                Err(_) => return None,
            };
            let file = ModuleFile::parse(&text).ok()?;
            for call in file.calls_named("local_path_override") {
                let _new = found.dirs.insert(expanded(workspace, call.str("path")?));
            }
            for call in file.calls_named("include") {
                let label = call.positional.first().or_else(|| call.arg("label"))?;
                modules.push(include_rel("", &label.as_str_literal()?.value).ok()?);
            }
        }
        let mut pending = vec![
            workspace.join(".bazelrc"),
            workspace.join(DX_DIR).join("bazelrc"),
        ];
        for flag in flags {
            found.take(workspace, flag, &mut pending);
        }
        while let Some(rc) = pending.pop() {
            if !found.rcs.insert(rc.clone()) {
                continue;
            }
            match fs::read_to_string(&rc) {
                Ok(text) => found.take(workspace, &text, &mut pending),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return None,
            }
        }
        Some(found)
    }

    fn take(&mut self, workspace: &Path, text: &str, pending: &mut Vec<PathBuf>) {
        for hit in hits(text) {
            match hit {
                Hit::Dir(dir) => {
                    let _new = self.dirs.insert(expanded(workspace, &dir));
                }
                Hit::Import(rc) => pending.push(expanded(workspace, &rc)),
            }
        }
    }
}

fn scan(workspace: &Path, startup: &[String], flags: &[String]) -> Option<String> {
    let walked = walk(workspace)?;
    let mut body = String::new();
    environment_line(&mut body, workspace, startup)?;
    input_lines(&mut body, workspace, "", &walked.inputs)?;
    data_lines(&mut body, workspace, "", &walked.files)?;
    let found = Found::read(workspace, flags)?;
    let canonical = fs::canonicalize(workspace).ok()?;
    for declared in &found.dirs {
        let dir = fs::canonicalize(declared).ok()?;
        if covered(&canonical, &dir, &walked) {
            continue;
        }
        let mut other = walk(&dir)?;
        if let Ok(inside) = canonical.strip_prefix(&dir) {
            let own = format!("{}/", slashed(inside));
            other.files.retain(|rel| !rel.starts_with(&own));
            other.inputs.retain(|rel| !rel.starts_with(&own));
        }
        let prefix = format!("{}/", dir.display());
        writeln!(body, "override {}", dir.display()).ok()?;
        input_lines(&mut body, &dir, &prefix, &other.inputs)?;
        data_lines(&mut body, &dir, &prefix, &other.files)?;
    }
    Some(body)
}

fn expanded(workspace: &Path, declared: &str) -> PathBuf {
    workspace.join(declared.replace("%workspace%", &workspace.display().to_string()))
}

fn slashed(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn covered(workspace: &Path, dir: &Path, walked: &Walked) -> bool {
    let Ok(rel) = dir.strip_prefix(workspace) else {
        return false;
    };
    if rel.as_os_str().is_empty() {
        return true;
    }
    let under = format!("{}/", slashed(rel));
    walked
        .files
        .iter()
        .chain(&walked.inputs)
        .any(|file| file.starts_with(&under))
}

fn hits(text: &str) -> Vec<Hit> {
    let mut found = Vec::new();
    for line in text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
    {
        let mut tokens = line.split_whitespace();
        let first = tokens.next();
        if matches!(first, Some("import" | "try-import")) {
            if let Some(rc) = tokens.next() {
                found.push(Hit::Import(unquoted(rc).to_owned()));
            }
            continue;
        }
        let mut words = first.into_iter().chain(tokens);
        while let Some(token) = words.next() {
            if let Some(rest) = token.strip_prefix("--override_module") {
                let value = if rest.is_empty() {
                    words.next()
                } else {
                    rest.strip_prefix('=')
                };
                if let Some((_, path)) = value.and_then(|assign| assign.split_once('=')) {
                    found.push(Hit::Dir(unquoted(path).to_owned()));
                }
            }
            if let Some(rest) = token.strip_prefix("--bazelrc") {
                let value = if rest.is_empty() {
                    words.next()
                } else {
                    rest.strip_prefix('=')
                };
                if let Some(rc) = value {
                    found.push(Hit::Import(unquoted(rc).to_owned()));
                }
            }
            if let Some(rest) = token.strip_prefix("--registry") {
                let value = if rest.is_empty() {
                    words.next()
                } else {
                    rest.strip_prefix('=')
                };
                if let Some(path) = value.and_then(|url| unquoted(url).strip_prefix("file://")) {
                    found.push(Hit::Dir(file_path(path).to_owned()));
                }
            }
        }
    }
    found
}

fn unquoted(text: &str) -> &str {
    text.trim_matches(['"', '\''])
}

fn file_path(path: &str) -> &str {
    match path.strip_prefix('/') {
        Some(rest) if matches!(rest.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic()) => {
            rest
        }
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write_settled as write;
    use dx_testing::cli::strings;

    const ARGV: &[&str] = &["mod", "deps"];

    fn key(root: &Path, flags: &[&str]) -> Option<String> {
        ModuleScan::new(root, &[], &strings(flags)).key(&strings(ARGV))
    }

    fn outer() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-resolve-module-scan-");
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
    fn the_quality_set_is_not_part_of_the_key() {
        let scratch = outer();
        let scan = ModuleScan::new(scratch.path(), &[], &[]);
        let with = |flag: &str| scan.key(&strings(&["mod", flag, "deps"])).unwrap();
        let rust = with("--repo_env=DX_QUALITY_SET=core,rust");
        assert_eq!(with("--repo_env=DX_QUALITY_SET=core,starlark"), rust);
        assert_eq!(scan.key(&strings(ARGV)).unwrap(), rust);
        assert_ne!(with("--repo_env=OTHER=1"), rust);
    }

    #[test]
    fn module_inputs_ignore_code_and_track_everything_else() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-module-inputs-");
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(root, "pkg/BUILD.bazel", "").unwrap();
        write(root, "pkg/defs.bzl", "").unwrap();
        write(root, "pkg/a.py", "x = 1\n").unwrap();
        write(root, "pkg/Cargo.toml", "[package]\n").unwrap();
        let base = key(root, &[]).unwrap();
        for (rel, text) in [
            ("pkg/a.py", "x = 22\n"),
            ("pkg/new.rs", "fn f() {}\n"),
            ("pkg/notes.md", "# notes\n"),
        ] {
            write(root, rel, text).unwrap();
            assert_eq!(key(root, &[]).unwrap(), base, "{rel} keeps the key");
        }
        write(root, "registry/bazel_registry.json", "{}\n").unwrap();
        let registry_rc = format!(
            "common --registry=file://{}\n",
            root.join("registry").display()
        );
        for (rel, text) in [
            ("pkg/Cargo.toml", "[package]\nname = \"x\"\n"),
            ("pkg/Cargo.lock", "version = 3\n"),
            ("pkg/BUILD.bazel", "# edit\n"),
            ("pkg/defs.bzl", "# edit\n"),
            ("MODULE.bazel", "module(name = \"w\", version = \"1\")\n"),
            ("MODULE.bazel.lock", "{}\n"),
            (".bazelrc", &registry_rc),
            ("user.bazelrc", "build --jobs=3\n"),
            (".bazelversion", "9.4.0\n"),
        ] {
            let was = key(root, &[]).unwrap();
            write(root, rel, text).unwrap();
            assert_ne!(key(root, &[]).unwrap(), was, "{rel} changes the key");
        }
        let scan = ModuleScan::new(root, &[], &[]);
        assert_ne!(
            scan.key(&strings(&["other"])),
            scan.key(&strings(ARGV)),
            "the request is part of the key"
        );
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
        let body = scan(scratch.path(), &[], &[]).unwrap();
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

    #[test]
    fn an_rc_file_bazel_does_not_read_is_ignored() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-module-scan-");
        write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(
            scratch.path(),
            "fixtures/a/.bazelrc",
            "common --override_module=r=%workspace%/../../..\n",
        )
        .unwrap();
        write(
            scratch.path(),
            "fixtures/a/MODULE.bazel",
            "local_path_override(module_name = \"r\", path = \"/\")\n",
        )
        .unwrap();
        let body = scan(scratch.path(), &[], &[]).unwrap();
        assert!(!body.contains("override "), "{body}");
    }

    #[test]
    fn an_imported_rc_file_is_keyed_and_scanned_wherever_it_lives() {
        let scratch = outer();
        let e2e = scratch.path().join("e2e");
        write(scratch.path(), "MODULE.bazel", "module(name = \"rules\")\n").unwrap();
        write(&e2e, "MODULE.bazel", "module(name = \"e2e\")\n").unwrap();
        write(&e2e, ".bazelrc", "try-import %workspace%/.bazelrc.user\n").unwrap();
        let absent = key(&e2e, &[]).unwrap();
        let root = scratch.path().display().to_string();
        write(
            &e2e,
            ".bazelrc.user",
            &format!("common --override_module=rules={root}\n"),
        )
        .unwrap();
        let user = key(&e2e, &[]).unwrap();
        assert_ne!(user, absent, "a new rc file");
        write(scratch.path(), "cuda/pins.json", "{\"a\": 1}\n").unwrap();
        assert_ne!(key(&e2e, &[]).unwrap(), user, "an override in the rc file");
        let outside = dx_test_scratch::tempdir("dx-resolve-module-rc-");
        write(outside.path(), "extra.rc", "common --noenable_bzlmod\n").unwrap();
        let import = format!("import {}/extra.rc\n", outside.path().display());
        write(&e2e, ".bazelrc", &import).unwrap();
        let imported = key(&e2e, &[]).unwrap();
        write(outside.path(), "extra.rc", "common --enable_bzlmod\n").unwrap();
        assert_ne!(key(&e2e, &[]).unwrap(), imported, "an rc file outside");
    }

    #[test]
    fn a_bazelrc_startup_flag_is_an_rc_import() {
        let scratch = outer();
        let e2e = scratch.path().join("e2e");
        let outside = dx_test_scratch::tempdir("dx-resolve-module-bazelrc-");
        let rc = outside.path().join("extra.rc");
        write(outside.path(), "extra.rc", "common --noenable_bzlmod\n").unwrap();
        let startup = vec![format!("--bazelrc={}", rc.display())];
        let key = || ModuleScan::new(&e2e, &startup, &[]).key(&strings(ARGV));
        let before = key().unwrap();
        write(outside.path(), "extra.rc", "common --enable_bzlmod\n").unwrap();
        assert_ne!(key().unwrap(), before);
    }

    #[test]
    fn a_local_registry_is_part_of_the_key() {
        let scratch = outer();
        let registry = dx_test_scratch::tempdir("dx-resolve-module-registry-");
        write(registry.path(), "bazel_registry.json", "{}\n").unwrap();
        let flag = format!("--registry=file://{}", registry.path().display());
        let e2e = scratch.path().join("e2e");
        let before = key(&e2e, &[flag.as_str()]).unwrap();
        write(registry.path(), "modules/m/metadata.json", "{}\n").unwrap();
        assert_ne!(key(&e2e, &[flag.as_str()]).unwrap(), before);
    }

    #[test]
    fn convenience_links_below_an_ancestor_override_are_not_keyed() {
        let scratch = outer();
        let e2e = scratch.path().join("e2e");
        let built = dx_test_scratch::tempdir("dx-resolve-module-built-");
        write(built.path(), "out.txt", "1\n").unwrap();
        dx_os_sys_core::fs::link_dir(built.path(), &e2e.join("bazel-out")).unwrap();
        let before = key(&e2e, &[]).unwrap();
        write(built.path(), "out.txt", "22\n").unwrap();
        assert_eq!(key(&e2e, &[]).unwrap(), before, "a build output");
        write(scratch.path(), "other.txt", "x\n").unwrap();
        assert_ne!(key(&e2e, &[]).unwrap(), before, "a source");
    }
}
