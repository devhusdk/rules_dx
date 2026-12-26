extern crate alloc;

mod finder;
mod list;
mod results;

use alloc::collections::BTreeMap;
use core::iter::once;
use core::time::Duration;
use std::env;
use std::env::consts::{ARCH, OS};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_adopt::SourceTree;
use dx_module_bazel::IgnoredDirs;
use dx_plan::plan::quality::{QUALITY_COMMANDS, plan_shared_build};
use dx_plan::plan::{Consumer, Selection};
use dx_process_core::{capture, lifecycle};

use finder::{Bazel, check_targets, resolved};
use list::{List, Scope, changes, never_built, not_covered};
use results::{Failures, Results, read_results};

const QUERY_TIMEOUT: Duration = Duration::from_secs(3600);

const USAGE: &str = "\
usage: check_coverage --record LIST [DIR]...
       check_coverage --lost BEFORE AFTER [BEFORE AFTER]...

--record writes which target checks which file, with which tool, on this
platform. Without a DIR it covers the whole repo.

--lost compares two lists of the same directories and platform. It fails when
a check is lost, a target loses a check and no new target gets it, a file has
no check any more, or a target was skipped or not built. To cover those
targets, add the BEFORE and AFTER lists of another platform. A target that
does not build for the same cause in both lists is printed and does not fail.";

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let caller = dx_host_env::caller_dir(|name| env::var_os(name));
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut out = io::stdout().lock();
    let message = match words.as_slice() {
        ["--help"] => USAGE.to_owned(),
        ["--record", list, dirs @ ..] if !list.starts_with('-') => {
            record(&caller.join(list), dirs)?
        }
        ["--lost", lists @ ..] => {
            let lists: Vec<PathBuf> = lists.iter().map(|list| caller.join(list)).collect();
            compare(&lists, &mut out)?
        }
        _ => return Err(USAGE.to_owned()),
    };
    writeln!(out, "{message}").map_err(|error| format!("writing stdout: {error}"))
}

fn compare(paths: &[PathBuf], out: &mut dyn io::Write) -> Result<String, String> {
    let (pairs, rest) = paths.as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() {
        return Err(USAGE.to_owned());
    }
    let lists = pairs
        .iter()
        .map(|[before, after]| Ok([read_list(before)?, read_list(after)?]))
        .collect::<Result<Vec<[List; 2]>, String>>()?;
    same_scopes(&lists, pairs)?;
    let (mut lost, mut unchecked, mut unproven, mut broken) = (0_usize, 0_usize, 0_usize, 0_usize);
    for (index, ([before, after], names)) in lists.iter().zip(pairs).enumerate() {
        let found = changes(before, after);
        lost = lost.saturating_add(found.lost.len());
        unchecked = unchecked.saturating_add(found.unchecked.len());
        let [_, name] = names;
        for lines in [&found.lost, &found.unchecked, &found.owners] {
            print_lines(name, lines, out)?;
        }
        let others = || {
            lists
                .iter()
                .enumerate()
                .filter(move |(other, _)| *other != index)
                .map(|(_, pair)| pair)
        };
        let mut before_gaps =
            not_covered(before, &others().map(|[old, _]| old).collect::<Vec<_>>());
        let mut after_gaps = not_covered(after, &others().map(|[_, new]| new).collect::<Vec<_>>());
        let same = never_built(before, after);
        before_gaps.retain(|gap| !same.contains(gap));
        let known: Vec<String> = after_gaps
            .extract_if(.., |gap| same.contains(gap))
            .map(|gap| format!("still {gap}"))
            .collect();
        broken = broken.saturating_add(known.len());
        print_lines(name, &known, out)?;
        for (list, gaps) in names.iter().zip([before_gaps, after_gaps]) {
            unproven = unproven.saturating_add(gaps.len());
            print_lines(list, &gaps, out)?;
        }
    }
    if lost == 0 && unchecked == 0 && unproven == 0 {
        return Ok(if broken == 0 {
            "no check is lost".to_owned()
        } else {
            format!("no check is lost, {broken} targets do not build before or after")
        });
    }
    let hint = if unproven == 0 {
        ""
    } else {
        ". Add the lists of a platform that builds the skipped and unbuilt targets"
    };
    Err(format!(
        "{lost} lost checks, {unchecked} files without a check any more, {unproven} skipped or unbuilt targets that no other list covers{hint}"
    ))
}

fn same_scopes(lists: &[[List; 2]], pairs: &[[PathBuf; 2]]) -> Result<(), String> {
    let differ = |[one, other]: [&Path; 2], [left, right]: [&List; 2]| {
        format!(
            "cannot compare {} ({}) with {} ({})",
            one.display(),
            left.scope(),
            other.display(),
            right.scope()
        )
    };
    for (index, ([before, after], [old, new])) in lists.iter().zip(pairs).enumerate() {
        if before.scope() != after.scope() {
            return Err(format!(
                "{}: record both on one platform with the same directories",
                differ([old, new], [before, after])
            ));
        }
        for ([earlier, _], [path, _]) in lists.iter().zip(pairs).take(index) {
            let same_platform = before.scope().same_platform(earlier.scope());
            if same_platform || !before.scope().same_dirs(earlier.scope()) {
                return Err(format!(
                    "{}: each pair needs the same directories and its own platform",
                    differ([path, old], [earlier, before])
                ));
            }
        }
    }
    Ok(())
}

fn print_lines(list: &Path, lines: &[String], out: &mut dyn io::Write) -> Result<(), String> {
    for line in lines {
        writeln!(out, "{}: {line}", list.display())
            .map_err(|error| format!("writing stdout: {error}"))?;
    }
    Ok(())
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
    dx_process::rc::configure_real(&workspace);
    let dirs: Vec<&str> = dirs.iter().map(|dir| dir.trim_end_matches('/')).collect();
    let scope = Scope::new(OS, ARCH, &dirs);
    let scopes = scopes(&dirs);
    let parent = target.parent().ok_or("the list needs a directory")?;
    let scratch = tempfile::tempdir_in(parent)
        .map_err(|error| format!("cannot write below {}: {error}", parent.display()))?;
    dx_plan::plan::set_pattern_dir(scratch.path());
    let bep = scratch.path().join("build.bep");
    let converted = check_targets(&scopes, &workspace, &Bazel)?;
    let bazel_build = |targets: &[String], checks, failures| {
        build(&workspace, &bep, &scopes, targets, checks, failures)
    };
    let found = bazel_build(&scopes, &converted.usual, Failures::Fatal)?;
    let manual = manual_targets(&workspace, &scopes)?;
    let by_label = if manual.is_empty() && converted.manual.is_empty() {
        Results::default()
    } else {
        bazel_build(&manual, &converted.manual, Failures::Listed)?
    };
    let files = tracked_files(&workspace, &dirs)?;
    let list = List::new(scope, found, by_label, &files)?;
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
    scopes: &[String],
    targets: &[String],
    checks: &BTreeMap<String, String>,
    failures: Failures,
) -> Result<Results, String> {
    let mut marks = dx_adopt::consumer_quality_marks(&SourceTree::settled(workspace), scopes)
        .map_err(|error| error.to_string())?
        .found;
    marks.extend(dx_families::rule_kind_marks());
    let labels: Vec<String> = targets.iter().chain(checks.keys()).cloned().collect();
    let argv = plan_shared_build(
        &QUALITY_COMMANDS,
        &resolved(&labels),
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
    read_results(bep, workspace, checks, exit.code(), failures)
}

fn manual_query(scopes: &[String]) -> [String; 3] {
    let scopes = scopes.join(" + ");
    let tagged = |tag: &str| format!(r#"attr(tags, "[\[ ]{tag}[,\]]", {scopes})"#);
    [
        "query".to_owned(),
        "--output=label".to_owned(),
        format!("{} except {}", tagged("manual"), tagged("dx-check")),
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
    use std::path::PathBuf;

    const LINT: &str = "checked\ta.py\truff\tlint\t//a:lib\n";
    const SCOPES: [&str; 2] = ["scope\tlinux\tx86_64\n", "scope\twindows\tx86_64\n"];

    fn compared_pairs(lists: &[&str]) -> (Result<String, String>, String) {
        let scoped: Vec<String> = lists
            .chunks(2)
            .zip(SCOPES)
            .flat_map(|(pair, scope)| pair.iter().map(move |list| [scope, list].concat()))
            .collect();
        compared(&scoped.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn compared(lists: &[&str]) -> (Result<String, String>, String) {
        let dir = dx_test_scratch::tempdir("check_coverage");
        let paths: Vec<PathBuf> = lists
            .iter()
            .zip(1_u8..)
            .map(|(text, number)| {
                let path = dir.path().join(number.to_string());
                fs::write(&path, text).expect("list");
                path
            })
            .collect();
        let mut out = Vec::new();
        let said = compare(&paths, &mut out);
        let prefix = format!("{}{}", dir.path().display(), std::path::MAIN_SEPARATOR);
        let printed = String::from_utf8(out).expect("text").replace(&prefix, "");
        (said, printed)
    }

    #[test]
    fn a_lost_check_or_owner_fails_and_a_new_owner_does_not() {
        const CORPUS: &str = "checked\ta.py\truff\tlint\t//a:corpus\n";
        const MANUAL: &str = "manual\ta.py\truff\tlint\t//a:lib\n";
        const OTHER: &str = "checked\tb.py\truff\tlint\t//a:b\n";
        let both = [LINT, CORPUS].concat();
        let with_other = [LINT, OTHER].concat();
        let cases = [
            ("same list", LINT, LINT.to_owned(), "", true),
            ("a new check", LINT, with_other.clone(), "", true),
            (
                "a lost check",
                &with_other,
                OTHER.to_owned(),
                "2: lost\ta.py\truff\tlint\t//a:lib\n",
                false,
            ),
            (
                "another kind of check",
                LINT,
                LINT.replace("lint", "format"),
                "2: lost\ta.py\truff\tlint\t//a:lib\n",
                false,
            ),
            (
                "lost, but another target checks the same file",
                &both,
                CORPUS.to_owned(),
                "2: lost, only its other targets have it\ta.py\truff\tlint\t//a:lib\n",
                false,
            ),
            (
                "one of two owners is now manual",
                &both,
                [CORPUS, MANUAL].concat(),
                "2: lost, only its other targets have it\ta.py\truff\tlint\t//a:lib\n",
                false,
            ),
            (
                "a lost manual owner of a check that others have",
                &[CORPUS, MANUAL].concat(),
                CORPUS.to_owned(),
                "2: lost, only its other targets have it\ta.py\truff\tlint\t//a:lib\n",
                false,
            ),
            (
                "a lost owner while a manual one becomes usual",
                &[&both, "manual\ta.py\truff\tlint\t//a:m\n"].concat(),
                [CORPUS, "checked\ta.py\truff\tlint\t//a:m\n"].concat(),
                "2: lost, only its other targets have it\ta.py\truff\tlint\t//a:lib\n",
                false,
            ),
            (
                "one more owner",
                LINT,
                both.clone(),
                "2: owner\ta.py\truff\tlint\t//a:lib -> //a:corpus //a:lib\n",
                true,
            ),
            (
                "one of two owners is replaced",
                &both,
                both.replace("//a:lib", "//a:new"),
                "2: owner\ta.py\truff\tlint\t//a:corpus //a:lib -> //a:corpus //a:new\n",
                true,
            ),
            (
                "another owner",
                LINT,
                CORPUS.to_owned(),
                "2: owner\ta.py\truff\tlint\t//a:lib -> //a:corpus\n",
                true,
            ),
            (
                "only a manual target still has the check",
                &with_other,
                [MANUAL, OTHER].concat(),
                "2: lost, only manual targets have it\ta.py\truff\tlint\t//a:lib\n",
                false,
            ),
            (
                "a lost manual check",
                &[MANUAL, OTHER].concat(),
                OTHER.to_owned(),
                "2: lost\ta.py\truff\tlint\t//a:lib\n",
                false,
            ),
            (
                "a manual check that is no longer manual",
                &[MANUAL, OTHER].concat(),
                with_other.clone(),
                "",
                true,
            ),
            (
                "a file without a check",
                LINT,
                [LINT, "unchecked\tnew.py\n"].concat(),
                "2: unchecked\tnew.py\n",
                false,
            ),
        ];
        for (name, before, after, printed, passes) in cases {
            let (said, shown) = compared_pairs(&[before, &after]);
            assert_eq!(shown, printed, "{name}");
            assert_eq!(said.is_ok(), passes, "{name}: {said:?}");
        }
    }

    #[test]
    fn only_another_platform_covers_a_target_without_a_result() {
        const WINDOWS: &str = "checked\tw.cc\tclang_tidy\tlint\t//a:windows\n";
        const NOTE: &str = "skipped\t//a:windows\tclang_tidy on w.cc: skipped, no build\n";
        let gap = |line: &str| [LINT, line].concat();
        let skipped = gap("skipped\t//a:windows\n");
        let unbuilt = gap("unbuilt\t//a:windows\tunknown cause\n");
        let noted = gap(NOTE);
        let full = gap(WINDOWS);
        let other_file = gap(&WINDOWS.replace("w.cc", "x.cc"));
        let other_tool = gap(&WINDOWS.replace("clang_tidy", "clang_format"));
        let cases: [(&str, Vec<&str>, usize); 11] = [
            ("skipped, one platform", vec![&skipped, &skipped], 2),
            ("unbuilt, one platform", vec![&unbuilt, &unbuilt], 2),
            ("only the old list has a gap", vec![&skipped, LINT], 1),
            ("only the new list has a gap", vec![LINT, &skipped], 1),
            (
                "the other platform checks it",
                vec![&skipped, &skipped, &full, &full],
                0,
            ),
            (
                "the other platform builds it",
                vec![&unbuilt, &unbuilt, &full, &full],
                0,
            ),
            (
                "the other platform skips it too",
                vec![&skipped, &skipped, &skipped, &skipped],
                4,
            ),
            (
                "the other platform does not know it",
                vec![&skipped, &skipped, LINT, LINT],
                2,
            ),
            (
                "the other platform runs the skipped tool",
                vec![&noted, &noted, &full, &full],
                0,
            ),
            (
                "the other platform runs the tool on another file",
                vec![&noted, &noted, &other_file, &other_file],
                2,
            ),
            (
                "the other platform runs another tool",
                vec![&noted, &noted, &other_tool, &other_tool],
                2,
            ),
        ];
        for (name, lists, uncovered) in cases {
            let (said, shown) = compared_pairs(&lists);
            assert_eq!(shown.lines().count(), uncovered, "{name}: {shown}");
            assert_eq!(said.is_ok(), uncovered == 0, "{name}: {said:?}");
        }
    }

    #[test]
    fn a_check_that_only_the_other_platform_lost_fails() {
        const WINDOWS: &str = "checked\tw.cc\tclang_tidy\tlint\t//a:windows\n";
        let skipped = [LINT, "skipped\t//a:windows\n"].concat();
        let (said, shown) = compared_pairs(&[&skipped, &skipped, &[LINT, WINDOWS].concat(), LINT]);
        assert!(said.is_err(), "{said:?}");
        assert_eq!(
            shown,
            "2: skipped\t//a:windows\n4: lost\tw.cc\tclang_tidy\tlint\t//a:windows\n"
        );
    }

    #[test]
    fn a_target_that_never_built_fails_only_for_a_new_cause() {
        let list = |unbuilt: &str| [LINT, "unbuilt\t//a:bad\t", unbuilt, "\n"].concat();
        let known = list("Validate //a:lib");
        let action = list("Compile //a:lib");
        let target = list("Validate //a:other");
        let two = list("Validate //a:lib\tValidate //a:other");
        let unknown = list("unknown cause");
        let cases: [(&str, [&str; 2], usize, bool); 7] = [
            ("the same cause", [&known, &known], 1, true),
            ("another action", [&known, &action], 2, false),
            ("an action of another target", [&known, &target], 2, false),
            ("one more cause", [&known, &two], 2, false),
            ("an unknown cause", [&unknown, &unknown], 2, false),
            ("it built before", [LINT, &known], 1, false),
            ("it builds now", [&known, LINT], 1, false),
        ];
        for (name, lists, printed, passes) in cases {
            let (said, shown) = compared_pairs(&lists);
            assert_eq!(shown.lines().count(), printed, "{name}: {shown}");
            assert_eq!(said.is_ok(), passes, "{name}: {said:?}");
        }
        let (_, shown) = compared_pairs(&[&known, &known]);
        assert_eq!(shown, "2: still unbuilt\t//a:bad\tValidate //a:lib\n");
    }

    #[test]
    fn only_lists_of_the_same_directories_are_compared() {
        const LINUX: &str = "linux\tx86_64\ta\tb";
        const ARM: &str = "linux\taarch64\ta\tb";
        const WINDOWS: &str = "windows\tx86_64\ta\tb";
        const FEWER: &str = "linux\tx86_64\ta";
        const ALL: &str = "linux\tx86_64";
        let cases: [(&str, &[&str], bool); 9] = [
            ("the same", &[LINUX, LINUX], true),
            ("another order", &[LINUX, "linux\tx86_64\tb\ta"], true),
            ("two platforms", &[LINUX, LINUX, WINDOWS, WINDOWS], true),
            ("fewer directories before", &[FEWER, LINUX], false),
            ("the whole repo after", &[LINUX, ALL], false),
            ("another system", &[LINUX, WINDOWS], false),
            ("another processor", &[LINUX, ARM], false),
            ("one platform twice", &[LINUX, LINUX, LINUX, LINUX], false),
            (
                "pairs that differ",
                &[FEWER, FEWER, WINDOWS, WINDOWS],
                false,
            ),
        ];
        for (name, scopes, passes) in cases {
            let lists: Vec<String> = scopes
                .iter()
                .map(|scope| ["scope\t", scope, "\n", LINT].concat())
                .collect();
            let (said, _) = compared(&lists.iter().map(String::as_str).collect::<Vec<_>>());
            assert_eq!(said.is_ok(), passes, "{name}: {said:?}");
        }
        let (said, _) = compared(&[LINT, LINT]);
        assert!(said.is_err(), "{said:?}");
    }

    #[test]
    fn lists_that_cannot_be_compared_are_an_error() {
        for lists in [
            &[][..],
            &[LINT],
            &[LINT, LINT, LINT],
            &[LINT, "unchecked\ta.py\n"],
            &[LINT, "checked\ta.py\truff\tlint\n"],
            &[
                LINT,
                "checked\ta.py\truff\tlint\t//a:lib\nunbuilt\t//a:bad\n",
            ],
        ] {
            let (said, shown) = compared_pairs(lists);
            assert!(said.is_err(), "{lists:?}: {said:?}");
            assert_eq!(shown, "", "{lists:?}");
        }
        let missing = PathBuf::from("no-such-list");
        let said = compare(&[missing.clone(), missing], &mut Vec::new());
        assert!(said.is_err(), "{said:?}");
    }

    #[test]
    fn manual_targets_of_every_rule_kind_except_checks_are_asked_for() {
        assert_eq!(
            manual_query(&["//a/...".to_owned(), "//b/...".to_owned()]),
            [
                "query",
                "--output=label",
                r#"attr(tags, "[\[ ]manual[,\]]", //a/... + //b/...) except attr(tags, "[\[ ]dx-check[,\]]", //a/... + //b/...)"#,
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
