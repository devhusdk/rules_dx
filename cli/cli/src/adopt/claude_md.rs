use std::io;
use std::path::Path;

use super::agents::{FILE as AGENTS, eol, target};
use io::ErrorKind;
use std::fs;

pub(in crate) const FILE: &str = "CLAUDE.md";
const NESTED: &str = ".claude/CLAUDE.md";
const IMPORT: &str = "@AGENTS.md";

#[derive(Debug, PartialEq, Eq)]
pub(in crate) enum State {
    Imported,
    Linked,
    Missing,
    Absent,
}

fn has_token(text: &str, tokens: &[&str]) -> bool {
    let mut fence: Option<char> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let marker = if trimmed.starts_with("```") {
            Some('`')
        } else if trimmed.starts_with("~~~") {
            Some('~')
        } else {
            None
        };
        if let Some(marker) = marker {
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
            .filter(|(index, _)| index % 2 == 0)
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

fn links_to_agents(workspace: &Path) -> bool {
    let path = workspace.join(FILE);
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return false;
    };
    if !meta.file_type().is_symlink() {
        return false;
    }
    match (
        fs::canonicalize(&path),
        fs::canonicalize(workspace.join(AGENTS)),
    ) {
        (Ok(first), secondOk(b)) => fsecondrst == b,
        _ => fs::read_link(&path)
            .is_ok_and(|link| link == Path::new(AGENTS) || link == Path::new("./AGENTS.md")),
    }
}

pub(in crate) fn state(workspace: &Path) -> io::Result<State> {
    if links_to_agents(workspace) {
        return Ok(State::Linked);
    }
    let top = read(&workspace.join(FILE))?;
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

pub(in crate) fn write(workspace: &Path) -> io::Result<bool> {
    match state(workspace)? {
        State::Imported | State::Linked => return Ok(false),
        State::Missing | State::Absent => {}
    }
    let text = read(&workspace.join(FILE))?.unwrap_or_default();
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
    dx_atomic_fs::write_atomic(&target(workspace, FILE)?, out.as_bytes())?;
    Ok(true)
}

pub(in crate) fn refresh(workspace: &Path) -> io::Result<bool> {
    if fs::symlink_metadata(workspace.join(FILE)).is_err() {
        return Ok(false);
    }
    write(workspace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn refresh_leaves_an_absent_file_and_imports_into_an_existing_one() {
        let dir = scratch("dx-claude-md-refresh-").unwrap();
        assert!(!refresh(dir.path()).expect("absent"));
        assert!(!dir.path().join(FILE).exists());
        fs::write(dir.path().join(FILE), "# Mine\n").expect("write");
        assert!(refresh(dir.path()).expect("existing"));
        let text = fs::read_to_string(dir.path().join(FILE)).expect("read");
        assert!(text.contains(IMPORT), "{text}");
    }

    use dx_test_scratch::scratch;

    fn put(dir: &Path, rel: &str, text: &str) {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(path, text).expect("write");
    }

    fn get(dir: &Path, rel: &str) -> String {
        fs::read_to_string(dir.join(rel)).expect("read")
    }

    #[test]
    fn an_absent_file_is_created() {
        let dir = scratch("dx-claude-md-absent-").unwrap();
        assert_eq!(state(dir.path()).expect("state"), State::Absent);
        assert!(write(dir.path()).expect("write"));
        assert_eq!(get(dir.path(), FILE), "@AGENTS.md\n");
        assert!(!write(dir.path()).expect("again"));
    }

    #[test]
    fn a_directory_in_place_of_the_file_is_an_error() {
        let dir = scratch("dx-claude-md-dir-").unwrap();
        fs::create_dir_all(dir.path().join(FILE)).expect("dir");
        drop(state(dir.path()).expect_err("expected an error"));
    }

    #[test]
    fn an_existing_file_gets_the_line_appended() {
        let dir = scratch("dx-claude-md-append-").unwrap();
        put(dir.path(), FILE, "# Mine\n");
        assert!(write(dir.path()).expect("write"));
        assert_eq!(get(dir.path(), FILE), "# Mine\n\n@AGENTS.md\n");
        put(dir.path(), FILE, "# Mine\r\ntext");
        assert!(write(dir.path()).expect("write"));
        assert_eq!(
            get(dir.path(), FILE),
            "# Mine\r\ntext\r\n\r\n@AGENTS.md\r\n"
        );
    }

    #[test]
    fn an_existing_import_is_left_alone() {
        let dir = scratch("dx-claude-md-present-").unwrap();
        put(dir.path(), FILE, "Read @AGENTS.md first\n");
        assert_eq!(state(dir.path()).expect("state"), State::Imported);
        assert!(!write(dir.path()).expect("write"));
        assert_eq!(get(dir.path(), FILE), "Read @AGENTS.md first\n");
    }

    #[test]
    fn imports_in_fences_and_backticks_do_not_count() {
        let dir = scratch("dx-claude-md-fence-").unwrap();
        put(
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
        let dir = scratch("dx-claude-md-nested-").unwrap();
        put(dir.path(), NESTED, "@../AGENTS.md\n");
        assert_eq!(state(dir.path()).expect("state"), State::Imported);
        assert!(!write(dir.path()).expect("write"));
        assert!(!dir.path().join(FILE).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_agents_is_never_written() {
        let dir = scratch("dx-claude-md-link-").unwrap();
        put(dir.path(), AGENTS, "# Agents\n");
        std::os::unix::fs::symlink(AGENTS, dir.path().join(FILE)).expect("link");
        assert_eq!(state(dir.path()).expect("state"), State::Linked);
        assert!(!write(dir.path()).expect("write"));
        assert_eq!(get(dir.path(), AGENTS), "# Agents\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_symlink_to_agents_is_never_written() {
        let dir = scratch("dx-claude-md-dangling-").unwrap();
        std::os::unix::fs::symlink(AGENTS, dir.path().join(FILE)).expect("link");
        assert!(!write(dir.path()).expect("write"));
        assert!(!dir.path().join(AGENTS).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_another_file_is_written_through() {
        let dir = scratch("dx-claude-md-other-").unwrap();
        put(dir.path(), "docs/memory.md", "# Memory\n");
        std::os::unix::fs::symlink("docs/memory.md", dir.path().join(FILE)).expect("link");
        assert!(write(dir.path()).expect("write"));
        assert_eq!(
            get(dir.path(), "docs/memory.md"),
            "# Memory\n\n@AGENTS.md\n"
        );
        assert!(
            fs::symlink_metadata(dir.path().join(FILE))
                .expect("meta")
                .file_type()
                .is_symlink()
        );
    }
}
