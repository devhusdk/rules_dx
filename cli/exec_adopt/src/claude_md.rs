use std::io;
use std::path::{Path, PathBuf};

use super::agents::{FILE as AGENTS, eol, followed};
use std::fs;
use std::io::ErrorKind;

pub(crate) const FILE: &str = "CLAUDE.md";
const NESTED: &str = ".claude/CLAUDE.md";
const IMPORT: &str = "@AGENTS.md";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum State {
    Absent,
    Imported,
    Linked,
    Missing,
}

fn has_token(text: &str, tokens: &[&str]) -> bool {
    let mut fence: Option<char> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let kind = if trimmed.starts_with("```") {
            Some('`')
        } else if trimmed.starts_with("~~~") {
            Some('~')
        } else {
            None
        };
        if let Some(marker) = kind {
            match fence {
                None => fence = Some(marker),
                Some(open) if open == marker => fence = None,
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let outside: String = line
            .split('`')
            .enumerate()
            .filter(|&(index, _)| index % 2 == 0)
            .map(|(_, part)| part)
            .collect::<Vec<_>>()
            .join(" ");
        if outside
            .split_whitespace()
            .any(|word| tokens.contains(&word))
        {
            return true;
        }
    }
    false
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn links_to_agents(workspace: &Path, link: &Path) -> bool {
    let target = workspace.join(link);
    let agents = workspace.join(AGENTS);
    match (fs::canonicalize(&target), fs::canonicalize(&agents)) {
        (Ok(lhs), Ok(rhs)) => lhs == rhs,
        _ => target == agents,
    }
}

fn link(workspace: &Path) -> Option<PathBuf> {
    fs::read_link(workspace.join(FILE)).ok()
}

pub(crate) fn state(workspace: &Path) -> io::Result<State> {
    state_of(workspace, link(workspace).as_deref())
}

fn state_of(workspace: &Path, link: Option<&Path>) -> io::Result<State> {
    if link.is_some_and(|link| links_to_agents(workspace, link)) {
        return Ok(State::Linked);
    }
    let top = read(&followed(workspace.join(FILE), link)?)?;
    let nested = read(&workspace.join(NESTED))?;
    if top
        .as_deref()
        .is_some_and(|text| has_token(text, &[IMPORT, "@./AGENTS.md"]))
        || nested
            .as_deref()
            .is_some_and(|text| has_token(text, &["@../AGENTS.md"]))
    {
        return Ok(State::Imported);
    }
    Ok(if top.is_some() || nested.is_some() {
        State::Missing
    } else {
        State::Absent
    })
}

pub(crate) fn write(workspace: &Path) -> io::Result<bool> {
    write_to(workspace, link(workspace).as_deref())
}

fn write_to(workspace: &Path, link: Option<&Path>) -> io::Result<bool> {
    match state_of(workspace, link)? {
        State::Imported | State::Linked => return Ok(false),
        State::Missing | State::Absent => {}
    }
    let file = followed(workspace.join(FILE), link)?;
    let text = read(&file)?.unwrap_or_default();
    let eol = eol(&text);
    let mut out = text.clone();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    if !out.is_empty() {
        out.push_str(eol);
    }
    out.push_str(IMPORT);
    out.push_str(eol);
    dx_atomic_fs::write_atomic(&file, out.as_bytes())?;
    Ok(true)
}

pub(crate) fn refresh(workspace: &Path) -> io::Result<bool> {
    if fs::symlink_metadata(workspace.join(FILE)).is_err() {
        return Ok(false);
    }
    write(workspace)
}

#[cfg(test)]
mod tests {
    use super::*;

    use dx_test_scratch::{read_file, tempdir, write_file};

    #[test]
    fn refresh_leaves_an_absent_file_and_imports_into_an_existing_one() {
        let dir = tempdir("dx-claude-md-refresh-");
        assert!(!refresh(dir.path()).expect("absent"));
        assert!(!dir.path().join(FILE).exists());
        fs::write(dir.path().join(FILE), "# Mine\n").expect("write");
        assert!(refresh(dir.path()).expect("existing"));
        let text = fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert!(text.contains(IMPORT), "{text}");
    }

    #[test]
    fn an_absent_file_is_created() {
        let dir = tempdir("dx-claude-md-absent-");
        assert_eq!(state(dir.path()).expect("state"), State::Absent);
        assert!(write(dir.path()).expect("write"));
        assert_eq!(read_file(dir.path(), FILE), "@AGENTS.md\n");
        assert!(!write(dir.path()).expect("again"));
    }

    #[test]
    fn a_directory_in_place_of_the_file_is_an_error() {
        let dir = tempdir("dx-claude-md-dir-");
        fs::create_dir_all(dir.path().join(FILE)).expect("dir");
        drop(state(dir.path()).expect_err("expected an error"));
    }

    #[test]
    fn an_existing_file_gets_the_line_appended() {
        let dir = tempdir("dx-claude-md-append-");
        write_file(dir.path(), FILE, "# Mine\n");
        assert!(write(dir.path()).expect("write"));
        assert_eq!(read_file(dir.path(), FILE), "# Mine\n\n@AGENTS.md\n");
        write_file(dir.path(), FILE, "# Mine\r\ntext");
        assert!(write(dir.path()).expect("write"));
        assert_eq!(
            read_file(dir.path(), FILE),
            "# Mine\r\ntext\r\n\r\n@AGENTS.md\r\n"
        );
    }

    #[test]
    fn an_existing_import_is_left_alone() {
        let dir = tempdir("dx-claude-md-present-");
        write_file(dir.path(), FILE, "Read @AGENTS.md first\n");
        assert_eq!(state(dir.path()).expect("state"), State::Imported);
        assert!(!write(dir.path()).expect("write"));
        assert_eq!(read_file(dir.path(), FILE), "Read @AGENTS.md first\n");
    }

    #[test]
    fn imports_in_fences_and_backticks_do_not_count() {
        let dir = tempdir("dx-claude-md-fence-");
        write_file(
            dir.path(),
            FILE,
            "```\n@AGENTS.md\n```\nUse `@AGENTS.md` here\n",
        );
        assert_eq!(state(dir.path()).expect("state"), State::Missing);
        assert!(write(dir.path()).expect("write"));
        assert_eq!(state(dir.path()).expect("state"), State::Imported);
    }

    #[test]
    fn the_nested_file_counts() {
        let dir = tempdir("dx-claude-md-nested-");
        write_file(dir.path(), NESTED, "@../AGENTS.md\n");
        assert_eq!(state(dir.path()).expect("state"), State::Imported);
        assert!(!write(dir.path()).expect("write"));
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn a_link_to_agents_is_never_written() {
        let dir = tempdir("dx-claude-md-link-");
        for link in ["AGENTS.md", "./AGENTS.md"] {
            let link = Some(Path::new(link));
            assert!(!write_to(dir.path(), link).expect("dangling"));
            assert!(!dir.path().join(AGENTS).exists());
        }
        write_file(dir.path(), AGENTS, "# Agents\n");
        let link = Some(Path::new(AGENTS));
        assert_eq!(state_of(dir.path(), link).expect("state"), State::Linked);
        assert!(!write_to(dir.path(), link).expect("write"));
        assert_eq!(read_file(dir.path(), AGENTS), "# Agents\n");
    }

    #[test]
    fn a_link_on_disk_is_followed() {
        let dir = tempdir("dx-claude-md-disk-");
        let agents = dir.path().join(AGENTS);
        fs::create_dir_all(&agents).expect("agents");
        dx_os_sys_core::fs::link_dir(&agents, &dir.path().join(FILE)).expect("link");
        assert_eq!(state(dir.path()).expect("state"), State::Linked);
        assert!(!write(dir.path()).expect("write"));
    }

    #[test]
    fn a_link_to_another_file_is_written_through() {
        let dir = tempdir("dx-claude-md-other-");
        write_file(dir.path(), "docs/memory.md", "# Memory\n");
        let link = Path::new("docs").join("memory.md");
        assert!(write_to(dir.path(), Some(&link)).expect("write"));
        assert_eq!(
            read_file(dir.path(), "docs/memory.md"),
            "# Memory\n\n@AGENTS.md\n"
        );
        assert!(!dir.path().join(FILE).exists());
        assert!(!write_to(dir.path(), Some(&link)).expect("again"));
    }
}
