use alloc::collections::BTreeSet;
use core::cell::RefCell;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use dx_atomic_fs::write_user_file;
use dx_preset::{PRESET_BAZEL_PIN, PresetError};
use dx_process_core::capture::git_ignores_in_workspace;

use crate::Ownership;
use crate::build_output::{IGNORE_LINES, tracked_files};
use crate::error::AdoptError;
use crate::module_deps::rules_dx_repo;
use crate::module_pin::read_if_exists;
use crate::preset_fragment::{
    ImportState, PRESET_FILE, import_line, import_state, owned_collisions_in_content,
    prepend_import, render,
};
use crate::scaffold::{
    Applied, is_older_dx_bazel_pin, scaffold_dest_within_root, with_header, write_target,
};
use crate::status::old_pin_note;

const BAZEL_PIN: &str = ".bazelversion";
pub const BAZELRC: &str = ".bazelrc";

pub const GITIGNORE: &str = ".gitignore";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresetState {
    pub collisions: Vec<String>,
    pub ignore_text: Option<String>,
    pub import: ImportState,
    pub rc_exists: bool,
    pub rc_symlink: bool,
    pub rc_text: String,
}

impl PresetState {
    #[must_use]
    #[inline]
    pub fn is_imported(&self) -> bool {
        self.import == ImportState::Active
    }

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
                let repeated = PresetError::OwnedCollision {
                    lines: self.collisions.join(", "),
                };
                notes.push(repeated.to_string());
            }
        }
        notes
    }

    #[must_use]
    #[inline]
    pub fn will_import(&self) -> bool {
        self.import == ImportState::Absent && !self.rc_symlink
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PresetDrift {
    pub missing: Vec<String>,
    pub other: Vec<String>,
    pub stale: Vec<String>,
    pub unread: Option<AdoptError>,
}

#[must_use]
#[inline]
pub fn preset_paths() -> Vec<String> {
    vec![
        BAZELRC.to_owned(),
        GITIGNORE.to_owned(),
        PRESET_FILE.to_owned(),
    ]
}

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

#[inline]
pub fn inspect_preset(root: &Path) -> Result<PresetState, AdoptError> {
    let rc_path = root.join(BAZELRC);
    let rc_symlink = fs::symlink_metadata(&rc_path).is_ok_and(|meta| meta.file_type().is_symlink());
    let text = read_if_exists(root, BAZELRC)?;
    let rc_exists = text.is_some();
    let rc_text = text.unwrap_or_default();
    let tracked = tracked_files(root).map_err(|error| AdoptError::ReadFile {
        detail: error.message().to_owned(),
        path: ".git".to_owned(),
    })?;
    let ignore_text = ignore_with_missing(read_if_exists(root, GITIGNORE)?, &tracked);
    let repo = rules_dx_repo(root)?;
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

fn hides(entry: &str, path: &str) -> bool {
    let Some(dir) = entry.strip_suffix('/') else {
        return false;
    };
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    match dir.strip_prefix('/') {
        Some(anchored) => folders
            .strip_prefix(anchored)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/')),
        None => folders.split('/').any(|folder| folder == dir),
    }
}

fn ignore_with_missing(existing: Option<String>, tracked: &BTreeSet<String>) -> Option<String> {
    let new_file = existing.is_none();
    let mut text = existing.unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let missing: Vec<&str> = IGNORE_LINES
        .into_iter()
        .filter(|entry| !ignores(&lines, entry))
        .filter(|entry| !tracked.iter().any(|path| hides(entry, path)))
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

fn write(root: &Path, rel: &str, content: &str) -> Result<PathBuf, AdoptError> {
    let dest = scaffold_dest_within_root(root, rel)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| AdoptError::CreateParent {
            detail: err.to_string(),
            parent: parent.display().to_string(),
        })?;
    }
    write_user_file(&write_target(dest.clone())?, content.as_bytes()).map_err(|err| {
        AdoptError::WriteFile {
            detail: err.to_string(),
            path: dest.display().to_string(),
        }
    })?;
    Ok(dest)
}

#[inline]
pub fn preflight_preset(root: &Path) -> Result<(), AdoptError> {
    drop(inspect_preset(root)?);
    drop(scaffold_dest_within_root(root, BAZELRC)?);
    drop(scaffold_dest_within_root(root, GITIGNORE)?);
    Ok(())
}

#[derive(Debug)]
pub(crate) struct UnreadRc {
    pub(crate) error: io::Error,
    pub(crate) rel: String,
}

pub(crate) fn own_rc_lines(root: &Path) -> Result<Vec<dx_rc::Line>, UnreadRc> {
    let unread = RefCell::new(None);
    let read_file = |path: &Path| match fs::read_to_string(path) {
        Ok(text) => Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()),
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                let inside = path.strip_prefix(root).unwrap_or(path);
                let rel = inside.to_string_lossy().replace('\\', "/");
                let _first = unread.borrow_mut().get_or_insert(UnreadRc { error, rel });
            }
            None
        }
    };
    let lines = dx_rc::own_rc(root, &read_file, &|path| {
        git_ignores_in_workspace(root, path)
    });
    unread.into_inner().map_or(Ok(lines), Err)
}

fn sets_registry(root: &Path) -> Result<bool, AdoptError> {
    let lines = own_rc_lines(root).map_err(|unread| AdoptError::ReadFile {
        detail: unread.error.to_string(),
        path: unread.rel,
    })?;
    Ok(dx_rc::any_line_sets(&lines, &[dx_rc::REGISTRY_FLAG]))
}

#[inline]
pub fn write_preset(
    root: &Path,
    applied: &mut Applied,
    notes: &mut Vec<String>,
) -> Result<(), AdoptError> {
    let state = inspect_preset(root)?;
    notes.extend(state.notes());
    if state.will_import() {
        let pin = read_if_exists(root, BAZEL_PIN)?.unwrap_or_default();
        notes.extend(old_pin_note(&pin));
        let registry = (!sets_registry(root)?).then_some(dx_rc::CENTRAL_REGISTRY_LINE);
        let mut text = prepend_import(&state.rc_text, registry);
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
    Ok(())
}

#[inline]
pub fn move_older_bazel_pin(root: &Path) -> Result<Option<(String, &'static str)>, AdoptError> {
    let Some(text) = read_if_exists(root, BAZEL_PIN)? else {
        return Ok(None);
    };
    let old = text
        .trim_start()
        .lines()
        .next()
        .unwrap_or_default()
        .trim_end();
    if !is_older_dx_bazel_pin(old) {
        return Ok(None);
    }
    drop(write(
        root,
        BAZEL_PIN,
        &text.replacen(old, PRESET_BAZEL_PIN, 1),
    )?);
    Ok(Some((old.to_owned(), PRESET_BAZEL_PIN)))
}

#[must_use]
#[inline]
pub fn preset_drift(root: &Path) -> PresetDrift {
    let mut drift = PresetDrift::default();
    let state = match inspect_preset(root) {
        Ok(state) => state,
        Err(error) => {
            drift.unread = Some(error);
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
    drift
}

#[cfg(test)]
mod tests {
    use dx_preset::IMPORT_COMMENT;
    use dx_test_scratch::tempdir;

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
        let scratch = tempdir("dx-preset-empty-");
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
        let scratch = tempdir("dx-preset-rc-");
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

    type Files<'case> = &'case [(&'case str, &'case str)];

    #[test]
    fn the_central_registry_is_added_once_and_only_to_a_repo_without_a_registry() {
        const USER: &str = "try-import %workspace%/user.bazelrc\n";
        const PRIVATE: &str = "common --registry=https://registry.example\n";
        let cases: [(&str, Files<'_>, bool); 7] = [
            ("fresh", &[], true),
            ("other flags", &[(BAZELRC, "build --jobs=2\n")], true),
            ("private", &[(BAZELRC, PRIVATE)], false),
            (
                "private in a config",
                &[(BAZELRC, "common:corp --registry=https://registry.example\n")],
                false,
            ),
            (
                "private in an imported file",
                &[
                    (BAZELRC, "import %workspace%/ci.bazelrc\n"),
                    ("ci.bazelrc", PRIVATE),
                ],
                false,
            ),
            (
                "user file",
                &[(BAZELRC, USER), ("user.bazelrc", PRIVATE)],
                true,
            ),
            (
                "ignored file",
                &[
                    (BAZELRC, "import %workspace%/local.bazelrc\n"),
                    (GITIGNORE, "local.bazelrc\n"),
                    ("local.bazelrc", PRIVATE),
                ],
                true,
            ),
        ];
        for (name, files, added) in cases {
            let scratch = tempdir("dx-preset-registry-");
            let sandbox = tempdir("dx-preset-registry-git-");
            let root = scratch.path();
            dx_test_git::init_main(root, sandbox.path());
            for (file, text) in files {
                fs::write(root.join(file), text).expect(name);
            }
            drop(apply(root));
            let text = fs::read_to_string(root.join(BAZELRC)).expect("read");
            let lines = text
                .lines()
                .filter(|line| *line == dx_rc::CENTRAL_REGISTRY_LINE)
                .count();
            assert_eq!(lines, usize::from(added), "{name}: {text}");
            let (wrote, notes) = apply(root);
            assert!(
                wrote.is_empty() && notes.is_empty(),
                "{name}: {wrote:?} {notes:?}"
            );
        }
    }

    #[test]
    fn an_imported_file_that_cannot_be_read_stops_the_preset() {
        const IMPORT: &str = "import %workspace%/shared.bazelrc\n";
        let scratch = tempdir("dx-preset-unreadable-");
        let root = scratch.path();
        fs::write(root.join(BAZELRC), IMPORT).expect("rc");
        fs::write(root.join("shared.bazelrc"), b"# \xff\n").expect("import");
        let error = write_preset(root, &mut Applied::default(), &mut Vec::new())
            .expect_err("unreadable import");
        assert!(
            error.to_string().starts_with("read shared.bazelrc: "),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(root.join(BAZELRC)).expect("read"),
            IMPORT
        );
    }

    #[test]
    fn an_unreadable_bazel_pin_stops_the_preset() {
        for (name, unreadable) in [("folder", None), ("latin1", Some(b"9.0.0 # caf\xe9\n"))] {
            let scratch = tempdir("dx-preset-pin-");
            let root = scratch.path();
            let pin = root.join(".bazelversion");
            match unreadable {
                None => fs::create_dir_all(&pin).expect(name),
                Some(bytes) => fs::write(&pin, bytes).expect(name),
            }
            let error = write_preset(root, &mut Applied::default(), &mut Vec::new())
                .expect_err("unreadable pin");
            assert!(error.to_string().contains(".bazelversion"), "{error}");
            assert!(!root.join(BAZELRC).exists(), "{name}");
        }
    }

    #[test]
    fn a_tracked_file_counts_as_owned_even_when_an_ignore_line_names_it() {
        let scratch = tempdir("dx-preset-tracked-");
        let sandbox = tempdir("dx-preset-tracked-git-");
        let root = scratch.path();
        dx_test_git::init_main(root, sandbox.path());
        for (file, text) in [
            (BAZELRC, "import %workspace%/local.bazelrc\n"),
            (GITIGNORE, "local.bazelrc\n"),
            (
                "local.bazelrc",
                "common --registry=https://registry.example\n",
            ),
        ] {
            fs::write(root.join(file), text).expect(file);
        }
        assert_eq!(sets_registry(root), Ok(false));
        let add = ["add", "--force", "local.bazelrc"];
        drop(dx_test_git::git_ok(root, sandbox.path(), &add));
        assert_eq!(sets_registry(root), Ok(true));
    }

    #[test]
    fn a_workspace_that_an_outer_repository_ignores_still_owns_its_files() {
        const PRIVATE: &str = "common --registry=https://registry.example\n";
        const IMPORT: &str = "import %workspace%/shared.bazelrc\n";
        let cases: [(&str, Files<'_>, bool); 4] = [
            ("root file", &[(BAZELRC, PRIVATE)], true),
            (
                "root file the workspace ignores",
                &[(BAZELRC, PRIVATE), (GITIGNORE, ".bazelrc\n")],
                true,
            ),
            (
                "imported file",
                &[(BAZELRC, IMPORT), ("shared.bazelrc", PRIVATE)],
                true,
            ),
            (
                "file the workspace ignores",
                &[
                    (BAZELRC, IMPORT),
                    (GITIGNORE, "shared.bazelrc\n"),
                    ("shared.bazelrc", PRIVATE),
                ],
                false,
            ),
        ];
        for outer in ["/demo/\n", "/demo/*\n"] {
            for (name, files, owned) in cases {
                let scratch = tempdir("dx-preset-outer-");
                let sandbox = tempdir("dx-preset-outer-git-");
                let root = scratch.path().join("demo");
                fs::create_dir_all(&root).expect(name);
                dx_test_git::init_main(scratch.path(), sandbox.path());
                fs::write(scratch.path().join(GITIGNORE), outer).expect(name);
                for (file, text) in files {
                    fs::write(root.join(file), text).expect(name);
                }
                assert_eq!(sets_registry(&root), Ok(owned), "{name}: {outer}");
            }
        }
    }

    #[test]
    fn telemetry_opt_out_still_gets_imports() {
        let scratch = tempdir("dx-preset-telemetry-");
        let root = scratch.path();
        fs::write(root.join(".bazelrc"), "common --repo_env=DO_NOT_TRACK=1\n").expect("rc");
        let (wrote, _) = apply(root);
        assert_ne!(wrote, Vec::<String>::new());
        let text = fs::read_to_string(root.join(".bazelrc")).expect("read");
        assert!(text.starts_with(IMPORT_COMMENT), "{text:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_gitignore_stays_a_symlink() {
        let dir = tempdir("dx-preset-linked-");
        let root = dir.path();
        fs::write(root.join("shared"), "keep\n").expect("shared");
        std::os::unix::fs::symlink("shared", root.join(GITIGNORE)).expect("link");
        write_preset(root, &mut Applied::default(), &mut Vec::new()).expect("write");
        let link = fs::symlink_metadata(root.join(GITIGNORE)).expect("meta");
        assert!(link.is_symlink());
        let shared = fs::read_to_string(root.join("shared")).expect("shared");
        assert!(
            shared.starts_with("keep\n") && shared.len() > "keep\n".len(),
            "{shared}"
        );
    }

    #[test]
    fn a_repeated_line_keeps_the_import_and_a_symlinked_rc_adds_none() {
        let scratch = tempdir("dx-preset-collide-");
        let root = scratch.path();
        fs::write(
            root.join(".bazelrc"),
            "test --test_verbose_timeout_warnings\n",
        )
        .expect("rc");
        let (first_wrote, first_notes) = apply(root);
        assert_eq!(first_wrote, [BAZELRC.to_owned(), GITIGNORE.to_owned()]);
        assert!(
            first_notes[0].contains("repeats preset lines"),
            "{first_notes:?}"
        );
        let rc = fs::read_to_string(root.join(".bazelrc")).expect("read");
        assert_eq!(import_state(&rc), ImportState::Active);
        assert!(
            rc.find(&import_line()) < rc.find("test --test_verbose_timeout_warnings\n"),
            "{rc}"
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
        let scratch = tempdir("dx-preset-optout-");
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
        let scratch = tempdir("dx-preset-ignore-");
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
        let text =
            ignore_with_missing(Some("target/\n".to_owned()), &BTreeSet::new()).expect("missing");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "target/");
        assert_eq!(lines[1..], IGNORE_LINES[1..]);
        assert_eq!(ignore_with_missing(Some(text), &BTreeSet::new()), None);
    }

    #[test]
    fn a_folder_line_that_would_hide_tracked_files_is_left_out() {
        let cases = [
            ("build/build.fs", "/build/", false),
            ("docs/build/notes.md", "/build/", true),
            ("build", "/build/", true),
            ("src/acme/target/Foo.java", "target/", false),
            ("src/target.rs", "target/", true),
            (".cache/dx/kept", "/.cache/dx/", false),
        ];
        for (path, entry, added) in cases {
            let tracked = BTreeSet::from([path.to_owned()]);
            let text = ignore_with_missing(None, &tracked).expect("missing");
            assert_eq!(text.lines().any(|line| line == entry), added, "{path}");
        }
    }

    #[test]
    fn an_equal_or_ancestor_line_ignores_the_entry() {
        let cases = [
            (".dx/", "/.dx/bazelrc", true),
            ("/.dx", "/.dx/bazelrc", true),
            ("/.dx/bazelrc", "/.dx/bazelrc", true),
            (".dx/bazelrc", "/.dx/bazelrc", true),
            ("/.dx/bazelrc/", "/.dx/bazelrc", false),
            ("/.cache/dx", "/.cache/dx/", true),
            ("/.cache/dx/", "/.cache/dx/", true),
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
            ignore_with_missing(None, &BTreeSet::new())
                .expect("all")
                .lines()
                .count(),
            IGNORE_LINES.len() + 1
        );
    }

    #[test]
    fn only_an_older_dx_bazel_pin_moves_and_the_rest_of_the_file_stays() {
        let scratch = tempdir("dx-preset-pin-");
        let root = scratch.path();
        let pin = root.join(BAZEL_PIN);
        assert_eq!(move_older_bazel_pin(root).expect("no pin"), None);
        let older = PRESET_BAZEL_PIN.replace(dx_preset::PRESET_BAZEL_VERSION, "0.0.1");
        for kept in [PRESET_BAZEL_PIN, dx_preset::PRESET_BAZEL_VERSION, ""] {
            fs::write(&pin, format!("{kept}\n")).expect("pin");
            assert_eq!(move_older_bazel_pin(root).expect("kept"), None, "{kept}");
            assert_eq!(fs::read_to_string(&pin).expect("read"), format!("{kept}\n"));
        }
        fs::write(&pin, format!("{older}\r\nnext\n")).expect("pin");
        assert_eq!(
            move_older_bazel_pin(root).expect("moved"),
            Some((older, PRESET_BAZEL_PIN))
        );
        assert_eq!(
            fs::read_to_string(&pin).expect("read"),
            format!("{PRESET_BAZEL_PIN}\r\nnext\n")
        );
    }
}
