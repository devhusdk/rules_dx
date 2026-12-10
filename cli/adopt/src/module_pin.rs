use core::fmt::Display;
use core::slice;
use std::fs::{create_dir_all, read_to_string};
use std::io::Error as IoError;
use std::path::Path;

use dx_atomic_fs::{write_atomic, write_atomic_all};
use dx_error::DxError;
use dx_module_bazel::{ModuleFile, include_rel, load_with_includes_labeled};

use crate::AdoptError;

const MODULE_FILE: &str = "MODULE.bazel";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleEdit {
    pub new: String,
    pub old: String,
    pub path: String,
}

fn refuse(path: &str, detail: impl Display) -> AdoptError {
    AdoptError::ModulePin {
        path: path.to_owned(),
        detail: detail.to_string(),
    }
}

fn is_one_line_dep(line: &str) -> bool {
    line.trim_end()
        .strip_prefix("bazel_dep(name = \"rules_dx\", version = \"")
        .and_then(|rest| rest.strip_suffix("\")"))
        .is_some_and(|version| !version.contains('"'))
}

#[inline]
pub fn plan_rules_dx_version(root: &Path, version: &str) -> Result<ModuleEdit, AdoptError> {
    if version.is_empty() {
        return Err(AdoptError::EmptyVersion);
    }
    let read = |rel: &str| {
        read_to_string(root.join(rel)).map_err(|error| format!("cannot read {rel}: {error}"))
    };
    let root_text = read(MODULE_FILE).map_err(|detail| refuse(MODULE_FILE, detail))?;
    let read_include = |label: &str| -> Result<String, DxError> {
        let rel = include_rel("", label).map_err(DxError::failure)?;
        read(&rel).map_err(DxError::failure)
    };
    let files = load_with_includes_labeled(&root_text, &read_include)
        .map_err(|detail| refuse(MODULE_FILE, detail))?;

    let mut found: Vec<(String, &ModuleFile)> = Vec::new();
    for (label, file) in files.iter().map(|entry| (&entry.0, &entry.1)) {
        let path = match label.as_ref() {
            None => MODULE_FILE.to_owned(),
            Some(include) => {
                include_rel("", include).map_err(|detail| refuse(MODULE_FILE, detail))?
            }
        };
        let count = file
            .calls()
            .iter()
            .filter(|call| call.name == "bazel_dep" && call.str("name") == Some("rules_dx"))
            .count();
        for _ in 0..count {
            found.push((path.clone(), file));
        }
    }
    match found.first() {
        None => Err(refuse(
            MODULE_FILE,
            "no bazel_dep(name = \"rules_dx\") in it or its includes",
        )),
        Some(entry) if found.len() == 1 => {
            let path = &entry.0;
            let file = entry.1;
            if path != MODULE_FILE {
                return Err(refuse(
                    path,
                    "the rules_dx bazel_dep must be in MODULE.bazel itself, not an included file; move it to one line in the root MODULE.bazel",
                ));
            }
            let new = file
                .set_bazel_dep_version("rules_dx", version)
                .map_err(|error| refuse(path, error))?;
            let old = read(path).map_err(|detail| refuse(path, detail))?;
            if !old.lines().any(is_one_line_dep) {
                return Err(refuse(
                    path,
                    "the rules_dx bazel_dep must be one line in the root MODULE.bazel: bazel_dep(name = \"rules_dx\", version = \"...\")",
                ));
            }
            Ok(ModuleEdit {
                new,
                old,
                path: path.clone(),
            })
        }
        Some(_) => {
            let mut paths: Vec<&str> = found.iter().map(|entry| entry.0.as_str()).collect();
            paths.dedup();
            Err(refuse(
                MODULE_FILE,
                format!(
                    "{} bazel_dep(name = \"rules_dx\") calls, in {}",
                    found.len(),
                    paths.join(", ")
                ),
            ))
        }
    }
}

#[inline]
pub fn write_module_edit(root: &Path, edit: &ModuleEdit) -> Result<(), AdoptError> {
    let full = root.join(&edit.path);
    unchanged(&full, edit)?;
    write_atomic(&full, edit.new.as_bytes()).map_err(write_error(edit))
}

#[inline]
pub fn write_edit_or_create(root: &Path, edit: &ModuleEdit) -> Result<(), AdoptError> {
    write_edits_or_create(root, slice::from_ref(edit))
}

#[inline]
pub fn write_edits_or_create(root: &Path, edits: &[ModuleEdit]) -> Result<(), AdoptError> {
    let mut fulls = Vec::with_capacity(edits.len());
    for edit in edits {
        let full = root.join(&edit.path);
        if !edit.old.is_empty() || full.exists() {
            unchanged(&full, edit)?;
        } else if let Some(parent) = full.parent() {
            create_dir_all(parent).map_err(write_error(edit))?;
        }
        fulls.push(full);
    }
    let files: Vec<(&Path, &[u8])> = fulls
        .iter()
        .zip(edits)
        .map(|(full, edit)| (full.as_path(), edit.new.as_bytes()))
        .collect();
    write_atomic_all(&files).map_err(|(path, error)| {
        let failed = fulls
            .iter()
            .position(|full| *full == path)
            .and_then(|index| edits.get(index));
        AdoptError::WriteFile {
            path: failed.map_or_else(|| path.display().to_string(), |edit| edit.path.clone()),
            detail: error.to_string(),
        }
    })
}

fn unchanged(full: &Path, edit: &ModuleEdit) -> Result<(), AdoptError> {
    let current = read_to_string(full).map_err(|error| AdoptError::ReadFile {
        path: edit.path.clone(),
        detail: error.to_string(),
    })?;
    if current == edit.old {
        Ok(())
    } else {
        Err(refuse(&edit.path, "changed since the edit was planned"))
    }
}

fn write_error(edit: &ModuleEdit) -> impl Fn(IoError) -> AdoptError + '_ {
    move |error| AdoptError::WriteFile {
        path: edit.path.clone(),
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::fs::{Permissions, set_permissions};
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;

    use dx_test_scratch::{TempDir, scratch, write};

    use super::*;

    const DEP: &str = "bazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

    fn fixture(files: &[(&str, &str)]) -> TempDir {
        let dir = scratch("module_pin").unwrap();
        for &(rel, text) in files {
            write(dir.path(), rel, text).unwrap();
        }
        dir
    }

    fn plan(files: &[(&str, &str)]) -> Result<ModuleEdit, AdoptError> {
        let dir = fixture(files);
        plan_rules_dx_version(dir.path(), "2.0.0")
    }

    fn message(result: Result<ModuleEdit, AdoptError>) -> String {
        result.expect_err("refused").to_string()
    }

    #[test]
    fn edits_the_dep_in_module_bazel() {
        let edit = plan(&[("MODULE.bazel", DEP)]).expect("plan");
        assert_eq!(edit.path, "MODULE.bazel");
        assert_eq!(edit.old, DEP);
        assert_eq!(edit.new, DEP.replace("1.0.0", "2.0.0"));
    }

    #[test]
    fn refuses_the_dep_in_an_included_file() {
        let root = "include(\"//tools:dx.MODULE.bazel\")\n";
        let err =
            plan(&[("MODULE.bazel", root), ("tools/dx.MODULE.bazel", DEP)]).expect_err("refused");
        assert!(err.to_string().contains("MODULE.bazel itself"), "{err}");
        assert!(err.to_string().contains("one line"), "{err}");
    }

    #[test]
    fn refuses_without_a_dep() {
        let msg = message(plan(&[("MODULE.bazel", "module(name = \"app\")\n")]));
        assert!(
            msg.contains("MODULE.bazel") && msg.contains("no bazel_dep"),
            "{msg}"
        );
    }

    #[test]
    fn refuses_two_deps_in_one_file() {
        let text = format!("{DEP}{DEP}");
        let msg = message(plan(&[("MODULE.bazel", &text)]));
        assert!(msg.contains("2 bazel_dep"), "{msg}");
    }

    #[test]
    fn refuses_one_dep_in_each_of_two_files() {
        let root = format!("include(\"//:more.MODULE.bazel\")\n{DEP}");
        let msg = message(plan(&[("MODULE.bazel", &root), ("more.MODULE.bazel", DEP)]));
        assert!(
            msg.contains("2 bazel_dep") && msg.contains("more.MODULE.bazel"),
            "{msg}"
        );
    }

    #[test]
    fn refuses_a_computed_version() {
        let text = "V = \"1.0.0\"\nbazel_dep(name = \"rules_dx\", version = V)\n";
        let msg = message(plan(&[("MODULE.bazel", text)]));
        assert!(msg.contains("MODULE.bazel"), "{msg}");
    }

    #[test]
    fn refuses_an_empty_version() {
        let dir = scratch("module_pin_empty").unwrap();
        write(dir.path(), "MODULE.bazel", DEP).unwrap();
        assert_eq!(
            plan_rules_dx_version(dir.path(), ""),
            Err(AdoptError::EmptyVersion)
        );
    }

    #[test]
    fn refuses_a_multi_line_dep() {
        let text = "bazel_dep(\n    name = \"rules_dx\",\n    version = \"1.0.0\",\n)\n";
        let err = plan(&[("MODULE.bazel", text)]).expect_err("refused");
        assert!(err.to_string().contains("one line"), "{err}");
    }

    #[test]
    fn keeps_comments_and_formatting() {
        let text = "# top\nmodule(name = \"app\")   # trailing\n\n# pin\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n\nbazel_dep(name = \"other\", version = \"1.0.0\")\n";
        let edit = plan(&[("MODULE.bazel", text)]).expect("plan");
        assert_eq!(edit.new, text.replacen("\"1.0.0\"", "\"2.0.0\"", 1));
    }

    #[test]
    fn writes_the_plan_and_rejects_a_stale_one() {
        let dir = scratch("module_pin_write").unwrap();
        write(dir.path(), "MODULE.bazel", DEP).unwrap();
        let edit = plan_rules_dx_version(dir.path(), "2.0.0").expect("plan");
        write_module_edit(dir.path(), &edit).expect("write");
        let text = read_to_string(dir.path().join("MODULE.bazel")).expect("read");
        assert_eq!(text, edit.new);
        let err = write_module_edit(dir.path(), &edit).expect_err("stale");
        assert!(err.to_string().contains("changed since"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_write_leaves_module_bazel_unchanged() {
        let dir = scratch("module_pin_failed_write").unwrap();
        write(dir.path(), "MODULE.bazel", DEP).unwrap();
        let edit = plan_rules_dx_version(dir.path(), "2.0.0").expect("plan");
        let root = dir.path();
        set_permissions(root, Permissions::from_mode(0o555)).expect("chmod");
        let result = write_module_edit(root, &edit);
        set_permissions(root, Permissions::from_mode(0o755)).expect("chmod");
        let text = read_to_string(root.join("MODULE.bazel")).expect("read");
        if dx_test_scratch::running_as_root() {
            result.expect("root writes through the mode");
            assert_eq!(text, edit.new);
            return;
        }
        assert!(
            result.is_err(),
            "write into a read-only directory must fail"
        );
        assert_eq!(text, DEP);
    }
}
