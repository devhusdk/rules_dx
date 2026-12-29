use core::fmt::Display;
use core::slice;
use std::fs::{create_dir_all, read_to_string};
use std::io::{Error as IoError, ErrorKind};
use std::path::Path;

use dx_atomic_fs::path_io::{if_exists, list_reason, read_file_if_exists, read_reason};
use dx_atomic_fs::{follow_link, write_atomic, write_atomic_all};
use dx_error::{DxError, Location, line_at};
use dx_module_bazel::{ModuleFile, include_rel, load_with_includes_labeled};
use dx_path::bazel_package::PACKAGE_FILES;

use crate::AdoptError;
use crate::includes::module_include;

const MODULE_FILE: &str = "MODULE.bazel";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleEdit {
    pub new: String,
    pub old: String,
    pub path: String,
}

fn refuse(path: &str, detail: impl Display) -> AdoptError {
    refuse_at(path, DxError::failure(detail.to_string()))
}

fn refuse_at(path: &str, detail: DxError) -> AdoptError {
    AdoptError::ModulePin {
        detail,
        path: path.to_owned(),
    }
}

pub(crate) fn read_error(root: &Path, rel: &str) -> impl Fn(IoError) -> AdoptError {
    move |error| {
        let detail = read_reason(&root.join(rel), &error);
        if error.kind() == ErrorKind::InvalidData {
            parse_error(rel, None)(detail)
        } else {
            AdoptError::ReadFile {
                detail,
                path: rel.to_owned(),
            }
        }
    }
}

pub(crate) fn list_error(rel: &str) -> impl Fn(IoError) -> AdoptError {
    move |error| AdoptError::ReadFile {
        detail: list_reason(&error),
        path: rel.to_owned(),
    }
}

pub(crate) fn parse_error<E: Display>(rel: &str, line: Option<usize>) -> impl Fn(E) -> AdoptError {
    move |error| AdoptError::ParseFile {
        detail: DxError::failure(error.to_string())
            .with_location(Some(Location::new(rel).with_line(line))),
        path: rel.to_owned(),
    }
}

pub(crate) fn toml_table(rel: &str, text: &str) -> Result<toml::Table, AdoptError> {
    text.parse().map_err(|error: toml::de::Error| {
        let line = error.span().map(|span| line_at(text, span.start));
        parse_error(rel, line)(error.message())
    })
}

pub(crate) fn read_if_exists(root: &Path, rel: &str) -> Result<Option<String>, AdoptError> {
    if_exists(read_to_string(root.join(rel))).map_err(read_error(root, rel))
}

pub(crate) fn listed_text(path: &Path) -> Result<Option<String>, IoError> {
    Ok(read_file_if_exists(path)?.map(|text| String::from_utf8_lossy(&text).into_owned()))
}

pub(crate) fn read_listed(root: &Path, rel: &str) -> Result<Option<String>, AdoptError> {
    listed_text(&root.join(rel)).map_err(read_error(root, rel))
}

pub(crate) fn read_build_file(
    root: &Path,
    dir: &str,
) -> Result<Option<(String, String)>, AdoptError> {
    for name in PACKAGE_FILES {
        let rel = match dir {
            "" | "." => name.to_owned(),
            _ => format!("{dir}/{name}"),
        };
        if let Some(text) = read_listed(root, &rel)? {
            return Ok(Some((rel, text)));
        }
    }
    Ok(None)
}

#[inline]
pub fn plan_rules_dx_version(root: &Path, version: &str) -> Result<ModuleEdit, AdoptError> {
    if version.is_empty() {
        return Err(AdoptError::EmptyVersion);
    }
    let root_text = read_to_string(root.join(MODULE_FILE))
        .map_err(|error| refuse(MODULE_FILE, format!("cannot read {MODULE_FILE}: {error}")))?;
    let files = load_with_includes_labeled(&root_text, &|label: &str| module_include(root, label))
        .map_err(|error| error.into_error(|detail| refuse_at(MODULE_FILE, detail)))?;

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
                    "the rules_dx bazel_dep must be in MODULE.bazel itself, not an included file; move it there",
                ));
            }
            let new = file
                .set_bazel_dep_version("rules_dx", version)
                .map_err(|error| {
                    let place = Location::new(path.as_str()).with_line(error.line());
                    refuse_at(
                        path,
                        DxError::failure(error.to_string()).with_location(Some(place)),
                    )
                })?;
            Ok(ModuleEdit {
                new,
                old: root_text,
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
    unchanged(root, edit)?;
    let full = follow_link(root.join(&edit.path)).map_err(write_error(edit))?;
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
        let full = follow_link(root.join(&edit.path)).map_err(write_error(edit))?;
        if !edit.old.is_empty() || full.exists() {
            unchanged(root, edit)?;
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

fn unchanged(root: &Path, edit: &ModuleEdit) -> Result<(), AdoptError> {
    let current = read_to_string(root.join(&edit.path)).map_err(read_error(root, &edit.path))?;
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
    use std::fs;
    #[cfg(unix)]
    use std::fs::{Permissions, set_permissions};
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;

    use dx_test_scratch::{TempDir, tempdir, write};

    use super::*;
    use crate::loaded_deps::plan_loaded_deps;
    use crate::lock_hubs::{LockHubs, plan_lock_hubs};
    use crate::source_tree::SourceTree;
    use crate::user_patches::{UserPatches, plan_user_patches};

    type PlansNothing = fn(&SourceTree) -> Result<bool, AdoptError>;

    const PLANNERS: [(&str, PlansNothing); 3] = [
        ("loaded_deps", |tree| {
            plan_loaded_deps(tree).map(|plan| plan == LockHubs::default())
        }),
        ("lock_hubs", |tree| {
            plan_lock_hubs(tree).map(|plan| plan == LockHubs::default())
        }),
        ("user_patches", |tree| {
            plan_user_patches(tree.root()).map(|plan| plan == UserPatches::default())
        }),
    ];

    const DEP: &str = "bazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

    fn fixture(files: &[(&str, &str)]) -> TempDir {
        let dir = tempdir("module_pin");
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

    #[cfg(unix)]
    #[test]
    fn a_symlinked_module_file_stays_a_symlink() {
        type Write = fn(&Path, &ModuleEdit) -> Result<(), AdoptError>;
        let writes: [Write; 2] = [write_module_edit, write_edit_or_create];
        for write_edit in writes {
            let dir = fixture(&[("shared/MODULE.bazel", DEP)]);
            let link = dir.path().join(MODULE_FILE);
            std::os::unix::fs::symlink("shared/MODULE.bazel", &link).expect("link");
            let edit = plan_rules_dx_version(dir.path(), "2.0.0").expect("plan");
            write_edit(dir.path(), &edit).expect("write");
            assert!(fs::symlink_metadata(&link).expect("meta").is_symlink());
            let real = dir.path().join("shared/MODULE.bazel");
            assert_eq!(read_to_string(real).expect("read"), edit.new);
        }
    }

    #[test]
    fn only_an_absent_file_reads_as_none() {
        let dir = fixture(&[("text", "a\n")]);
        let root = dir.path();
        fs::write(root.join("latin1"), b"caf\xe9").expect("latin1");
        create_dir_all(root.join("folder")).expect("folder");
        for (rel, want) in [
            ("text", Some("a\n")),
            ("absent", None),
            ("text/below", None),
        ] {
            for read in [read_if_exists(root, rel), read_listed(root, rel)] {
                assert_eq!(read.expect(rel).as_deref(), want, "{rel}");
            }
        }
        for (rel, listed) in [("latin1", Some("caf\u{fffd}")), ("folder", None)] {
            let error = read_if_exists(root, rel).expect_err(rel);
            let blamed = match error {
                AdoptError::ParseFile { ref path, .. } if rel == "latin1" => path,
                AdoptError::ReadFile { ref path, .. } if rel == "folder" => path,
                other => panic!("{rel}: {other:?}"),
            };
            assert_eq!(blamed, rel);
            assert_eq!(
                read_listed(root, rel).expect(rel).as_deref(),
                listed,
                "{rel}"
            );
        }
    }

    #[test]
    fn planners_skip_an_absent_module_file_and_report_an_unreadable_one() {
        let absent = fixture(&[]);
        let latin1 = fixture(&[]);
        fs::write(
            latin1.path().join(MODULE_FILE),
            b"# caf\xe9\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n",
        )
        .expect("latin1");
        let folder = fixture(&[]);
        create_dir_all(folder.path().join(MODULE_FILE)).expect("folder");
        for (name, plans_nothing) in PLANNERS {
            let run = |dir: &TempDir| plans_nothing(&SourceTree::changing(dir.path()));
            assert_eq!(run(&absent), Ok(true), "{name}");
            let unparsed = run(&latin1).expect_err(name);
            assert!(
                matches!(unparsed, AdoptError::ParseFile { ref path, .. } if path == MODULE_FILE),
                "{name}: {unparsed}"
            );
            let unread = run(&folder).expect_err(name);
            assert!(
                matches!(unread, AdoptError::ReadFile { ref path, .. } if path == MODULE_FILE),
                "{name}: {unread}"
            );
        }
    }

    #[test]
    fn edits_only_the_version_in_every_layout() {
        for text in [
            DEP,
            "bazel_dep(\n    name = \"rules_dx\",\n    version = \"1.0.0\",\n)\n",
            "bazel_dep(\r\n\tversion = \"1.0.0\",  # the pin\r\n\tname = \"rules_dx\",\r\n)\r\n",
            "bazel_dep(name = 'rules_dx', version = '1.0.0', repo_name = 'dx')\n",
            "# bazel_dep(name = \"rules_dx\", version = \"0.9.0\")\nmodule(name = \"app\")   # trailing\n\nbazel_dep(\n    name = \"rules_dx\",\n    # keep\n    version = \"1.0.0\",\n    dev_dependency = True,\n)\nbazel_dep(name = \"other\", version = \"3.0.0\")\n",
        ] {
            let edit = plan(&[("MODULE.bazel", text)]).expect(text);
            assert_eq!(edit.path, "MODULE.bazel");
            assert_eq!(edit.old, text);
            assert_eq!(edit.new, text.replace("1.0.0", "2.0.0"));
        }
    }

    #[test]
    fn refuses_the_dep_in_an_included_file() {
        let root = "include(\"//tools:dx.MODULE.bazel\")\n";
        let err =
            plan(&[("MODULE.bazel", root), ("tools/dx.MODULE.bazel", DEP)]).expect_err("refused");
        assert!(err.to_string().contains("MODULE.bazel itself"), "{err}");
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
        let dir = tempdir("module_pin_empty");
        write(dir.path(), "MODULE.bazel", DEP).unwrap();
        assert_eq!(
            plan_rules_dx_version(dir.path(), ""),
            Err(AdoptError::EmptyVersion)
        );
    }

    #[test]
    fn writes_the_plan_and_rejects_a_stale_one() {
        let dir = tempdir("module_pin_write");
        write(dir.path(), "MODULE.bazel", DEP).unwrap();
        let edit = plan_rules_dx_version(dir.path(), "2.0.0").expect("plan");
        write_module_edit(dir.path(), &edit).expect("write");
        let text = read_to_string(dir.path().join("MODULE.bazel")).expect("read");
        assert_eq!(text, edit.new);
        let err = write_module_edit(dir.path(), &edit).expect_err("stale");
        assert!(err.to_string().contains("changed since"), "{err}");
    }

    #[test]
    fn several_edits_are_written_and_a_refused_one_stops_all_before_the_first_write() {
        let edit = |path: &str, old: &str| ModuleEdit {
            new: "new\n".to_owned(),
            old: old.to_owned(),
            path: path.to_owned(),
        };
        let accepted = fixture(&[(MODULE_FILE, DEP), ("empty", "")]);
        let edits = [
            edit(MODULE_FILE, DEP),
            edit("empty", ""),
            edit("tools/patches/created", ""),
        ];
        write_edits_or_create(accepted.path(), &edits).expect("written");
        for written in &edits {
            let text = read_to_string(accepted.path().join(&written.path)).expect("read");
            assert_eq!(text, "new\n", "{}", written.path);
        }
        for (late, reason) in [
            (edit("mine", "old\n"), "changed since the edit was planned"),
            (edit("mine", ""), "changed since the edit was planned"),
            (edit("absent", "old\n"), "read absent: "),
            (edit("folder", ""), "read folder: "),
            (edit("mine/below", ""), "write mine/below: "),
        ] {
            let refused = fixture(&[(MODULE_FILE, DEP), ("mine", "mine\n"), ("folder/kept", "")]);
            let error = write_edits_or_create(refused.path(), &[edit(MODULE_FILE, DEP), late])
                .expect_err(reason)
                .to_string();
            assert!(error.contains(reason), "{reason}: {error}");
            for (rel, text) in [(MODULE_FILE, DEP), ("mine", "mine\n")] {
                assert_eq!(
                    read_to_string(refused.path().join(rel)).expect(rel),
                    text,
                    "{reason}"
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_write_leaves_module_bazel_unchanged() {
        let dir = tempdir("module_pin_failed_write");
        write(dir.path(), "MODULE.bazel", DEP).unwrap();
        let edit = plan_rules_dx_version(dir.path(), "2.0.0").expect("plan");
        let root = dir.path();
        set_permissions(root, Permissions::from_mode(0o555)).expect("chmod");
        dx_test_scratch::obey_permissions();
        let result = write_module_edit(root, &edit);
        set_permissions(root, Permissions::from_mode(0o755)).expect("chmod");
        let text = read_to_string(root.join("MODULE.bazel")).expect("read");
        assert!(
            result.is_err(),
            "write into a read-only directory must fail"
        );
        assert_eq!(text, DEP);
    }
}
