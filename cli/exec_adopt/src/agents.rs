use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_plan::args::Command;
use std::io::ErrorKind;
use std::path::PathBuf;

pub(super) use dx_merge::block::eol;
pub(crate) const FILE: &str = "AGENTS.md";
const BEGIN: &str = "<!-- dx:begin -->";

const END: &str = "<!-- dx:end -->";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum State {
    Current,
    Missing,
    Stale,
}

pub(crate) fn block(families: &BTreeSet<String>) -> String {
    let layouts: String = dx_families::test_layouts()
        .iter()
        .filter(|entry| families.contains(&entry.family))
        .flat_map(|entry| ["- ", &entry.title, " tests: ", &entry.layout, ".\n"])
        .collect();
    let dx = "dx";
    let worktree = Command::Worktree.name();
    let check = Command::Check.name();
    let test = Command::Test.name();
    let config = Command::Config.name();
    format!(
        "{BEGIN}\n\n\
         - Start: in a checkout only you use (a cloud session, a container, your tool's own worktree), work there. In a shared one, run `{dx} {worktree} add <branch>`, work in the slot it prints, then `{dx} {worktree} release`.\n\
         - Fix first: `{dx} {check} --apply <paths>`.\n\
         - Then verify: `{dx} {test} <paths>`.\n\
         - Before a PR: `{dx} {check} <paths>`. Where CI does not run dx, your `{dx} {check}` and `{dx} {test}` runs are the only gate.\n\
         - One file: `{dx} {test} <file>`.\n\
         - One test: `{dx} {test} <label> -- --test_filter=<name>`.\n\
         - Read the `--output=json` result.\n\
         - Lint config: edit the tool's own root file; for tools without extends, run `{dx} {config} override <tool>`; never edit `.dx/` (generated, drift-checked).\n\
         {layouts}\n\
         {END}\n"
    )
}

fn span(text: &str) -> Option<(usize, usize)> {
    use dx_merge::block;
    block::span(text, BEGIN, END)
}

pub(crate) fn expected(workspace: &Path) -> io::Result<String> {
    let families = if workspace.is_dir() {
        dx_adopt::detected_families(&dx_adopt::SourceTree::changing(workspace))
            .map_err(|error| io::Error::other(error.in_workspace(workspace).to_string()))?
    } else {
        BTreeSet::new()
    };
    Ok(block(&families))
}

pub(crate) fn state(text: &str, block: &str) -> State {
    match span(text) {
        None => State::Missing,
        Some((start, end))
            if text
                .get(start..end)
                .is_some_and(|found| found.replace("\r\n", "\n") == block) =>
        {
            State::Current
        }
        Some(_) => State::Stale,
    }
}

pub(crate) fn render(text: &str, contents: &str) -> io::Result<String> {
    use dx_merge::block;
    block::merge(text, BEGIN, END, contents)
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error.to_string()))
}

fn read(workspace: &Path) -> io::Result<Option<String>> {
    Ok(read_to_string_if_exists(&workspace.join(FILE))?)
}

#[cfg(test)]
pub(crate) fn workspace_state(workspace: &Path) -> io::Result<State> {
    let block = expected(workspace)?;
    Ok(read(workspace)?.map_or(State::Missing, |text| state(&text, &block)))
}

pub(crate) fn planned(workspace: &Path, create: bool) -> io::Result<Option<String>> {
    use dx_merge::block;
    let current = read(workspace)?;
    if current.is_none() && !create {
        return Ok(None);
    }
    let text = current.unwrap_or_default();
    if block::orphaned(&text, BEGIN, END) {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!(
                "{FILE} has {BEGIN} without {END}; add the end marker or remove the begin marker"
            ),
        ));
    }
    let block = expected(workspace)?;
    if state(&text, &block) == State::Current {
        return Ok(None);
    }
    render(&text, &block).map(Some)
}

pub(crate) fn write(workspace: &Path, create: bool) -> io::Result<bool> {
    let Some(text) = planned(workspace, create)? else {
        return Ok(false);
    };
    dx_atomic_fs::write_user_file(&target(workspace, FILE)?, text.as_bytes())?;
    Ok(true)
}

pub(super) fn target(workspace: &Path, rel: &str) -> io::Result<PathBuf> {
    dx_atomic_fs::follow_link(workspace.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use dx_plan::args;
    use dx_test_scratch::tempdir;

    fn plain() -> String {
        block(&BTreeSet::new())
    }

    #[test]
    fn the_block_is_short_and_every_command_in_it_parses() {
        let text = plain();
        let written = text.lines().filter(|line| !line.is_empty()).count();
        assert!(written <= 10, "{text}");
        let commands: Vec<&str> = text
            .split('`')
            .skip(1)
            .step_by(2)
            .filter(|span| span.starts_with("dx "))
            .collect();
        assert!(!commands.is_empty(), "{text}");
        for command in commands {
            let argv: Vec<String> = command
                .split_whitespace()
                .skip(1)
                .map(str::to_owned)
                .collect();
            assert!(args::parse(&argv).is_ok(), "{command}");
        }
    }

    #[test]
    fn each_detected_language_adds_only_its_own_layout_line() {
        let dir = tempdir("dx-agents-layouts-");
        fs::write(dir.path().join("main.py"), "").expect("python");
        fs::write(dir.path().join("lib.rs"), "").expect("rust");
        let text = expected(dir.path()).expect("block");
        for entry in dx_families::test_layouts() {
            let listed = text.contains(&format!("- {} tests: {}.\n", entry.title, entry.layout));
            let found = ["python", "rust"].contains(&entry.family.as_str());
            assert_eq!(listed, found, "{}: {text}", entry.family);
        }
    }

    #[test]
    fn the_block_fix_command_writes_and_test_command_runs_tests() {
        let text = plain();
        let line = |prefix: &str| -> Vec<String> {
            let hit = text
                .lines()
                .find(|line| line.starts_with(prefix))
                .unwrap_or_else(|| panic!("{prefix}: {text}"));
            let command = hit.split('`').nth(1).expect("command");
            command
                .split_whitespace()
                .skip(1)
                .map(str::to_owned)
                .collect()
        };
        let fix = args::parse(&line("- Fix first:")).expect("fix parses");
        assert_eq!(fix.command, Command::Check);
        assert!(fix.applies());
        let verify = args::parse(&line("- Then verify:")).expect("verify parses");
        assert_eq!(verify.command, Command::Test);
        assert!(!verify.applies());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_file_stays_a_symlink() {
        let dir = tempdir("dx-agents-symlink-");
        fs::write(dir.path().join("real.md"), "# Mine\n").expect("seed");
        std::os::unix::fs::symlink("real.md", dir.path().join(FILE)).expect("link");
        assert!(write(dir.path(), false).expect("write"));
        let meta = fs::symlink_metadata(dir.path().join(FILE)).expect("meta");
        assert!(meta.file_type().is_symlink());
        let text = fs::read_to_string(dir.path().join("real.md")).expect("read");
        assert!(text.starts_with("# Mine\n"), "{text}");
        assert_eq!(state(&text, &plain()), State::Current);
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_symlink_is_created_through_the_link() {
        let dir = tempdir("dx-agents-dangling-");
        std::os::unix::fs::symlink("real.md", dir.path().join(FILE)).expect("link");
        assert!(write(dir.path(), true).expect("write"));
        let meta = fs::symlink_metadata(dir.path().join(FILE)).expect("meta");
        assert!(meta.file_type().is_symlink());
        let text = fs::read_to_string(dir.path().join("real.md")).expect("read");
        assert_eq!(text, plain());
    }

    #[test]
    fn a_missing_file_is_created_with_the_block() {
        let dir = tempdir("dx-agents-create-");
        assert!(write(dir.path(), true).expect("write"));
        let text = fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert_eq!(text, plain());
        assert_eq!(state(&text, &plain()), State::Current);
        assert!(!write(dir.path(), true).expect("again"));
    }

    #[test]
    fn a_stale_block_is_replaced_and_other_text_is_kept() {
        let dir = tempdir("dx-agents-stale-");
        let old = format!("# Mine\n\nkeep\n\n{BEGIN}\n- old\n{END}\n\n## After\nkeep too\n");
        fs::write(dir.path().join(FILE), &old).expect("seed");
        assert_eq!(workspace_state(dir.path()).expect("state"), State::Stale);
        assert!(write(dir.path(), false).expect("write"));
        let text = fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert_eq!(
            text,
            format!("# Mine\n\nkeep\n\n{}\n## After\nkeep too\n", plain())
        );
        assert_eq!(workspace_state(dir.path()).expect("state"), State::Current);
    }

    #[test]
    fn a_file_without_a_block_gets_one_appended() {
        let dir = tempdir("dx-agents-append-");
        fs::write(dir.path().join(FILE), "# Mine\nno newline").expect("seed");
        assert_eq!(workspace_state(dir.path()).expect("state"), State::Missing);
        assert!(write(dir.path(), true).expect("write"));
        let text = fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert_eq!(text, format!("# Mine\nno newline\n\n{}", plain()));
    }

    #[test]
    fn a_block_without_an_end_marker_is_refused_and_the_file_kept() {
        let dir = tempdir("dx-agents-orphan-");
        let old = format!("# Mine\n{BEGIN}\nuser text\n");
        fs::write(dir.path().join(FILE), &old).expect("seed");
        let error = write(dir.path(), true).expect_err("orphan");
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(
            fs::read_to_string(dir.path().join(FILE)).expect("read"),
            old
        );
    }

    #[test]
    fn planned_reads_without_writing_and_fails_on_an_orphan_or_a_directory() {
        let dir = tempdir("dx-agents-planned-");
        assert_eq!(planned(dir.path(), false).expect("absent"), None);
        assert_eq!(planned(dir.path(), true).expect("create"), Some(plain()));
        assert!(!dir.path().join(FILE).exists());
        let old = format!("# Mine\n{BEGIN}\n");
        fs::write(dir.path().join(FILE), &old).expect("seed");
        drop(planned(dir.path(), true).expect_err("expected an error"));
        assert_eq!(
            fs::read_to_string(dir.path().join(FILE)).expect("read"),
            old
        );
        let nested = tempdir("dx-agents-planned-dir-");
        fs::create_dir_all(nested.path().join(FILE)).expect("dir");
        drop(planned(nested.path(), true).expect_err("expected an error"));
    }

    #[test]
    fn a_crlf_file_with_the_current_block_is_current() {
        let text = format!("# Mine\r\n\r\n{}", plain().replace('\n', "\r\n"));
        assert_eq!(state(&text, &plain()), State::Current);
    }

    #[test]
    fn a_crlf_file_keeps_crlf_when_the_block_is_written() {
        let stale = format!("# Mine\r\n{BEGIN}\r\n- old\r\n{END}\r\nTail\r\n");
        assert_eq!(state(&stale, &plain()), State::Stale);
        let out = render(&stale, &plain()).unwrap();
        assert_eq!(
            out,
            format!("# Mine\r\n{}Tail\r\n", plain().replace('\n', "\r\n"))
        );
        assert_eq!(state(&out, &plain()), State::Current);
        let appended = render("# Mine\r\n", &plain()).unwrap();
        assert!(!appended.replace("\r\n", "").contains('\n'), "{appended:?}");
    }
}
