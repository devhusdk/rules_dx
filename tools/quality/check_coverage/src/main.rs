extern crate alloc;

mod list;
mod results;

use core::iter::once;
use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_adopt::SourceTree;
use dx_module_bazel::IgnoredDirs;
use dx_plan::plan::quality::{QUALITY_COMMANDS, plan_shared_build};
use dx_plan::plan::{Consumer, Selection};
use dx_plan::resolve::ResolvedScope;
use dx_process::Scope;
use dx_process_core::{capture, lifecycle};

use list::{List, lost};
use results::{Failures, Results, read_results};

const QUERY_TIMEOUT: Duration = Duration::from_secs(3600);

const USAGE: &str = "usage: check_coverage --record LIST [DIR]... | --lost BEFORE AFTER";

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let caller = dx_host_env::caller_dir(|name| env::var_os(name));
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut out = io::stdout().lock();
    let message = match words.as_slice() {
        ["--record", list, dirs @ ..] => record(&caller.join(list), dirs)?,
        ["--lost", before, after] => compare(&caller.join(before), &caller.join(after), &mut out)?,
        _ => return Err(USAGE.to_owned()),
    };
    writeln!(out, "{message}").map_err(|error| format!("writing stdout: {error}"))
}

fn compare(before: &Path, after: &Path, out: &mut dyn io::Write) -> Result<String, String> {
    let lost = lost(&read_list(before)?, &read_list(after)?);
    for line in &lost {
        writeln!(out, "{line}").map_err(|error| format!("writing stdout: {error}"))?;
    }
    if lost.is_empty() {
        Ok(format!("{} lost no check", after.display()))
    } else {
        Err(format!(
            "{} lost or cannot show {} of the checks in {}",
            after.display(),
            lost.len(),
            before.display()
        ))
    }
}

fn read_list(path: &Path) -> Result<List, String> {
    fs::read_to_string(path)
        .map_err(|error| error.to_string())
        .and_then(|text| List::parse(&text))
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn record(target: &Path, dirs: &[&str]) -> Result<String, String> {
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or("run this with `bazel run`")?;
    let dirs: Vec<&str> = dirs.iter().map(|dir| dir.trim_end_matches('/')).collect();
    let scopes = scopes(&dirs);
    let bep = target.with_added_extension("bep");
    let found = build(&workspace, &bep, &scopes, &scopes, Failures::Fatal)?;
    let manual = manual_fixtures(&workspace, &scopes)?;
    let fixtures = if manual.is_empty() {
        Results::default()
    } else {
        build(&workspace, &bep, &manual, &scopes, Failures::Listed)?
    };
    let files = tracked_files(&workspace, &dirs)?;
    let list = List::new(found.checked, fixtures.checked, fixtures.unbuilt, &files)?;
    dx_atomic_fs::write_atomic(target, list.to_string().as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", target.display()))?;
    Ok(format!("wrote {}: {}", target.display(), list.summary()))
}

fn scopes(dirs: &[&str]) -> Vec<String> {
    if dirs.is_empty() {
        vec!["//...".to_owned()]
    } else {
        dirs.iter().map(|dir| format!("//{dir}/...")).collect()
    }
}

fn build(
    workspace: &Path,
    bep: &Path,
    targets: &[String],
    scopes: &[String],
    failures: Failures,
) -> Result<Results, String> {
    let mut marks = dx_adopt::consumer_quality_marks(&SourceTree::settled(workspace), scopes)
        .map_err(|error| error.to_string())?
        .found;
    marks.extend(dx_families::rule_kind_marks());
    let resolved = ResolvedScope {
        excluded: Vec::new(),
        kept: Vec::new(),
        scope: Scope::Labels(targets.to_vec()),
        targets: targets.to_vec(),
    };
    let argv = plan_shared_build(
        &QUALITY_COMMANDS,
        &resolved,
        &[],
        bep.to_str().ok_or("the list needs a UTF-8 path")?,
        &[],
        Selection {
            consumer: Some(Consumer { extensions: &marks }),
            ..Selection::default()
        },
    )
    .map_err(|error| error.to_string())?
    .argv;
    remove(bep)?;
    let (program, options) = argv.split_first().ok_or("the plan has no command")?;
    let exit =
        lifecycle::run_command_streamed(Command::new(program).args(options).current_dir(workspace))
            .map_err(|error| format!("bazel cannot start: {error}"))?;
    let results = read_results(bep, workspace, exit.code(), failures);
    remove(bep)?;
    results
}

fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(format!("cannot remove {}: {error}", path.display()))
        }
        _ => Ok(()),
    }
}

fn manual_fixtures(workspace: &Path, scopes: &[String]) -> Result<Vec<String>, String> {
    let query = format!(
        r#"attr(tags, "[\[ ]manual[,\]]", kind("^_real_source_target rule$", {}))"#,
        scopes.join(" + ")
    );
    let found = capture::run_checked(
        Command::new(dx_process_core::launcher_argv0())
            .args(["query", "--output=label", &query])
            .current_dir(workspace),
        QUERY_TIMEOUT,
    )
    .map_err(|error| format!("cannot list the manual fixtures: {error}"))?;
    Ok(found.stdout_text().lines().map(str::to_owned).collect())
}

fn tracked_files(workspace: &Path, dirs: &[&str]) -> Result<Vec<String>, String> {
    let args: Vec<&str> = ["ls-files", "-z", "--"]
        .into_iter()
        .chain(dirs.iter().copied())
        .collect();
    let listed = capture::run_git(workspace, &args)
        .map_err(|error| format!("cannot list the tracked files: {error}"))?;
    let listed = String::from_utf8(listed)
        .map_err(|error| format!("a tracked file has no UTF-8 name: {error}"))?;
    let ignored = IgnoredDirs::read(workspace).map_err(|error| error.to_string())?;
    Ok(listed
        .split_terminator('\0')
        .filter(|path| !ignored.ignores_file(path) && is_checkable(path))
        .map(str::to_owned)
        .collect())
}

fn is_checkable(path: &str) -> bool {
    !dx_adopt::families_of(once(path)).is_empty()
}

#[cfg(test)]
mod tests {
    use super::{compare, is_checkable};
    use std::fs;

    #[test]
    fn lost_checks_are_printed_and_fail() {
        const BEFORE: &str =
            "checked\ta.py\truff\tlint\nmanual\tm.py\truff\tlint\nunbuilt\t//a:bad\n";
        struct Case {
            name: &'static str,
            after: Option<&'static str>,
            printed: &'static str,
            passes: bool,
        }
        let cases = [
            Case {
                name: "same list",
                after: Some(BEFORE),
                printed: "",
                passes: true,
            },
            Case {
                name: "a new pair, a fixture that builds now, and a manual pair that is no longer manual",
                after: Some(
                    "checked\ta.py\truff\tlint\nchecked\tb.py\truff\tlint\nchecked\tm.py\truff\tlint\n",
                ),
                printed: "",
                passes: true,
            },
            Case {
                name: "another kind of check does not replace the lost one",
                after: Some(
                    "checked\ta.py\truff\tformat\nmanual\tm.py\truff\tlint\nunchecked\tb.py\n",
                ),
                printed: "checked\ta.py\truff\tlint\n",
                passes: false,
            },
            Case {
                name: "only a manual fixture still has the check",
                after: Some(
                    "checked\tb.py\truff\tlint\nmanual\ta.py\truff\tlint\nmanual\tm.py\truff\tlint\n",
                ),
                printed: "checked\ta.py\truff\tlint\n",
                passes: false,
            },
            Case {
                name: "a fixture that no longer builds",
                after: Some("checked\ta.py\truff\tlint\nunbuilt\t//a:new\n"),
                printed: "manual\tm.py\truff\tlint\nunbuilt\t//a:new\n",
                passes: false,
            },
            Case {
                name: "a list without checks",
                after: Some("unchecked\ta.py\n"),
                printed: "",
                passes: false,
            },
            Case {
                name: "a cut line",
                after: Some("checked\ta.py\truff\tlint\nchecked\tb.py\n"),
                printed: "",
                passes: false,
            },
            Case {
                name: "no list",
                after: None,
                printed: "",
                passes: false,
            },
        ];
        for Case {
            name,
            after,
            printed,
            passes,
        } in cases
        {
            let dir = dx_test_scratch::tempdir("check_coverage");
            let [old, new] = ["before", "after"].map(|side| dir.path().join(side));
            fs::write(&old, BEFORE).expect(name);
            if let Some(text) = after {
                fs::write(&new, text).expect(name);
            }
            let mut out = Vec::new();
            assert_eq!(compare(&old, &new, &mut out).is_ok(), passes, "{name}");
            assert_eq!(String::from_utf8(out).expect(name), printed, "{name}");
        }
    }

    #[test]
    fn a_file_of_a_language_is_checkable() {
        for (path, expected) in [
            ("a/b.py", true),
            ("a/BUILD.bazel", true),
            ("a/Dockerfile", true),
            ("a/logo.png", false),
            ("a/.gitkeep", false),
        ] {
            assert_eq!(is_checkable(path), expected, "{path}");
        }
    }
}
