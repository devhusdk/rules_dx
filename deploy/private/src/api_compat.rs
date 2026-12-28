use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_process_core::capture::{self, RunError};
use dx_semver::Version;
use dx_tool_sys::text::strip_ansi;

use crate::Env;
use crate::http;

const REPORT_LINES: usize = 40;

const FAILURE_LINES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ApiCheckMode {
    Fail,
    Off,
    Warn,
}

impl ApiCheckMode {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "warn" => Some(Self::Warn),
            "fail" => Some(Self::Fail),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bump {
    Major,
    Minor,
    Patch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Baseline {
    Git,
    Registry,
}

impl Baseline {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "registry" => Some(Self::Registry),
            "git" => Some(Self::Git),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Compared {
        previous: String,
        changes: Vec<String>,
    },
    FirstRelease,
    Incomplete {
        previous: String,
        changes: Vec<String>,
        unchecked: Vec<String>,
    },
    Skipped(String),
    ToolFailed {
        previous: String,
        tool: &'static str,
        lines: Vec<String>,
    },
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ApiCheckError {
    #[error("{rule}: api compat: {reason} ({previous} -> {next})")]
    Refused {
        rule: String,
        reason: String,
        previous: String,
        next: String,
    },
    #[error("{source}")]
    Client { source: dx_http::Error },
    #[error("{source}")]
    Export { source: PathIoError },
    #[error("{source}")]
    Git { source: RunError },
    #[error("cannot query {url}: {source}")]
    Query { url: String, source: dx_http::Error },
}

fn required_bump(previous: &str, next: &str) -> Option<Bump> {
    let old = Version::parse(previous).ok()?;
    let new = Version::parse(next).ok()?;
    let bump = if old.major() != new.major() || (old.major() == 0 && old.minor() != new.minor()) {
        Bump::Major
    } else if old.minor() != new.minor() {
        Bump::Minor
    } else {
        Bump::Patch
    };
    Some(bump)
}

fn breaking_refusal(mode: ApiCheckMode, bump: Option<Bump>, breaking: usize) -> Option<String> {
    if mode != ApiCheckMode::Fail || breaking == 0 || bump == Some(Bump::Major) {
        return None;
    }
    Some(format!(
        "{breaking} breaking API change(s) need a major version bump"
    ))
}

fn unchecked_refusal(mode: ApiCheckMode, bump: Option<Bump>, unchecked: usize) -> Option<String> {
    if mode != ApiCheckMode::Fail || unchecked == 0 || bump == Some(Bump::Major) {
        return None;
    }
    Some(format!("{unchecked} module(s) could not be checked"))
}

fn failure_refusal(mode: ApiCheckMode, bump: Option<Bump>, tool: &str) -> Option<String> {
    if mode != ApiCheckMode::Fail || bump == Some(Bump::Major) {
        return None;
    }
    Some(format!("{tool} failed, so the API was not compared"))
}

pub(crate) fn highest_below<'input, Versions>(versions: Versions, next: &str) -> Option<String>
where
    Versions: IntoIterator<Item = &'input str>,
{
    let limit = Version::parse(next).ok()?;
    versions
        .into_iter()
        .map(str::trim)
        .filter_map(|version| {
            let parsed = Version::parse(version).ok()?;
            (!parsed.is_prerelease() && parsed < limit).then(|| (parsed, version.to_owned()))
        })
        .max()
        .map(|(_, version)| version)
}

pub(crate) fn latest_published(index_body: &str, next: &str) -> Option<String> {
    let versions: Vec<String> = index_body
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|entry| !entry["yanked"].as_bool().unwrap_or(false))
        .filter_map(|entry| {
            entry
                .get("vers")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    highest_below(versions.iter().map(String::as_str), next)
}

fn previous_tag(tags: &str, next: &str) -> Option<String> {
    highest_below(
        tags.lines().filter_map(|tag| tag.trim().strip_prefix('v')),
        next,
    )
    .map(|version| format!("v{version}"))
}

pub(crate) fn previous_release(metadata: &str, next: &str) -> Option<String> {
    let versions = metadata
        .split("<version>")
        .skip(1)
        .filter_map(|part| part.split("</version>").next());
    highest_below(versions, next)
}

pub(crate) fn conclude(
    rule: &str,
    mode: ApiCheckMode,
    next: &str,
    outcome: Outcome,
) -> Result<(), ApiCheckError> {
    if mode == ApiCheckMode::Off {
        return Ok(());
    }
    let bump_from = |previous: &str| {
        required_bump(
            previous.trim_start_matches('v'),
            next.trim_start_matches('v'),
        )
    };
    let refuse = |reason: String, previous: String| {
        Err(ApiCheckError::Refused {
            rule: rule.to_owned(),
            reason,
            previous,
            next: next.to_owned(),
        })
    };
    let (previous, changes, unchecked) = match outcome {
        Outcome::FirstRelease => {
            drop(writeln!(
                io::stdout(),
                "api compat: no earlier release; passed (first release)"
            ));
            return Ok(());
        }
        Outcome::Skipped(why) => {
            drop(writeln!(io::stdout(), "api compat: skipped: {why}"));
            return Ok(());
        }
        Outcome::ToolFailed {
            previous,
            tool,
            lines,
        } => {
            drop(writeln!(
                io::stdout(),
                "api compat: {tool} failed, nothing compared ({previous} -> {next})"
            ));
            for line in &lines {
                drop(writeln!(io::stdout(), "api compat: {tool}: {line}"));
            }
            return failure_refusal(mode, bump_from(&previous), tool)
                .map_or(Ok(()), |reason| refuse(reason, previous));
        }
        Outcome::Compared { previous, changes } => (previous, changes, Vec::new()),
        Outcome::Incomplete {
            previous,
            changes,
            unchecked,
        } => (previous, changes, unchecked),
    };
    let count = changes.len();
    drop(writeln!(
        io::stdout(),
        "api compat: {count} breaking change(s) against {previous} ({previous} -> {next})"
    ));
    for change in changes.iter().take(REPORT_LINES) {
        drop(writeln!(io::stdout(), "api compat: - {change}"));
    }
    if count > REPORT_LINES {
        drop(writeln!(
            io::stdout(),
            "api compat: - ... and {} more",
            count.saturating_sub(REPORT_LINES)
        ));
    }
    for line in &unchecked {
        drop(writeln!(io::stdout(), "api compat: {line}"));
    }
    let bump = bump_from(&previous);
    let refusal = breaking_refusal(mode, bump, count)
        .or_else(|| unchecked_refusal(mode, bump, unchecked.len()));
    refusal.map_or(Ok(()), |reason| refuse(reason, previous))
}

pub(crate) fn compared(
    previous: String,
    changes: Vec<String>,
    success: bool,
    tool: &'static str,
    output: &str,
) -> Outcome {
    if success || !changes.is_empty() {
        return Outcome::Compared { previous, changes };
    }
    Outcome::ToolFailed {
        previous,
        tool,
        lines: failure_lines(output),
    }
}

pub(crate) fn failure_lines(output: &str) -> Vec<String> {
    let plain = strip_ansi(output);
    let lines: Vec<&str> = plain
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let tail = lines.len().saturating_sub(FAILURE_LINES);
    let is_error = |line: &str| {
        line.get(.."error".len())
            .is_some_and(|start| start.eq_ignore_ascii_case("error"))
    };
    let errors: Vec<&str> = lines
        .iter()
        .take(tail)
        .copied()
        .filter(|line| is_error(line))
        .take(FAILURE_LINES)
        .collect();
    errors
        .iter()
        .chain(lines.iter().skip(tail))
        .map(|line| (*line).to_owned())
        .collect()
}

pub(crate) fn workspace_dir(env: &Env) -> PathBuf {
    env.var_os("BUILD_WORKSPACE_DIRECTORY")
        .map_or_else(|| ".".into(), PathBuf::from)
}

pub(crate) fn previous_git_tag(
    workspace: &Path,
    next: &str,
) -> Result<Option<String>, ApiCheckError> {
    let output = capture::run_checked(
        capture::git(workspace).args(["tag", "--list", "v*"]),
        capture::DEFAULT_TIMEOUT,
    )
    .map_err(|source| ApiCheckError::Git { source })?;
    Ok(previous_tag(&output.stdout_text(), next))
}

pub(crate) fn fetch(url: &str, limit: u64) -> Result<Option<Vec<u8>>, ApiCheckError> {
    let client = http::client().map_err(|source| ApiCheckError::Client { source })?;
    fetch_with(&client, url, limit)
}

pub(crate) fn fetch_with(
    client: &dx_http::Client,
    url: &str,
    limit: u64,
) -> Result<Option<Vec<u8>>, ApiCheckError> {
    match client.bytes(url, &[], limit) {
        Ok(body) => Ok(Some(body)),
        Err(dx_http::Error::Status {
            code: 404 | 410,
            url: _url,
        }) => Ok(None),
        Err(source) => Err(ApiCheckError::Query {
            url: url.to_owned(),
            source,
        }),
    }
}

pub(crate) fn fetch_to(url: &str, dest: &Path, limit: u64) -> Result<bool, ApiCheckError> {
    let client = http::client().map_err(|source| ApiCheckError::Client { source })?;
    fetch_to_with(&client, url, dest, limit)
}

pub(crate) fn fetch_to_with(
    client: &dx_http::Client,
    url: &str,
    dest: &Path,
    limit: u64,
) -> Result<bool, ApiCheckError> {
    match client.download_to(url, &[], dest, limit) {
        Ok(_) => Ok(true),
        Err(dx_http::Error::Status {
            code: 404 | 410,
            url: _url,
        }) => Ok(false),
        Err(source) => Err(ApiCheckError::Query {
            url: url.to_owned(),
            source,
        }),
    }
}

pub(crate) fn export_git_dir(
    workspace: &Path,
    rel_dir: &str,
    rev: &str,
    dest: &Path,
    marker: &str,
) -> Result<bool, ApiCheckError> {
    let git = |args: &[&str]| -> Result<Vec<u8>, ApiCheckError> {
        capture::run_checked(capture::git(workspace).args(args), capture::DEFAULT_TIMEOUT)
            .map(|output| output.stdout)
            .map_err(|source| ApiCheckError::Git { source })
    };
    let dir = rel_dir.trim_matches('/');
    let spec = if dir.is_empty() { "." } else { dir };
    let listing = git(&["ls-tree", "-r", "-z", "--full-name", rev, "--", spec])?;
    let mut found = false;
    for raw in listing
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
    {
        let entry = String::from_utf8_lossy(raw);
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        let mut fields = meta.split(' ');
        let (Some(mode), Some(_), Some(oid)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        let rel = if dir.is_empty() {
            path
        } else {
            match path
                .strip_prefix(dir)
                .and_then(|stripped| stripped.strip_prefix('/'))
            {
                Some(rel) => rel,
                None => continue,
            }
        };
        if mode == "120000" || mode == "160000" {
            drop(writeln!(
                io::stdout(),
                "api compat: skipped {path} at {rev} (symlink or submodule)"
            ));
            continue;
        }
        let blob = git(&["cat-file", "blob", oid])?;
        let target = dest.join(rel);
        if let Some(parent) = target.parent() {
            path_io::create_dir_all(parent).map_err(|source| ApiCheckError::Export { source })?;
        }
        path_io::write_scratch(&target, &blob)
            .map_err(|source| ApiCheckError::Export { source })?;
        found |= rel == marker;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_ecosystems::Ecosystem;
    use std::fs;

    use crate::test_support::scratch_dir;

    #[test]
    fn bump_follows_semver() {
        assert_eq!(required_bump("1.2.0", "1.2.1"), Some(Bump::Patch));
        assert_eq!(required_bump("1.2.0", "1.3.0"), Some(Bump::Minor));
        assert_eq!(required_bump("1.2.0", "2.0.0"), Some(Bump::Major));
        assert_eq!(required_bump("0.3.1", "0.4.0"), Some(Bump::Major));
        assert_eq!(required_bump("0.3.1", "0.3.2"), Some(Bump::Patch));
        assert_eq!(required_bump("1.2.0", "x"), None);
        assert_eq!(required_bump("1.2", "1.2.1"), Some(Bump::Patch));
        assert_eq!(required_bump("1.2.0-rc.1", "1.2.0"), Some(Bump::Patch));
    }

    #[test]
    fn breaking_fails_unless_major() {
        let fail = ApiCheckMode::Fail;
        assert!(breaking_refusal(fail, Some(Bump::Patch), 1).is_some());
        assert!(breaking_refusal(fail, Some(Bump::Minor), 2).is_some());
        assert!(breaking_refusal(fail, None, 1).is_some());
        assert_eq!(breaking_refusal(fail, Some(Bump::Major), 3), None);
        assert_eq!(breaking_refusal(fail, Some(Bump::Patch), 0), None);
        assert_eq!(
            breaking_refusal(ApiCheckMode::Warn, Some(Bump::Patch), 1),
            None
        );
        assert_eq!(
            breaking_refusal(ApiCheckMode::Off, Some(Bump::Patch), 1),
            None
        );
    }

    #[test]
    fn latest_published_skips_yanked_and_prerelease() {
        let body = "{\"vers\":\"1.0.0\",\"yanked\":false}\n{\"vers\":\"1.10.0\",\"yanked\":false}\n{\"vers\":\"1.11.0\",\"yanked\":true}\n{\"vers\":\"2.0.0-rc.1\",\"yanked\":false}\n";
        assert_eq!(latest_published(body, "3.0.0").as_deref(), Some("1.10.0"));
        assert_eq!(latest_published(body, "1.5.0").as_deref(), Some("1.0.0"));
        assert_eq!(latest_published("", "1.0.0"), None);
    }

    #[test]
    fn previous_tag_picks_highest_below_next() {
        let tags = "v1.2.0\nv1.10.0\nv2.0.0\nv1.11.0-rc.1\nnightly\n";
        assert_eq!(previous_tag(tags, "2.0.0").as_deref(), Some("v1.10.0"));
        assert_eq!(previous_tag(tags, "v2.0.1").as_deref(), Some("v2.0.0"));
        assert_eq!(previous_tag(tags, "1.0.0"), None);
    }

    #[test]
    fn previous_release_picks_highest_below_next() {
        let xml = "<versions><version>1.2.0</version><version>1.10.0</version><version>2.0.0</version><version>2.1.0-SNAPSHOT</version></versions>";
        assert_eq!(previous_release(xml, "2.0.0").as_deref(), Some("1.10.0"));
        assert_eq!(previous_release(xml, "3.0.0").as_deref(), Some("2.0.0"));
        assert_eq!(previous_release(xml, "1.0.0"), None);
        assert_eq!(previous_release("", "1.0.0"), None);
    }

    #[test]
    fn baseline_parses_registry_and_git() {
        assert_eq!(Baseline::parse("registry"), Some(Baseline::Registry));
        assert_eq!(Baseline::parse("git"), Some(Baseline::Git));
        assert_eq!(Baseline::parse("tag"), None);
    }

    #[test]
    fn highest_below_skips_prerelease_and_higher() {
        let versions = ["0.9.0", "1.4.2", "1.10.0", "2.0.0-rc.1", "2.0.0", "junk"];
        assert_eq!(highest_below(versions, "2.0.0").as_deref(), Some("1.10.0"));
        assert_eq!(highest_below(versions, "v2.1.0").as_deref(), Some("2.0.0"));
        assert_eq!(highest_below(versions, "0.9.0"), None);
        assert_eq!(highest_below(versions, "next"), None);
        let short = ["1.4", "1.5.0rc1", "1.5.0"];
        assert_eq!(highest_below(short, "1.5.0").as_deref(), Some("1.4"));
        assert_eq!(highest_below(short, "1.5.1").as_deref(), Some("1.5.0"));
        assert_eq!(highest_below(["1.4.0", "1.5.0"], "1.5.0.post1"), None);
        assert_eq!(
            highest_below(["1.4.0", "1.5.0.post1", "1.5.0"], "1.6.0").as_deref(),
            Some("1.5.0")
        );
    }

    fn found(previous: &str, changes: &[&str]) -> Outcome {
        Outcome::Compared {
            previous: previous.to_owned(),
            changes: changes.iter().map(|change| (*change).to_owned()).collect(),
        }
    }

    #[test]
    fn conclude_passes_a_first_release_and_a_skip() {
        let fail = ApiCheckMode::Fail;
        assert!(matches!(
            conclude("x_deploy", fail, "1.0.0", Outcome::FirstRelease),
            Ok(())
        ));
        let skipped = Outcome::Skipped("registry unreachable".to_owned());
        assert!(matches!(
            conclude("x_deploy", fail, "1.0.0", skipped),
            Ok(())
        ));
    }

    #[test]
    fn conclude_refuses_breaking_changes_without_a_major_bump() {
        let refused = conclude(
            "x_deploy",
            ApiCheckMode::Fail,
            "1.3.0",
            found("1.2.0", &["gone"]),
        );
        assert!(matches!(refused, Err(ApiCheckError::Refused { .. })));
        let message = refused.expect_err("refused").to_string();
        assert!(
            message.contains("1 breaking API change(s)") && message.contains("(1.2.0 -> 1.3.0)"),
            "{message}"
        );
        let refused_tags = conclude(
            "x_deploy",
            ApiCheckMode::Fail,
            "v1.3.0",
            found("v1.2.0", &["a", "b"]),
        );
        let tags = refused_tags.expect_err("refused").to_string();
        assert!(tags.contains("2 breaking API change(s)") && tags.contains("(v1.2.0 -> v1.3.0)"));
    }

    #[test]
    fn conclude_allows_a_major_bump_warn_off_and_no_changes() {
        let gone = || found("1.2.0", &["gone"]);
        assert!(matches!(
            conclude("x_deploy", ApiCheckMode::Fail, "2.0.0", gone()),
            Ok(())
        ));
        assert!(matches!(
            conclude("x_deploy", ApiCheckMode::Warn, "1.3.0", gone()),
            Ok(())
        ));
        assert!(matches!(
            conclude("x_deploy", ApiCheckMode::Off, "1.3.0", gone()),
            Ok(())
        ));
        assert!(matches!(
            conclude("x_deploy", ApiCheckMode::Fail, "1.2.1", found("1.2.0", &[])),
            Ok(())
        ));
    }

    #[test]
    fn conclude_refuses_an_unchecked_module_without_calling_it_breaking() {
        let incomplete = |changes: &[&str]| Outcome::Incomplete {
            previous: "1.2.0".to_owned(),
            changes: changes.iter().map(|change| (*change).to_owned()).collect(),
            unchecked: vec!["could not check pkg.sub: new syntax".to_owned()],
        };
        let run = |mode, next, changes| {
            conclude("x_deploy", mode, next, incomplete(changes)).map_err(|error| error.to_string())
        };
        assert_eq!(
            run(ApiCheckMode::Fail, "1.3.0", &[]),
            Err(
                "x_deploy: api compat: 1 module(s) could not be checked (1.2.0 -> 1.3.0)"
                    .to_owned()
            )
        );
        assert_eq!(
            run(ApiCheckMode::Fail, "1.3.0", &["gone"]),
            Err("x_deploy: api compat: 1 breaking API change(s) need a major version bump (1.2.0 -> 1.3.0)".to_owned())
        );
        assert_eq!(run(ApiCheckMode::Fail, "2.0.0", &[]), Ok(()));
        assert_eq!(run(ApiCheckMode::Warn, "1.3.0", &[]), Ok(()));
    }

    #[test]
    fn conclude_reports_a_tool_failure_without_calling_it_breaking() {
        let run = |mode, next| {
            let failed = Outcome::ToolFailed {
                previous: "1.2.0".to_owned(),
                tool: "t",
                lines: vec!["boom".to_owned()],
            };
            conclude("x_deploy", mode, next, failed).map_err(|error| error.to_string())
        };
        assert_eq!(
            run(ApiCheckMode::Fail, "1.3.0"),
            Err(
                "x_deploy: api compat: t failed, so the API was not compared (1.2.0 -> 1.3.0)"
                    .to_owned()
            )
        );
        assert_eq!(run(ApiCheckMode::Fail, "2.0.0"), Ok(()));
        assert_eq!(run(ApiCheckMode::Warn, "1.3.0"), Ok(()));
    }

    #[test]
    fn compared_keeps_a_tool_failure_apart_from_changes() {
        let run = |changes: &[&str], success, output| {
            compared(
                "1.2.0".to_owned(),
                changes.iter().map(|change| (*change).to_owned()).collect(),
                success,
                "t",
                output,
            )
        };
        assert_eq!(run(&[], true, "x"), found("1.2.0", &[]));
        assert_eq!(run(&["a"], false, "x"), found("1.2.0", &["a"]));
        for (output, lines) in [
            ("\nboom\n", vec!["boom"]),
            ("1\n2\n 3 \n\n4\n5\n6\n", vec!["2", "3", "4", "5", "6"]),
            (
                "start\n\u{1b}[31merror[E1]: a\u{1b}[39m\nnote\n1\n2\n3\n4\nerror: b\n",
                vec!["error[E1]: a", "1", "2", "3", "4", "error: b"],
            ),
        ] {
            assert_eq!(
                run(&[], false, output),
                Outcome::ToolFailed {
                    previous: "1.2.0".to_owned(),
                    tool: "t",
                    lines: lines.into_iter().map(str::to_owned).collect(),
                },
                "{output}"
            );
        }
    }

    #[test]
    fn export_git_dir_writes_only_the_directory() {
        let scratch = scratch_dir();
        let root = scratch.path();
        let repo = root.join("repo");
        fs::create_dir_all(repo.join("pkg/src")).expect("dirs");
        fs::create_dir_all(repo.join("other")).expect("dirs");
        fs::write(
            repo.join("pkg").join(Ecosystem::Cargo.manifest_name()),
            "[package]\n",
        )
        .expect("write");
        fs::write(repo.join("pkg/src/lib.rs"), "pub fn a() {}\n").expect("write");
        fs::write(repo.join("other/x.txt"), "x").expect("write");
        fs::write(
            repo.join("other").join(Ecosystem::Pub.manifest_name()),
            "name: x\n",
        )
        .expect("write");
        dx_test_git::init_main(&repo, &repo);
        drop(dx_test_git::git_ok(&repo, &repo, &["add", "."]));
        drop(dx_test_git::git_ok(
            &repo,
            &repo,
            &["commit", "-q", "-m", "x"],
        ));
        drop(dx_test_git::git_ok(&repo, &repo, &["tag", "v1.0.0"]));
        let dest = root.join("dest");
        assert!(
            export_git_dir(
                &repo,
                "pkg",
                "v1.0.0",
                &dest,
                Ecosystem::Cargo.manifest_name()
            )
            .expect("export")
        );
        assert_eq!(
            fs::read_to_string(dest.join("src/lib.rs")).expect("lib"),
            "pub fn a() {}\n"
        );
        assert!(dest.join(Ecosystem::Cargo.manifest_name()).exists());
        assert!(!dest.join("other").exists() && !dest.join("x.txt").exists());
        let missing = root.join("missing");
        assert!(
            !export_git_dir(
                &repo,
                "other",
                "v1.0.0",
                &missing,
                Ecosystem::Cargo.manifest_name()
            )
            .expect("export")
        );
        assert!(
            export_git_dir(
                &repo,
                "other",
                "v1.0.0",
                &root.join("pub"),
                Ecosystem::Pub.manifest_name()
            )
            .expect("export")
        );
        assert!(
            !export_git_dir(
                &repo,
                "nope",
                "v1.0.0",
                &missing,
                Ecosystem::Cargo.manifest_name()
            )
            .expect("export")
        );
        let status = capture::run_checked(
            capture::git(&repo).args(["status", "--porcelain"]),
            capture::DEFAULT_TIMEOUT,
        )
        .expect("status");
        assert!(status.stdout.is_empty(), "{:?}", status.stdout);
    }

    #[test]
    fn export_git_dir_reports_an_unwritable_dest() {
        let scratch = scratch_dir();
        let root = scratch.path();
        let repo = root.join("repo");
        fs::create_dir_all(repo.join("pkg/src")).expect("dirs");
        fs::write(repo.join("pkg/src/lib.rs"), "pub fn a() {}\n").expect("write");
        dx_test_git::init_main(&repo, &repo);
        drop(dx_test_git::git_ok(&repo, &repo, &["add", "."]));
        drop(dx_test_git::git_ok(
            &repo,
            &repo,
            &["commit", "-q", "-m", "x"],
        ));
        let blocker = root.join("blocker");
        fs::write(&blocker, "x").expect("write");
        let error = export_git_dir(
            &repo,
            "pkg",
            "HEAD",
            &blocker.join("dest"),
            Ecosystem::Cargo.manifest_name(),
        )
        .expect_err("dest under a file");
        assert!(matches!(error, ApiCheckError::Export { .. }), "{error:?}");
        assert!(error.to_string().starts_with("cannot create "), "{error}");
    }
}
