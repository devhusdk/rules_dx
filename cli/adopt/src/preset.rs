use std::path::{Path, PathBuf};

use crate::Ownership;
use crate::build_output::IGNORE_LINES;
use crate::error::AdoptError;
use crate::preset_fragment::{
    ImportState, PRESET_FILE, import_line, import_state, owned_collisions_in_content,
    prepend_import, render,
};
use crate::scaffold::{Applied, scaffold_dest_within_root, with_header};

pub const BAZELRC: &str = ".bazelrc";

pub const GITIGNORE: &str = ".gitignore";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresetState {
    pub rc_text: String,
    pub rc_exists: bool,
    pub rc_symlink: bool,
    pub ignore_text: Option<String>,
    pub collisions: Vec<String>,
    pub import: ImportState,
}

impl PresetState {
    #[must_use]
    pub fn will_import(&self) -> bool {
        self.import == ImportState::Absent && !self.rc_symlink && self.collisions.is_empty()
    }

    #[must_use]
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.import == ImportState::Absent {
            if self.rc_symlink {
                notes.push(format!(
                    "{BAZELRC} is a symlink; add this import yourself: {}",
                    import_line()
                ));
            } else if !self.collisions.is_empty() {
                let collision = dx_preset::PresetError::OwnedCollision {
                    lines: self.collisions.join(", "),
                };
                notes.push(format!("{collision}; preset import not added"));
            }
        }
        notes
    }
}

#[must_use]
pub fn preset_paths() -> Vec<String> {
    vec![
        BAZELRC.to_owned(),
        GITIGNORE.to_owned(),
        PRESET_FILE.to_owned(),
    ]
}

#[must_use]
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
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AdoptError::ReadFile {
            path: rel.to_owned(),
            detail: e.to_string(),
        }),
    }
}

pub fn inspect_preset(root: &Path) -> Result<PresetState, AdoptError> {
    let rc_path = root.join(BAZELRC);
    let rc_symlink = std::fs::symlink_metadata(&rc_path).is_ok_and(|m| m.file_type().is_symlink());
    let text = read_text(&rc_path, BAZELRC)?;
    let rc_exists = text.is_some();
    let rc_text = text.unwrap_or_default();
    let ignore_text = ignore_with_missing(read_text(&root.join(GITIGNORE), GITIGNORE)?);
    let repo = dx_module_bazel::rules_dx_repo(root);
    Ok(PresetState {
        collisions: owned_collisions_in_content(&rc_text, &render(&repo)),
        import: import_state(&rc_text),
        rc_text,
        rc_exists,
        rc_symlink,
        ignore_text,
    })
}

fn ignores(lines: &[&str], entry: &str) -> bool {
    let entry_is_dir = entry.ends_with('/');
    let entry = entry.trim_matches('/');
    lines.iter().any(|line| {
        let line = line.trim();
        let dir_only = line.ends_with('/');
        let line = line.trim_matches('/');
        !line.is_empty()
            && ((entry == line && (entry_is_dir || !dir_only))
                || entry
                    .strip_prefix(line)
                    .is_some_and(|rest| rest.starts_with('/')))
    })
}

fn ignore_with_missing(text: Option<String>) -> Option<String> {
    let new_file = text.is_none();
    let mut text = text.unwrap_or_default();
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut migrated = false;
    for entry in IGNORE_LINES.iter().filter(|entry| !entry.ends_with('/')) {
        let dir_only = format!("{entry}/");
        for line in &mut lines {
            if line.trim() == dir_only {
                *line = (*entry).to_owned();
                migrated = true;
            }
        }
    }
    if migrated {
        text = lines.iter().map(|line| format!("{line}{eol}")).collect();
    }
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let missing: Vec<&str> = IGNORE_LINES
        .into_iter()
        .filter(|entry| !ignores(&lines, entry))
        .collect();
    if missing.is_empty() {
        return migrated.then_some(text);
    }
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
    dx_process::capture::run_checked(
        dx_process::capture::git(root).args(["ls-files", "--", PRESET_FILE]),
        dx_process::capture::DEFAULT_TIMEOUT,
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
        std::fs::create_dir_all(parent).map_err(|e| AdoptError::CreateParent {
            parent: parent.display().to_string(),
            detail: e.to_string(),
        })?;
    }
    dx_atomic_fs::write_atomic(&dest, content.as_bytes()).map_err(|e| AdoptError::WriteFile {
        path: dest.display().to_string(),
        detail: e.to_string(),
    })?;
    Ok(dest)
}

pub fn preflight_preset(root: &Path) -> Result<(), AdoptError> {
    inspect_preset(root)?;
    scaffold_dest_within_root(root, BAZELRC)?;
    scaffold_dest_within_root(root, GITIGNORE)?;
    Ok(())
}

pub fn write_preset(
    root: &Path,
    applied: &mut Applied,
    notes: &mut Vec<String>,
) -> Result<(), AdoptError> {
    let state = inspect_preset(root)?;
    notes.extend(state.notes());
    if state.will_import() {
        let pin = std::fs::read_to_string(root.join(".bazelversion")).unwrap_or_default();
        notes.extend(crate::status::old_pin_note(&pin));
        let mut text = prepend_import(&state.rc_text);
        if !state.rc_exists {
            text = with_header(Ownership::Lines, BAZELRC, &text);
        }
        write(root, BAZELRC, &text)?;
        applied.wrote.push(BAZELRC.to_owned());
    }
    if let Some(text) = &state.ignore_text {
        write(root, GITIGNORE, text)?;
        applied.wrote.push(GITIGNORE.to_owned());
    }
    if preset_tracked(root) {
        notes.push(tracked_note());
    }
    Ok(())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PresetDrift {
    pub missing: Vec<String>,
    pub stale: Vec<String>,
    pub other: Vec<String>,
}

#[must_use]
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
    #[test]
    fn preset_files_are_the_rc_and_the_ignore_file() {
        let files: Vec<String> = super::preset_files()
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        assert_eq!(files, [BAZELRC, GITIGNORE]);
        assert!(
            super::preset_files()
                .iter()
                .all(|(_, content)| !content.is_empty())
        );
    }

    use super::*;

    fn apply(root: &Path) -> (Vec<String>, Vec<String>) {
        let (mut applied, mut notes) = (Applied::default(), Vec::new());
        write_preset(root, &mut applied, &mut notes).expect("write");
        (applied.wrote, notes)
    }

    #[test]
    fn empty_dir_gets_the_import_then_nothing() {
        let scratch = dx_test_scratch::scratch("dx-preset-empty-").unwrap();
        let root = scratch.path();
        let (wrote, notes) = apply(root);
        assert_eq!(wrote, [BAZELRC, GITIGNORE]);
        assert_eq!(notes, [] as [String; 0]);
        assert_eq!(preset_drift(root), PresetDrift::default());
        let (wrote, notes) = apply(root);
        assert!(wrote.is_empty() && notes.is_empty(), "{wrote:?} {notes:?}");
    }

    #[test]
    fn existing_bazelrc_keeps_its_bytes_below_the_block() {
        let scratch = dx_test_scratch::scratch("dx-preset-rc-").unwrap();
        let root = scratch.path();
        std::fs::write(root.join(".bazelrc"), "build --jobs=2\r\n").expect("rc");
        apply(root);
        let text = std::fs::read_to_string(root.join(".bazelrc")).expect("read");
        assert!(
            text.ends_with("\r\n\r\nbuild --jobs=2\r\n\r\ntry-import %workspace%/user.bazelrc\r\n"),
            "{text:?}"
        );
        assert!(text.starts_with(dx_preset::IMPORT_COMMENT));
    }

    #[test]
    fn telemetry_opt_out_still_gets_imports() {
        let scratch = dx_test_scratch::scratch("dx-preset-telemetry-").unwrap();
        let root = scratch.path();
        std::fs::write(root.join(".bazelrc"), "common --repo_env=DO_NOT_TRACK=1\n").expect("rc");
        let (wrote, _) = apply(root);
        assert_ne!(wrote, [] as [String; 0]);
        let text = std::fs::read_to_string(root.join(".bazelrc")).expect("read");
        assert!(text.starts_with(dx_preset::IMPORT_COMMENT), "{text:?}");
    }

    #[test]
    fn collision_and_symlinked_rc_add_no_import() {
        let scratch = dx_test_scratch::scratch("dx-preset-collide-").unwrap();
        let root = scratch.path();
        std::fs::write(root.join(".bazelrc"), "build --verbose_failures\n").expect("rc");
        let (wrote, notes) = apply(root);
        assert_eq!(wrote, [GITIGNORE.to_owned()]);
        assert!(notes[0].contains("duplicates preset lines"), "{notes:?}");
        assert_eq!(
            std::fs::read_to_string(root.join(".bazelrc")).expect("read"),
            "build --verbose_failures\n"
        );
        #[cfg(unix)]
        {
            let other = tempdir_sibling(root);
            std::fs::write(&other, "").expect("target");
            std::fs::remove_file(root.join(".bazelrc")).expect("rm");
            std::os::unix::fs::symlink(&other, root.join(".bazelrc")).expect("link");
            let (wrote, notes) = apply(root);
            assert_eq!(wrote, [] as [String; 0]);
            assert!(notes[0].contains("symlink"), "{notes:?}");
        }
    }

    #[cfg(unix)]
    fn tempdir_sibling(root: &Path) -> PathBuf {
        root.join("real.bazelrc")
    }

    #[test]
    fn commented_import_opts_out_and_a_deleted_one_comes_back() {
        let scratch = dx_test_scratch::scratch("dx-preset-optout-").unwrap();
        let root = scratch.path();
        apply(root);
        let import = import_line();
        let rc = std::fs::read_to_string(root.join(".bazelrc")).expect("rc");
        std::fs::write(
            root.join(".bazelrc"),
            rc.replace(&import, &format!("# {import}")),
        )
        .expect("comment");
        assert_eq!(preset_drift(root), PresetDrift::default());
        assert_eq!(apply(root).0, [] as [String; 0]);
        std::fs::write(
            root.join(".bazelrc"),
            rc.replace(&format!("{import}\n"), ""),
        )
        .expect("delete");
        assert_eq!(preset_drift(root).stale, [BAZELRC]);
        assert_eq!(apply(root).0, [BAZELRC]);
        assert_eq!(
            import_state(&std::fs::read_to_string(root.join(".bazelrc")).expect("rc")),
            ImportState::Active
        );
    }

    #[test]
    fn split_layer_imports_do_not_count_as_the_import() {
        let scratch = dx_test_scratch::scratch("dx-preset-split-").unwrap();
        let root = scratch.path();
        let old = "try-import %workspace%/.dx/bazelrc/correctness.bazelrc\n";
        std::fs::write(root.join(".bazelrc"), old).expect("rc");
        assert_eq!(preset_drift(root).stale, [BAZELRC, GITIGNORE]);
        apply(root);
        let rc = std::fs::read_to_string(root.join(".bazelrc")).expect("rc");
        assert_eq!(import_state(&rc), ImportState::Active);
    }

    #[test]
    fn wiring_appends_the_missing_ignore_lines() {
        let scratch = dx_test_scratch::scratch("dx-preset-ignore-").unwrap();
        let root = scratch.path();
        std::fs::write(root.join(".bazelrc"), "build --jobs=2\n").expect("rc");
        std::fs::write(root.join(".gitignore"), "target/\nmine.log").expect("ignore");
        assert_eq!(preset_drift(root).stale, vec![BAZELRC, GITIGNORE]);
        let (wrote, _) = apply(root);
        assert_eq!(wrote, [BAZELRC, GITIGNORE]);
        let ignore = std::fs::read_to_string(root.join(".gitignore")).expect("ignore");
        let added: String = IGNORE_LINES[1..]
            .iter()
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(ignore, format!("target/\nmine.log\n{added}"));
        assert_eq!(preset_drift(root), PresetDrift::default());
        assert_eq!(apply(root).0, [] as [String; 0]);
    }

    #[test]
    fn the_old_preset_dir_line_becomes_the_preset_file_line() {
        let all: String = IGNORE_LINES
            .iter()
            .map(|line| format!("{line}\r\n"))
            .collect();
        let old = all.replace("/.dx/bazelrc\r\n", "/.dx/bazelrc/\r\n");
        assert_eq!(ignore_with_missing(Some(old)), Some(all.clone()));
        assert_eq!(ignore_with_missing(Some(all)), None);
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
        let scratch = dx_test_scratch::scratch("dx-preset-tracked-").unwrap();
        let root = scratch.path().join("repo");
        std::fs::create_dir_all(&root).expect("dir");
        dx_test_scratch::git(&root, scratch.path(), &["init", "-q"]).unwrap();
        apply(&root);
        write(&root, PRESET_FILE, "build --jobs=2\n").expect("preset");
        dx_test_scratch::git(&root, scratch.path(), &["add", "-f", PRESET_FILE]).unwrap();
        assert!(preset_drift(&root).other.contains(&tracked_note()));
        assert!(apply(&root).1.contains(&tracked_note()));
    }
}
