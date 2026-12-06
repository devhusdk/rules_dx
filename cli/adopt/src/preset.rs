use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use dx_atomic_fs::write_atomic;
use dx_module_bazel::rules_dx_repo;
use dx_preset::PresetError;
use dx_process_core::capture::{DEFAULT_TIMEOUT, git, run_checked};

use crate::Ownership;
use crate::build_output::IGNORE_LINES;
use crate::error::AdoptError;
use crate::preset_fragment::{
    ImportState, PRESET_FILE, import_line, import_state, owned_collisions_in_content,
    prepend_import, render,
};
use crate::scaffold::{Applied, scaffold_dest_within_root, with_header};
use crate::status::old_pin_note;

/// Bazelrc file name.
pub const BAZELRC: &str = ".bazelrc";

/// Gitignore file name.
pub const GITIGNORE: &str = ".gitignore";

/// Preset state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresetState {
    /// Collisions.
    pub collisions: Vec<String>,
    /// Ignore text.
    pub ignore_text: Option<String>,
    /// Import.
    pub import: ImportState,
    /// Rc exists.
    pub rc_exists: bool,
    /// Rc symlink.
    pub rc_symlink: bool,
    /// Rc text.
    pub rc_text: String,
}

impl PresetState {
    /// Notes.
    #[must_use]
    #[inline]
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.import == ImportState::Absent {
            if self.rc_symlink {
                notes.push(format!(
                    "{BAZELRC} is a symlink; add this import yourself: {}",
                    import_line()
                ));
            } else if !self.collisions.is_empty() {
                let collision = PresetError::OwnedCollision {
                    lines: self.collisions.join(", "),
                };
                notes.push(format!("{collision}; preset import not added"));
            }
        }
        notes
    }

    /// Will import.
    #[must_use]
    #[inline]
    pub fn will_import(&self) -> bool {
        self.import == ImportState::Absent && !self.rc_symlink && self.collisions.is_empty()
    }
}

/// Preset drift.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PresetDrift {
    /// Missing.
    pub missing: Vec<String>,
    /// Other.
    pub other: Vec<String>,
    /// Stale.
    pub stale: Vec<String>,
}

/// Preset paths.
#[must_use]
#[inline]
pub fn preset_paths() -> Vec<String> {
    vec![
        BAZELRC.to_owned(),
        GITIGNORE.to_owned(),
        PRESET_FILE.to_owned(),
    ]
}

/// Preset files.
#[must_use]
#[inline]
pub fn preset_files() -> Vec<(String, String)> {
    vec![
        (
            BAZELRC.to_owned(),
            with_header(Ownership::Lines, BAZELRC, &format!("{}\n", import_line())),
        ),
        (
            GITIGNORE.to_owned(),
            with_header(
                Ownership::Lines,
                GITIGNORE,
                &format!("{}\n", IGNORE_LINES.join("\n")),
            ),
        ),
    ]
}

fn read_text(path: &Path, rel: &str) -> Result<Option<String>, AdoptError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(AdoptError::ReadFile {
            detail: err.to_string(),
            path: rel.to_owned(),
        }),
    }
}

/// Inspect preset.
#[inline]
pub fn inspect_preset(root: &Path) -> Result<PresetState, AdoptError> {
    let rc_path = root.join(BAZELRC);
    let rc_symlink = fs::symlink_metadata(&rc_path).is_ok_and(|meta| meta.file_type().is_symlink());
    let text = read_text(&rc_path, BAZELRC)?;
    let rc_exists = text.is_some();
    let rc_text = text.unwrap_or_default();
    let ignore_text = ignore_with_missing(read_text(&root.join(GITIGNORE), GITIGNORE)?);
    let repo = rules_dx_repo(root);
    Ok(PresetState {
        collisions: owned_collisions_in_content(&rc_text, &render(&repo)),
        ignore_text,
        import: import_state(&rc_text),
        rc_exists,
        rc_symlink,
        rc_text,
    })
}

fn ignores(lines: &[&str], entry: &str) -> bool {
    let entry_is_dir = entry.ends_with('/');
    let bare_entry = entry.trim_matches('/');
    lines.iter().any(|raw| {
        let trimmed = raw.trim();
        let dir_only = trimmed.ends_with('/');
        let line = trimmed.trim_matches('/');
        !line.is_empty()
            && ((bare_entry == line && (entry_is_dir || !dir_only))
                || bare_entry
                    .strip_prefix(line)
                    .is_some_and(|rest| rest.starts_with('/')))
    })
}

fn ignore_with_missing(existing: Option<String>) -> Option<String> {
    let new_file = existing.is_none();
    let mut text = existing.unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let missing: Vec<&str> = IGNORE_LINES
        .into_iter()
        .filter(|entry| !ignores(&lines, entry))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if new_file {
        text = with_header(Ownership::Lines, GITIGNORE, "");
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(eol);
    }
    for entry in missing {
        text.push_str(entry);
        text.push_str(eol);
    }
    Some(text)
}

fn preset_tracked(root: &Path) -> bool {
    run_checked(
        git(root).args(["ls-files", "--", PRESET_FILE]),
        DEFAULT_TIMEOUT,
    )
    .is_ok_and(|out| !out.stdout.is_empty())
}

fn tracked_note() -> String {
    format!(
        "{PRESET_FILE} is committed; run `git rm --cached -r {PRESET_FILE}` to stop tracking it"
    )
}

fn write(root: &Path, rel: &str, content: &str) -> Result<PathBuf, AdoptError> {
    let dest = scaffold_dest_within_root(root, rel)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| AdoptError::CreateParent {
            detail: err.to_string(),
            parent: parent.display().to_string(),
        })?;
    }
    write_atomic(&dest, content.as_bytes()).map_err(|err| AdoptError::WriteFile {
        detail: err.to_string(),
        path: dest.display().to_string(),
    })?;
    Ok(dest)
}

/// Preflight preset.
#[inline]
pub fn preflight_preset(root: &Path) -> Result<(), AdoptError> {
    drop(inspect_preset(root)?);
    drop(scaffold_dest_within_root(root, BAZELRC)?);
    drop(scaffold_dest_within_root(root, GITIGNORE)?);
    Ok(())
}

/// Write preset.
#[inline]
pub fn write_preset(
    root: &Path,
    applied: &mut Applied,
    notes: &mut Vec<String>,
) -> Result<(), AdoptError> {
    let state = inspect_preset(root)?;
    notes.extend(state.notes());
    if state.will_import() {
        let pin = fs::read_to_string(root.join(".bazelversion")).unwrap_or_default();
        notes.extend(old_pin_note(&pin));
        let mut text = prepend_import(&state.rc_text);
        if !state.rc_exists {
            text = with_header(Ownership::Lines, BAZELRC, &text);
        }
        drop(write(root, BAZELRC, &text)?);
        applied.wrote.push(BAZELRC.to_owned());
    }
    if let Some(text) = state.ignore_text.as_ref() {
        drop(write(root, GITIGNORE, text)?);
        applied.wrote.push(GITIGNORE.to_owned());
    }
    if preset_tracked(root) {
        notes.push(tracked_note());
    }
    Ok(())
}

/// Preset drift.
#[must_use]
#[inline]
pub fn preset_drift(root: &Path) -> PresetDrift {
    let mut drift = PresetDrift::default();
    let state = match inspect_preset(root) {
        Ok(state) => state,
        Err(error) => {
            drift.other.push(error.to_string());
            return drift;
        }
    };
    drift.other.extend(state.notes());
    if state.will_import() {
        if state.rc_exists {
            drift.stale.push(BAZELRC.to_owned());
        } else {
            drift.missing.push(BAZELRC.to_owned());
        }
    }
    if state.ignore_text.is_some() {
        drift.stale.push(GITIGNORE.to_owned());
    }
    if preset_tracked(root) {
        drift.other.push(tracked_note());
    }
    drift
}

#[cfg(test)]
mod tests {
    use std::fs;
    #[cfg(unix)]
    use std::path::PathBuf;

    use dx_preset::IMPORT_COMMENT;
    use dx_test_scratch::{git, scratch as temp_scratch};

    use super::*;

    #[test]
    fn preset_files_are_the_rc_and_the_ignore_file() {
        let files: Vec<String> = preset_files().into_iter().map(|(path, _)| path).collect();
        assert_eq!(files, [BAZELRC, GITIGNORE]);
        assert!(preset_files().iter().all(|entry| {
            let content = &entry.1;
            !content.is_empty()
        }));
    }

    fn apply(root: &Path) -> (Vec<String>, Vec<String>) {
        let (mut applied, mut notes) = (Applied::default(), Vec::new());
        write_preset(root, &mut applied, &mut notes).expect("write");
        (applied.wrote, notes)
    }

    #[test]
    fn empty_dir_gets_the_import_then_nothing() {
        let scratch = temp_scratch("dx-preset-empty-").unwrap();
        let root = scratch.path();
        let (first_wrote, first_notes) = apply(root);
        assert_eq!(first_wrote, [BAZELRC, GITIGNORE]);
        assert_eq!(first_notes, Vec::<String>::new());
        assert_eq!(preset_drift(root), PresetDrift::default());
        let (wrote, notes) = apply(root);
        assert!(wrote.is_empty() && notes.is_empty(), "{wrote:?} {notes:?}");
    }

    #[test]
    fn existing_bazelrc_keeps_its_bytes_below_the_block() {
        let scratch = temp_scratch("dx-preset-rc-").unwrap();
        let root = scratch.path();
        fs::write(root.join(".bazelrc"), "build --jobs=2\r\n").expect("rc");
        drop(apply(root));
        let text = fs::read_to_string(root.join(".bazelrc")).expect("read");
        assert!(
            text.ends_with("\r\n\r\nbuild --jobs=2\r\n\r\ntry-import %workspace%/user.bazelrc\r\n"),
            "{text:?}"
        );
        assert!(text.starts_with(IMPORT_COMMENT));
    }

    #[test]
    fn telemetry_opt_out_still_gets_imports() {
        let scratch = temp_scratch("dx-preset-telemetry-").unwrap();
        let root = scratch.path();
        fs::write(root.join(".bazelrc"), "common --repo_env=DO_NOT_TRACK=1\n").expect("rc");
        let (wrote, _) = apply(root);
        assert_ne!(wrote, Vec::<String>::new());
        let text = fs::read_to_string(root.join(".bazelrc")).expect("read");
        assert!(text.starts_with(IMPORT_COMMENT), "{text:?}");
    }

    #[test]
    fn collision_and_symlinked_rc_add_no_import() {
        let scratch = temp_scratch("dx-preset-collide-").unwrap();
        let root = scratch.path();
        fs::write(root.join(".bazelrc"), "build --verbose_failures\n").expect("rc");
        let (first_wrote, first_notes) = apply(root);
        assert_eq!(first_wrote, [GITIGNORE.to_owned()]);
        assert!(
            first_notes[0].contains("duplicates preset lines"),
            "{first_notes:?}"
        );
        assert_eq!(
            fs::read_to_string(root.join(".bazelrc")).expect("read"),
            "build --verbose_failures\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let other = tempdir_sibling(root);
            fs::write(&other, "").expect("target");
            fs::remove_file(root.join(".bazelrc")).expect("rm");
            symlink(&other, root.join(".bazelrc")).expect("link");
            let (linked_wrote, linked_notes) = apply(root);
            assert_eq!(linked_wrote, Vec::<String>::new());
            assert!(linked_notes[0].contains("symlink"), "{linked_notes:?}");
        }
    }

    #[cfg(unix)]
    fn tempdir_sibling(root: &Path) -> PathBuf {
        root.join("real.bazelrc")
    }

    #[test]
    fn commented_import_opts_out_and_a_deleted_one_comes_back() {
        let scratch = temp_scratch("dx-preset-optout-").unwrap();
        let root = scratch.path();
        drop(apply(root));
        let import = import_line();
        let rc = fs::read_to_string(root.join(".bazelrc")).expect("rc");
        fs::write(
            root.join(".bazelrc"),
            rc.replace(&import, &format!("# {import}")),
        )
        .expect("comment");
        assert_eq!(preset_drift(root), PresetDrift::default());
        assert_eq!(apply(root).0, Vec::<String>::new());
        fs::write(
            root.join(".bazelrc"),
            rc.replace(&format!("{import}\n"), ""),
        )
        .expect("delete");
        assert_eq!(preset_drift(root).stale, [BAZELRC]);
        assert_eq!(apply(root).0, [BAZELRC]);
        assert_eq!(
            import_state(&fs::read_to_string(root.join(".bazelrc")).expect("rc")),
            ImportState::Active
        );
    }

    #[test]
    fn wiring_appends_the_missing_ignore_lines() {
        let scratch = temp_scratch("dx-preset-ignore-").unwrap();
        let root = scratch.path();
        fs::write(root.join(".bazelrc"), "build --jobs=2\n").expect("rc");
        fs::write(root.join(".gitignore"), "target/\nmine.log").expect("ignore");
        assert_eq!(preset_drift(root).stale, vec![BAZELRC, GITIGNORE]);
        let (wrote, _) = apply(root);
        assert_eq!(wrote, [BAZELRC, GITIGNORE]);
        let ignore = fs::read_to_string(root.join(".gitignore")).expect("ignore");
        let mut added = String::new();
        for line in &IGNORE_LINES[1..] {
            added = format!("{added}{line}\n");
        }
        assert_eq!(ignore, format!("target/\nmine.log\n{added}"));
        assert_eq!(preset_drift(root), PresetDrift::default());
        assert_eq!(apply(root).0, Vec::<String>::new());
    }

    #[test]
    fn target_only_gitignore_gains_every_other_line() {
        let text = ignore_with_missing(Some("target/\n".to_owned())).expect("missing");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "target/");
        assert_eq!(lines[1..], IGNORE_LINES[1..]);
        assert_eq!(ignore_with_missing(Some(text)), None);
    }

    #[test]
    fn an_equal_or_ancestor_line_ignores_the_entry() {
        let cases = [
            (".dx/", "/.dx/bazelrc", true),
            ("/.dx", "/.dx/bazelrc", true),
            ("/.dx/bazelrc", "/.dx/bazelrc", true),
            (".dx/bazelrc", "/.dx/bazelrc", true),
            ("/.dx/bazelrc/", "/.dx/bazelrc", false),
            ("/.dx/local", "/.dx/local/", true),
            ("/.dx/local/", "/.dx/local/", true),
            ("bazel-*", "/bazel-*", true),
            ("dx/", "/.dx/bazelrc", false),
            (".dx/bazel", "/.dx/bazelrc", false),
            ("!.dx/", "/.dx/bazelrc", false),
            ("# /.dx/bazelrc", "/.dx/bazelrc", false),
        ];
        for (line, entry, ignored) in cases {
            assert_eq!(ignores(&[line], entry), ignored, "{line} {entry}");
        }
        assert_eq!(
            ignore_with_missing(None).expect("all").lines().count(),
            IGNORE_LINES.len() + 1
        );
    }

    #[test]
    fn a_tracked_preset_gets_the_git_rm_note() {
        let scratch = temp_scratch("dx-preset-tracked-").unwrap();
        let root = scratch.path().join("repo");
        fs::create_dir_all(&root).expect("dir");
        git(&root, scratch.path(), &["init", "-q"]).unwrap();
        drop(apply(&root));
        drop(write(&root, PRESET_FILE, "build --jobs=2\n").expect("preset"));
        git(&root, scratch.path(), &["add", "-f", PRESET_FILE]).unwrap();
        assert!(preset_drift(&root).other.contains(&tracked_note()));
        assert!(apply(&root).1.contains(&tracked_note()));
    }
}
