use core::iter;
use dx_path_core::host::{EXECUTABLE_SUFFIXES, Os};
use std::env::{self, JoinPathsError};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

#[must_use]
#[inline]
pub fn find_in<S>(path: &OsStr, names: &[S]) -> Option<PathBuf>
where
    S: AsRef<Path>,
{
    matches_in(path, names).next()
}

fn matches_in<S>(path: &OsStr, names: &[S]) -> impl Iterator<Item = PathBuf>
where
    S: AsRef<Path>,
{
    search_dirs(path).filter_map(move |dir| {
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|candidate| candidate.is_file())
    })
}

fn search_dirs(path: &OsStr) -> impl Iterator<Item = PathBuf> {
    env::split_paths(path).filter(|dir| !dir.as_os_str().is_empty())
}

#[must_use]
#[inline]
pub fn find_command_in(path: &OsStr, command: &str, os: Os) -> Option<PathBuf> {
    find_in(path, &command_names(command, suffixes(os)))
}

#[must_use]
#[inline]
pub fn commands_in(path: &OsStr, command: &str, os: Os) -> Vec<PathBuf> {
    matches_in(path, &command_names(command, suffixes(os))).collect()
}

fn suffixes(os: Os) -> &'static [&'static str] {
    if os == Os::Windows {
        EXECUTABLE_SUFFIXES
    } else {
        &[]
    }
}

#[inline]
pub fn join_around<F, B>(front: F, existing: &OsStr, back: B) -> Result<OsString, JoinPathsError>
where
    F: IntoIterator<Item = PathBuf>,
    B: IntoIterator<Item = PathBuf>,
{
    env::join_paths(
        front
            .into_iter()
            .chain(env::split_paths(existing))
            .chain(back),
    )
}

fn command_names(command: &str, suffixes: &[&str]) -> Vec<String> {
    suffixes
        .iter()
        .map(|suffix| format!("{command}{suffix}"))
        .chain(iter::once(command.to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use core::iter;
    use std::env;
    use std::ffi::OsStr;
    use std::fs;
    use std::path::Path;

    use super::{command_names, commands_in, find_command_in, find_in, join_around, search_dirs};
    use dx_path_core::host::Os;

    #[test]
    fn a_command_is_each_suffix_then_its_bare_name() {
        assert_eq!(command_names("dx", &[]), ["dx"]);
        assert_eq!(
            command_names("dx", &[".exe", ".cmd"]),
            ["dx.exe", "dx.cmd", "dx"]
        );
    }

    #[test]
    fn find_command_in_takes_the_executable_suffixes_of_the_os() {
        let dir = dx_test_scratch::tempdir("dx-path-lookup-");
        let path = dir.path().as_os_str();
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            assert_eq!(find_command_in(path, "dx", os), None);
        }
        fs::write(dir.path().join("dx.exe"), b"x").unwrap();
        assert_eq!(find_command_in(path, "dx", Os::Linux), None);
        assert_eq!(find_command_in(path, "dx", Os::Macos), None);
        assert_eq!(
            find_command_in(path, "dx", Os::Windows),
            Some(dir.path().join("dx.exe"))
        );
        fs::write(dir.path().join("dx"), b"x").unwrap();
        for (os, command, file) in [
            (Os::Linux, "dx", "dx"),
            (Os::Macos, "dx", "dx"),
            (Os::Windows, "dx", "dx.exe"),
            (Os::Windows, "dx.exe", "dx.exe"),
        ] {
            assert_eq!(
                find_command_in(path, command, os),
                Some(dir.path().join(file)),
                "{os:?} {command}"
            );
        }
        assert_eq!(find_command_in(OsStr::new(""), "dx", Os::Windows), None);
    }

    #[test]
    fn finds_files_in_path_order_and_ignores_directories() {
        let first = dx_test_scratch::tempdir("dx-path-lookup-");
        let second = dx_test_scratch::tempdir("dx-path-lookup-");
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
    fn commands_in_lists_one_match_for_each_directory_in_path_order() {
        let first = dx_test_scratch::tempdir("dx-path-lookup-");
        let second = dx_test_scratch::tempdir("dx-path-lookup-");
        let path = env::join_paths([first.path(), second.path()]).unwrap();
        for file in [
            first.path().join("dx.exe"),
            second.path().join("dx"),
            second.path().join("dx.cmd"),
        ] {
            fs::write(file, b"x").unwrap();
        }
        assert_eq!(
            commands_in(&path, "dx", Os::Linux),
            [second.path().join("dx")]
        );
        assert_eq!(
            commands_in(&path, "dx", Os::Windows),
            [first.path().join("dx.exe"), second.path().join("dx.cmd")]
        );
    }

    #[test]
    fn empty_path_or_names_find_nothing() {
        let dir = dx_test_scratch::tempdir("dx-path-lookup-");
        fs::write(dir.path().join("tool"), b"x").unwrap();
        assert_eq!(find_in(OsStr::new(""), &["tool"]), None);
        let no_names: [&str; 0] = [];
        assert_eq!(find_in(dir.path().as_os_str(), &no_names), None);
    }

    #[test]
    fn empty_path_entries_are_never_searched() {
        for count in 1..=3 {
            let path = env::join_paths(iter::repeat_n("", count)).unwrap();
            assert_eq!(search_dirs(&path).count(), 0, "{path:?}");
        }
        let path = env::join_paths(["", "bin", ""]).unwrap();
        assert_eq!(search_dirs(&path).collect::<Vec<_>>(), [Path::new("bin")]);
    }

    #[test]
    fn join_around_keeps_existing_between_front_and_back() {
        let existing = env::join_paths(["/b", "/c"]).unwrap();
        let joined = join_around(
            [Path::new("/a").to_path_buf()],
            &existing,
            [Path::new("/d").to_path_buf()],
        )
        .unwrap();
        let dirs: Vec<_> = env::split_paths(&joined).collect();
        assert_eq!(
            dirs,
            [
                Path::new("/a"),
                Path::new("/b"),
                Path::new("/c"),
                Path::new("/d")
            ]
        );
    }
}
