use std::io;
use std::path::Path;

use dx_plan::args::Command;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

pub(crate) const FILE: &str = "AGENTS.md";
const BEGIN: &str = "<!-- dx:begin -->";
const END: &str = "<!-- dx:end -->";

pub(crate) fn block() -> String {
    let dx = "tools/dx";
    let worktree = Command::Worktree.name();
    let check = Command::Check.name();
    let test = Command::Test.name();
    let config = Command::Config.name();
    format!(
        "{BEGIN}\n\
         - Start: `{dx} {worktree} add <branch>`. Finish: `{dx} {worktree} release`. Work in the slot it prints, not in the main checkout.\n\
         - Fix first: `{dx} {check} --apply --affected`.\n\
         - Then verify: `{dx} {test} --affected`.\n\
         - Before a PR: `{dx} {check} --affected`. It is the gate.\n\
         - One file: `{dx} {test} <file>`.\n\
         - One test: `{dx} {test} <label> -- --test_filter=<name>`.\n\
         - Read the `--output=json` result.\n\
         - Lint config: edit the tool's own root file; for tools without extends, run `{dx} {config} override <tool>`; never edit `.dx/` (generated, drift-checked).\n\
         {END}\n"
    )
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum State {
    Current,
    Missing,
    Stale,
}

pub(super) use dx_merge::block::eol;

fn span(text: &str) -> Option<(usize, usize)> {
    use dx_merge::block;
    block::span(text, BEGIN, END)
}

pub(crate) fn state(text: &str) -> State {
    match span(text) {
        None => State::Missing,
        Some((start, end))
            if text
                .get(start..end)
                .is_some_and(|found| found.replace("\r\n", "\n") == block()) =>
        {
            State::Current
        }
        Some(_) => State::Stale,
    }
}

pub(crate) fn render(text: &str) -> io::Result<String> {
    use dx_merge::block;
    block::merge(text, BEGIN, END, &block())
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error.to_string()))
}

fn read(workspace: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(workspace.join(FILE)) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
pub(crate) fn workspace_state(workspace: &Path) -> io::Result<State> {
    Ok(read(workspace)?.map_or(State::Missing, |text| state(&text)))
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
    if state(&text) == State::Current {
        return Ok(None);
    }
    render(&text).map(Some)
}

pub(crate) fn write(workspace: &Path, create: bool) -> io::Result<bool> {
    let Some(text) = planned(workspace, create)? else {
        return Ok(false);
    };
    dx_atomic_fs::write_atomic(&target(workspace, FILE)?, text.as_bytes())?;
    Ok(true)
}

pub(super) fn target(workspace: &Path, rel: &str) -> io::Result<PathBuf> {
    let path = workspace.join(rel);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_symlink() => match fs::canonicalize(&path) {
            Ok(resolved) => Ok(resolved),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Ok(workspace.join(fs::read_link(&path)?))
            }
            Err(error) => Err(error),
        },
        _ => Ok(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use dx_plan::args;
    use dx_plan::args::grammar;
    use dx_test_scratch::scratch;
    use std::fs;
    use std::io::ErrorKind;

    #[test]
    fn the_block_is_short_and_names_the_agent_commands() {
        let text = block();
        assert!(text.lines().count() <= 10, "{text}");
        for want in [
            "tools/dx worktree add <branch>",
            "tools/dx worktree release",
            "tools/dx check --apply --affected",
            "tools/dx test --affected",
            "tools/dx check --affected`",
            "tools/dx test <file>",
            "tools/dx test <label> -- --test_filter=<name>",
            "--output=json",
        ] {
            assert!(text.contains(want), "{want}: {text}");
        }
    }

    #[test]
    fn the_block_commands_are_real_dx_commands() {
        for command in [Command::Worktree, Command::Check, Command::Test] {
            assert!(Command::parse(command.name()).is_some());
        }
        for command in [Command::Check, Command::Test] {
            assert!(grammar::advertised_flags(command).contains(&"affected".to_owned()));
        }
    }

    #[test]
    fn the_block_fix_command_writes_and_test_command_runs_affected_tests() {
        let text = block();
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
        assert!(fix.applies() && fix.affected);
        let verify = args::parse(&line("- Then verify:")).expect("verify parses");
        assert_eq!(verify.command, Command::Test);
        assert!(!verify.applies() && verify.affected);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_file_stays_a_symlink() {
        let dir = scratch("dx-agents-symlink-").unwrap();
        fs::write(dir.path().join("real.md"), "# Mine\n").expect("seed");
        std::os::unix::fs::symlink("real.md", dir.path().join(FILE)).expect("link");
        assert!(write(dir.path(), false).expect("write"));
        let meta = fs::symlink_metadata(dir.path().join(FILE)).expect("meta");
        assert!(meta.file_type().is_symlink());
        let text = fs::read_to_string(dir.path().join("real.md")).expect("read");
        assert!(text.starts_with("# Mine\n"), "{text}");
        assert_eq!(state(&text), State::Current);
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_symlink_is_created_through_the_link() {
        let dir = scratch("dx-agents-dangling-").unwrap();
        std::os::unix::fs::symlink("real.md", dir.path().join(FILE)).expect("link");
        assert!(write(dir.path(), true).expect("write"));
        let meta = fs::symlink_metadata(dir.path().join(FILE)).expect("meta");
        assert!(meta.file_type().is_symlink());
        let text = fs::read_to_string(dir.path().join("real.md")).expect("read");
        assert_eq!(text, block());
    }

    #[test]
    fn a_missing_file_is_created_with_the_block() {
        let dir = scratch("dx-agents-create-").unwrap();
        assert!(write(dir.path(), true).expect("write"));
        let text = fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert_eq!(text, block());
        assert_eq!(state(&text), State::Current);
        assert!(!write(dir.path(), true).expect("again"));
    }

    #[test]
    fn a_stale_block_is_replaced_and_other_text_is_kept() {
        let dir = scratch("dx-agents-stale-").unwrap();
        let old = format!("# Mine\n\nkeep\n\n{BEGIN}\n- old\n{END}\n\n## After\nkeep too\n");
        fs::write(dir.path().join(FILE), &old).expect("seed");
        assert_eq!(workspace_state(dir.path()).expect("state"), State::Stale);
        assert!(write(dir.path(), false).expect("write"));
        let text = fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert_eq!(
            text,
            format!("# Mine\n\nkeep\n\n{}\n## After\nkeep too\n", block())
        );
        assert_eq!(workspace_state(dir.path()).expect("state"), State::Current);
    }

    #[test]
    fn a_file_without_a_block_gets_one_appended() {
        let dir = scratch("dx-agents-append-").unwrap();
        fs::write(dir.path().join(FILE), "# Mine\nno newline").expect("seed");
        assert_eq!(workspace_state(dir.path()).expect("state"), State::Missing);
        assert!(write(dir.path(), true).expect("write"));
        let text = fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert_eq!(text, format!("# Mine\nno newline\n\n{}", block()));
    }

    #[test]
    fn a_block_without_an_end_marker_is_refused_and_the_file_kept() {
        let dir = scratch("dx-agents-orphan-").unwrap();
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
        let dir = scratch("dx-agents-planned-").unwrap();
        assert_eq!(planned(dir.path(), false).expect("absent"), None);
        assert_eq!(planned(dir.path(), true).expect("create"), Some(block()));
        assert!(!dir.path().join(FILE).exists());
        let old = format!("# Mine\n{BEGIN}\n");
        fs::write(dir.path().join(FILE), &old).expect("seed");
        drop(planned(dir.path(), true).expect_err("expected an error"));
        assert_eq!(
            fs::read_to_string(dir.path().join(FILE)).expect("read"),
            old
        );
        let nested = scratch("dx-agents-planned-dir-").unwrap();
        fs::create_dir_all(nested.path().join(FILE)).expect("dir");
        drop(planned(nested.path(), true).expect_err("expected an error"));
    }

    #[test]
    fn a_crlf_file_with_the_current_block_is_current() {
        let text = format!("# Mine\r\n\r\n{}", block().replace('\n', "\r\n"));
        assert_eq!(state(&text), State::Current);
    }

    #[test]
    fn a_crlf_file_keeps_crlf_when_the_block_is_written() {
        let stale = format!("# Mine\r\n{BEGIN}\r\n- old\r\n{END}\r\nTail\r\n");
        assert_eq!(state(&stale), State::Stale);
        let out = render(&stale).unwrap();
        assert_eq!(
            out,
            format!("# Mine\r\n{}Tail\r\n", block().replace('\n', "\r\n"))
        );
        assert_eq!(state(&out), State::Current);
        let appended = render("# Mine\r\n").unwrap();
        assert!(!appended.replace("\r\n", "").contains('\n'), "{appended:?}");
    }
}
