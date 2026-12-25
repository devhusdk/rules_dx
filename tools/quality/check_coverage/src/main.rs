extern crate alloc;

mod list;
mod results;

use core::iter::once;
use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_adopt::SourceTree;
use dx_module_bazel::IgnoredDirs;
use dx_plan::plan::quality::{QUALITY_COMMANDS, plan_shared_build};
use dx_plan::plan::{Consumer, Selection};
use dx_plan::resolve::ResolvedScope;
use dx_process::Scope;
use dx_process_core::{capture, lifecycle};

use list::{List, lost, not_compared};
use results::{Failures, Results, read_results};

const QUERY_TIMEOUT: Duration = Duration::from_secs(3600);

const USAGE: &str = "usage: check_coverage --record LIST [DIR]... | --lost BEFORE AFTER. A list shows only what this platform checks. Record and compare on each OS, and never compare the lists of two platforms.";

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
    let old = read_list(before)?;
    let lost = lost(&old, &read_list(after)?);
    let not_compared = not_compared(&old);
    for line in lost.iter().chain(&not_compared) {
        writeln!(out, "{line}").map_err(|error| format!("writing stdout: {error}"))?;
    }
    if lost.is_empty() && not_compared.is_empty() {
        Ok(format!("{} lost no check", after.display()))
    } else if lost.is_empty() {
        Ok(format!(
            "{} lost no check that both lists can show, but the {} lines above were not compared",
            after.display(),
            not_compared.len()
        ))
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
    let parent = target.parent().ok_or("the list needs a directory")?;
    let scratch = tempfile::tempdir_in(parent)
        .map_err(|error| format!("cannot write below {}: {error}", parent.display()))?;
    dx_plan::plan::set_pattern_dir(scratch.path());
    let bep = scratch.path().join("build.bep");
    let found = build(&workspace, &bep, &scopes, &scopes, Failures::Fatal)?;
    let manual = manual_targets(&workspace, &scopes)?;
    let by_label = if manual.is_empty() {
        Results::default()
    } else {
        build(&workspace, &bep, &manual, &scopes, Failures::Listed)?
    };
    let files = tracked_files(&workspace, &dirs)?;
    let list = List::new(found, by_label, &files)?;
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
    let (program, options) = argv.split_first().ok_or("the plan has no command")?;
    let exit =
        lifecycle::run_command_streamed(Command::new(program).args(options).current_dir(workspace))
            .map_err(|error| format!("bazel cannot start: {error}"))?;
    read_results(bep, workspace, exit.code(), failures)
}

fn manual_query(scopes: &[String]) -> [String; 3] {
    [
        "query".to_owned(),
        "--output=label".to_owned(),
        format!(r#"attr(tags, "[\[ ]manual[,\]]", {})"#, scopes.join(" + ")),
    ]
}

fn manual_targets(workspace: &Path, scopes: &[String]) -> Result<Vec<String>, String> {
    let found = capture::run_checked(
        Command::new(dx_process_core::launcher_argv0())
            .args(manual_query(scopes))
            .current_dir(workspace),
        QUERY_TIMEOUT,
    )
    .map_err(|error| format!("cannot list the manual targets: {error}"))?;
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
    use super::{compare, is_checkable, manual_query};
    use std::fs;

    #[test]
    fn lost_checks_are_printed_and_fail() {
        const BEFORE: &str =
            "checked\ta.py\truff\tlint\nmanual\tm.py\truff\tlint\nunbuilt\t//a:bad\n";
        const UNKNOWN: &str = "not compared, did not build for the first list: //a:bad\n";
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
                printed: UNKNOWN,
                passes: true,
            },
            Case {
                name: "a new pair, a fixture that builds now, and a manual pair that is no longer manual",
                after: Some(
                    "checked\ta.py\truff\tlint\nchecked\tb.py\truff\tlint\nchecked\tm.py\truff\tlint\n",
                ),
                printed: UNKNOWN,
                passes: true,
            },
            Case {
                name: "another kind of check does not replace the lost one",
                after: Some(
                    "checked\ta.py\truff\tformat\nmanual\tm.py\truff\tlint\nunchecked\tb.py\n",
                ),
                printed: "checked\ta.py\truff\tlint\nnot compared, did not build for the first list: //a:bad\n",
                passes: false,
            },
            Case {
                name: "only a manual fixture still has the check",
                after: Some(
                    "checked\tb.py\truff\tlint\nmanual\ta.py\truff\tlint\nmanual\tm.py\truff\tlint\n",
                ),
                printed: "checked\ta.py\truff\tlint\nnot compared, did not build for the first list: //a:bad\n",
                passes: false,
            },
            Case {
                name: "a fixture that no longer builds",
                after: Some("checked\ta.py\truff\tlint\nunbuilt\t//a:new\n"),
                printed: "manual\tm.py\truff\tlint\nunbuilt\t//a:new\nnot compared, did not build for the first list: //a:bad\n",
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
    fn only_a_full_comparison_says_that_nothing_is_lost() {
        const CHECK: &str = "checked\ta.py\truff\tlint\n";
        let dir = dx_test_scratch::tempdir("check_coverage");
        let [old, new] = ["before", "after"].map(|side| dir.path().join(side));
        fs::write(&new, CHECK).expect("after");
        let nothing_lost = format!("{} lost no check", new.display());
        for (gap, full) in [
            ("", true),
            ("skipped\t//a:windows\n", false),
            ("skipped\t//a:a\tswiftlint: skipped, no build\n", false),
            ("unbuilt\t//a:bad\n", false),
        ] {
            fs::write(&old, format!("{CHECK}{gap}")).expect("before");
            let mut out = Vec::new();
            let said = compare(&old, &new, &mut out).expect(gap);
            assert_eq!(said == nothing_lost, full, "{gap}: {said}");
            assert_eq!(out.is_empty(), full, "{gap}");
        }
    }

    #[test]
    fn manual_targets_of_every_rule_kind_are_asked_for() {
        assert_eq!(
            manual_query(&["//a/...".to_owned(), "//b/...".to_owned()]),
            [
                "query",
                "--output=label",
                r#"attr(tags, "[\[ ]manual[,\]]", //a/... + //b/...)"#,
            ]
        );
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
