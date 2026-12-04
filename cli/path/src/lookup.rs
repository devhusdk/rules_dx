use core::iter;
use crate::host::EXECUTABLE_SUFFIXES;
use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[must_use]
/// Find in.
#[inline]
pub fn find_in<S>(path: &OsStr, names: &[S]) -> Option<PathBuf>
where
    S: AsRef<Path>,
{
    env::split_paths(path).find_map(|dir| {
        if dir.as_os_str().is_empty() {
            return None;
        }
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|candidate| candidate.is_file())
    })
}

#[must_use]
/// Find command in.
#[inline]
pub fn find_command_in(path: &OsStr, command: &str) -> Option<PathBuf> {
    let suffixes: &[&str] = if cfg!(windows) {
        EXECUTABLE_SUFFIXES
    } else {
        &[]
    };
    find_in(path, &command_names(command, suffixes))
}

fn command_names(command: &str, suffixes: &[&str]) -> Vec<String> {
    iter::once(command.to_owned())
        .chain(suffixes.iter().map(|suffix| format!("{command}{suffix}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::ffi::OsStr;

    use super::{command_names, find_command_in, find_in};

    #[test]
    fn a_command_is_its_bare_name_then_each_suffix() {
        assert_eq!(command_names("dx", &[]), ["dx"]);
        assert_eq!(
            command_names("dx", &[".exe", ".cmd"]),
            ["dx", "dx.exe", "dx.cmd"]
        );
    }

    #[test]
    fn find_command_in_takes_the_host_executable_suffixes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().as_os_str();
        assert_eq!(find_command_in(path, "dx"), None);
        fs::write(dir.path().join("dx.exe"), b"x").unwrap();
        let want = cfg!(windows).then(|| dir.path().join("dx.exe"));
        assert_eq!(find_command_in(path, "dx"), want);
        fs::write(dir.path().join("dx"), b"x").unwrap();
        assert_eq!(find_command_in(path, "dx"), Some(dir.path().join("dx")));
        assert_eq!(find_command_in(OsStr::new(""), "dx"), None);
    }

    #[test]
    fn finds_files_in_path_order_and_ignores_directories() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let path = env::join_paths([first.path(), second.path()]).unwrap();

        assert_eq!(find_in(&path, &["tool"]), None);
        fs::create_dir_all(first.path().join("tool")).unwrap();
        assert_eq!(find_in(&path, &["tool"]), None);

        fs::write(second.path().join("tool"), b"x").unwrap();
        assert_eq!(find_in(&path, &["tool"]), Some(second.path().join("tool")));

        fs::write(first.path().join("tool.cmd"), b"x").unwrap();
        assert_eq!(
            find_in(&path, &["tool", "tool.cmd"]),
            Some(first.path().join("tool.cmd"))
        );
    }

    #[test]
    fn empty_path_or_names_find_nothing() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("tool"), b"x").unwrap();
        assert_eq!(find_in(OsStr::new(""), &["tool"]), None);
        let no_names: [&str; 0] = [];
        assert_eq!(find_in(dir.path().as_os_str(), &no_names), None);
    }

    #[test]
    fn an_empty_path_entry_does_not_search_the_working_directory() {
        let here = tempfile::NamedTempFile::new_in(".").unwrap();
        let name = here.path().file_name().unwrap().to_owned();
        for path in ["", ":", "::"] {
            assert_eq!(find_in(OsStr::new(path), &[&name]), None, "{path:?}");
        }
    }
}
