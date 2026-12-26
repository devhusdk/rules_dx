use super::unloaded::{broken_packages, names_main_package};
use crate::resolve::QueryRunner;
use alloc::collections::BTreeSet;
use dx_tool_sys::text::plain_stderr;
use std::io::{self, Write as _};
use std::path::Path;

#[derive(Default)]
pub(crate) struct Unfetched {
    pub(crate) loads: BTreeSet<String>,
    pub(crate) packages: BTreeSet<String>,
    pub(crate) repos: BTreeSet<String>,
    pub(crate) users: BTreeSet<String>,
}

pub(crate) fn unfetched(workspace: &Path, stderr: &[u8]) -> Unfetched {
    let mut found = Unfetched {
        packages: broken_packages(workspace, stderr)
            .into_iter()
            .flatten()
            .map(|package| format!("//{package}:all-targets"))
            .collect(),
        ..Unfetched::default()
    };
    let text = plain_stderr(stderr);
    for line in text.lines().filter_map(|line| line.strip_prefix("ERROR: ")) {
        for (marker, end) in [
            ("no such package '@@", "//"),
            ("fetch of repository '", "'"),
        ] {
            if let Some(repo) = quoted_after(line, marker, end) {
                let _inserted = found.repos.insert(repo.to_owned());
            }
        }
        if !line.contains("download is disabled") {
            continue;
        }
        if let Some(user) = quoted_after(line, "referenced by '", "'") {
            let _user = found.users.insert(user.to_owned());
        } else if !names_main_package(workspace, line)
            && let Some(repo) = quoted_after(line, "no such package '@@", "//")
        {
            let _load = found.loads.insert(repo.to_owned());
        }
    }
    found
}

pub(super) fn quoted_after<'line>(line: &'line str, marker: &str, end: &str) -> Option<&'line str> {
    line.split_once(marker)
        .and_then(|(_, tail)| tail.split_once(end))
        .map(|(found, _)| found)
        .filter(|found| !found.is_empty())
}

pub(crate) fn launcher_head(argv: &[String]) -> Option<&[String]> {
    let verb = argv.iter().position(|arg| arg == "query")?;
    argv.get(..verb)
}

pub(crate) fn fetch_missing<'target>(
    runner: &dyn QueryRunner,
    head: &[String],
    build_options: &[String],
    cwd: &Path,
    users: impl IntoIterator<Item = &'target str>,
    loads: &BTreeSet<String>,
) -> io::Result<()> {
    let mut fetch = head.to_vec();
    fetch.push("fetch".to_owned());
    let mut users = users.into_iter().peekable();
    if users.peek().is_some() {
        let mut file = tempfile::NamedTempFile::new()?;
        for user in users {
            writeln!(file, "{user}")?;
        }
        drop(runner.run_query(
            &host_fetch_argv(fetch.clone(), build_options, file.path()),
            cwd,
        )?);
    }
    if !loads.is_empty() {
        drop(runner.run_query(&repo_fetch_argv(fetch, build_options, loads), cwd)?);
    }
    Ok(())
}

pub(crate) fn host_fetch_argv(
    fetch_head: Vec<String>,
    build_options: &[String],
    file: &Path,
) -> Vec<String> {
    fetch_argv(
        fetch_head,
        build_options,
        [format!("--target_pattern_file={}", file.display())],
    )
}

pub(crate) fn repo_fetch_argv(
    fetch_head: Vec<String>,
    build_options: &[String],
    repos: &BTreeSet<String>,
) -> Vec<String> {
    fetch_argv(
        fetch_head,
        build_options,
        repos.iter().map(|repo| format!("--repo=@@{repo}")),
    )
}

fn fetch_argv(
    mut fetch_head: Vec<String>,
    build_options: &[String],
    wanted: impl IntoIterator<Item = String>,
) -> Vec<String> {
    fetch_head.extend(build_options.iter().cloned());
    fetch_head.extend(crate::plan::shared_settings("fetch"));
    fetch_head.push("--keep_going".to_owned());
    fetch_head.extend(wanted);
    fetch_head
}
