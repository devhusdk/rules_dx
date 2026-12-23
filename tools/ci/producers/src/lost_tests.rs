use alloc::collections::BTreeMap;
use std::env;
use std::io::{self, Write as _};
use std::path::Path;

use dx_atomic_fs::{json, path_io};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Report {
    complete: bool,
    results: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    outcome: String,
    target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Extent {
    NotRun,
    RanNoCases,
    Ran,
}

impl Extent {
    fn of(outcome: &str) -> Self {
        match outcome {
            "passed" | "passed_after_retry" | "failed" | "timeout" => Self::Ran,
            "no_cases" => Self::RanNoCases,
            _ => Self::NotRun,
        }
    }
}

type Tests = BTreeMap<String, (Extent, String)>;

pub(crate) fn check(args: &[String]) -> Result<(), String> {
    let [before_dir, after_dir] = args else {
        return Err("usage: producers_bin --lost-tests BEFORE_DIR AFTER_DIR".to_owned());
    };
    let caller = dx_host_env::caller_dir(|name| env::var_os(name));
    let before = read_tests(&caller.join(before_dir))?;
    let after = read_tests(&caller.join(after_dir))?;
    let lost = lost_tests(&before, &after);
    let mut out = io::stdout().lock();
    for line in &lost {
        writeln!(out, "{line}").map_err(|err| format!("lost-tests: writing stdout: {err}"))?;
    }
    if !lost.is_empty() {
        return Err(format!(
            "{} of {} tests are missing from {after_dir} or ran less there than in {before_dir}",
            lost.len(),
            before.len()
        ));
    }
    writeln!(
        out,
        "{} tests ran in {before_dir}, and {after_dir} lost none of them",
        ran(&before)
    )
    .map_err(|err| format!("lost-tests: writing stdout: {err}"))
}

fn read_tests(dir: &Path) -> Result<Tests, String> {
    let mut tests = Tests::new();
    let files = path_io::read_dir(dir).map_err(|err| err.to_string())?;
    for file in files
        .iter()
        .filter(|file| file.extension().is_some_and(|ext| ext == "json"))
    {
        let report: Report = json::read_json(file).map_err(|err| err.to_string())?;
        if !report.complete {
            return Err(format!(
                "{} is incomplete, so it cannot show which tests ran",
                file.display()
            ));
        }
        for Entry { outcome, target } in report.results {
            let seen = (Extent::of(&outcome), outcome);
            let widest = tests.entry(target).or_insert_with(|| seen.clone());
            if seen.0 > widest.0 {
                *widest = seen;
            }
        }
    }
    if ran(&tests) == 0 {
        return Err(format!(
            "{} has no results of a test that ran",
            dir.display()
        ));
    }
    Ok(tests)
}

fn ran(tests: &Tests) -> usize {
    tests
        .values()
        .filter(|(extent, _)| *extent > Extent::NotRun)
        .count()
}

fn lost_tests(before: &Tests, after: &Tests) -> Vec<String> {
    before
        .iter()
        .filter_map(|(target, (extent, outcome))| match after.get(target) {
            None => Some(format!("{target}: {outcome} -> missing")),
            Some((now, reached)) if now < extent => {
                Some(format!("{target}: {outcome} -> {reached}"))
            }
            Some(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{check, lost_tests, read_tests};
    use std::fs;
    use std::path::Path;

    type Results = &'static [(&'static str, &'static str)];

    struct Case {
        name: &'static str,
        before: &'static [Results],
        after: &'static [Results],
        lost: &'static [&'static str],
    }

    fn write_report(dir: &Path, name: &str, results: Results) {
        let results: Vec<_> = results
            .iter()
            .map(|(target, outcome)| serde_json::json!({"target": target, "outcome": outcome}))
            .collect();
        let report = serde_json::json!({"complete": true, "results": results});
        fs::create_dir_all(dir).expect("results dir");
        fs::write(dir.join(name), report.to_string()).expect("results");
    }

    #[test]
    fn a_test_is_lost_when_it_is_missing_or_ran_less() {
        let cases = [
            Case {
                name: "same tests in another order",
                before: &[&[("//a:t", "passed"), ("//a:u", "skipped")]],
                after: &[&[("//a:u", "skipped"), ("//a:t", "passed")]],
                lost: &[],
            },
            Case {
                name: "missing",
                before: &[&[("//a:t", "passed"), ("//a:u", "skipped")]],
                after: &[&[("//b:t", "passed")]],
                lost: &["//a:t: passed -> missing", "//a:u: skipped -> missing"],
            },
            Case {
                name: "newly skipped, filtered or not built",
                before: &[&[
                    ("//a:t", "passed"),
                    ("//a:u", "failed"),
                    ("//a:v", "no_cases"),
                ]],
                after: &[&[
                    ("//a:t", "skipped"),
                    ("//a:u", "filtered"),
                    ("//a:v", "failed_to_build"),
                    ("//a:w", "passed"),
                ]],
                lost: &[
                    "//a:t: passed -> skipped",
                    "//a:u: failed -> filtered",
                    "//a:v: no_cases -> failed_to_build",
                ],
            },
            Case {
                name: "ran without its cases",
                before: &[&[("//a:t", "passed"), ("//a:u", "no_cases")]],
                after: &[&[("//a:t", "no_cases"), ("//a:u", "no_cases")]],
                lost: &["//a:t: passed -> no_cases"],
            },
            Case {
                name: "ran with another verdict",
                before: &[&[
                    ("//a:t", "passed"),
                    ("//a:u", "timeout"),
                    ("//a:v", "failed"),
                ]],
                after: &[&[
                    ("//a:t", "failed"),
                    ("//a:u", "passed_after_retry"),
                    ("//a:v", "passed"),
                ]],
                lost: &[],
            },
            Case {
                name: "newly run",
                before: &[&[("//a:t", "passed"), ("//a:u", "skipped")]],
                after: &[&[
                    ("//a:t", "passed"),
                    ("//a:u", "passed"),
                    ("//a:v", "passed"),
                ]],
                lost: &[],
            },
            Case {
                name: "two phases joined into one",
                before: &[
                    &[("//a:t", "filtered"), ("//a:u", "passed")],
                    &[("//a:t", "passed"), ("//a:u", "filtered")],
                ],
                after: &[&[("//a:t", "passed"), ("//a:u", "skipped")]],
                lost: &["//a:u: passed -> skipped"],
            },
            Case {
                name: "one label in two configurations",
                before: &[&[("//a:t", "skipped"), ("//a:t", "passed")]],
                after: &[&[("//a:t", "passed"), ("//a:t", "skipped")]],
                lost: &[],
            },
        ];
        for Case {
            name,
            before,
            after,
            lost,
        } in cases
        {
            let dir = dx_test_scratch::tempdir("lost_tests");
            let sides = [("before", before), ("after", after)].map(|(side, reports)| {
                let side_dir = dir.path().join(side);
                for (index, results) in reports.iter().enumerate() {
                    write_report(&side_dir, &format!("{index}.json"), results);
                }
                side_dir
            });
            let [before_tests, after_tests] =
                sides.each_ref().map(|side| read_tests(side).expect(name));
            assert_eq!(lost_tests(&before_tests, &after_tests), lost, "{name}");
            let args = sides.map(|side| side.to_str().expect("utf8").to_owned());
            assert_eq!(check(&args).is_ok(), lost.is_empty(), "{name}");
        }
    }

    #[test]
    fn results_that_cannot_show_which_tests_ran_are_rejected() {
        let cases = [
            ("no file", None, "has no results of a test that ran"),
            ("cut off", Some("{"), "is not valid JSON"),
            (
                "incomplete",
                Some(r#"{"complete":false,"results":[{"target":"//a:t","outcome":"passed"}]}"#),
                "is incomplete",
            ),
            (
                "nothing ran",
                Some(r#"{"complete":true,"results":[{"target":"//a:t","outcome":"skipped"}]}"#),
                "has no results of a test that ran",
            ),
        ];
        for (name, text, reason) in cases {
            let dir = dx_test_scratch::tempdir("lost_tests");
            if let Some(report) = text {
                fs::write(dir.path().join("results.json"), report).expect("results");
            }
            let error = read_tests(dir.path()).expect_err(name);
            assert!(error.contains(reason), "{name}: {error}");
        }
    }

    #[test]
    fn two_directories_are_required() {
        for args in [&["before"][..], &["before", "after", "extra"]] {
            let args: Vec<String> = args.iter().map(|&arg| arg.to_owned()).collect();
            assert_eq!(
                check(&args),
                Err("usage: producers_bin --lost-tests BEFORE_DIR AFTER_DIR".to_owned())
            );
        }
    }
}
