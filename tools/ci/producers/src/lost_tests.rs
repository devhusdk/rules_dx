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
    #[serde(default)]
    cases_skipped: u64,
    cases_total: Option<u64>,
    #[serde(default)]
    configuration: String,
    outcome: String,
    #[serde(default)]
    shard: u32,
    target: String,
}

type Shards = BTreeMap<u32, u64>;

#[derive(Debug, Default)]
struct Test {
    configurations: BTreeMap<String, Shards>,
    outcome: String,
    several_in_a_report: bool,
}

impl Test {
    fn executed(&self) -> impl Iterator<Item = (&String, &Shards)> {
        self.configurations
            .iter()
            .filter(|(_, shards)| !shards.is_empty())
    }

    fn only_configuration(&self) -> Option<(&String, &Shards)> {
        let mut executed = self.executed();
        let only = executed.next()?;
        (!self.several_in_a_report && executed.next().is_none()).then_some(only)
    }

    fn ids(&self) -> String {
        let ids: Vec<&str> = self.configurations.keys().map(String::as_str).collect();
        ids.join(", ")
    }
}

type Tests = BTreeMap<String, Test>;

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
            "{after_dir} lost or cannot show {} of the results in {before_dir}",
            lost.len()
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
        let mut in_report: BTreeMap<String, String> = BTreeMap::new();
        for entry in report.results {
            let ran = matches!(
                entry.outcome.as_str(),
                "passed" | "passed_after_retry" | "failed" | "timeout" | "no_cases"
            );
            let test = tests.entry(entry.target.clone()).or_default();
            let first = in_report
                .entry(entry.target.clone())
                .or_insert_with(|| entry.configuration.clone());
            test.several_in_a_report |= *first != entry.configuration;
            let shards = test.configurations.entry(entry.configuration).or_default();
            if ran {
                let Some(total) = entry.cases_total else {
                    return Err(format!(
                        "{} does not say how many cases {} ran, so it cannot show a lost case",
                        file.display(),
                        entry.target
                    ));
                };
                let executed = total.saturating_sub(entry.cases_skipped);
                let _most = shards
                    .entry(entry.shard)
                    .and_modify(|most| *most = executed.max(*most))
                    .or_insert(executed);
            }
            test.outcome = entry.outcome;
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
        .filter(|test| test.executed().next().is_some())
        .count()
}

fn lost_tests(before: &Tests, after: &Tests) -> Vec<String> {
    let mut lost = Vec::new();
    for (target, test) in before {
        let Some(now) = after.get(target) else {
            lost.push(format!("{target}: {} -> missing", test.outcome));
            continue;
        };
        if test.executed().next().is_none() {
            continue;
        }
        if now.executed().next().is_none() {
            lost.push(format!("{target}: {} -> {}", test.outcome, now.outcome));
            continue;
        }
        if let (Some((_, shards)), Some((_, reached))) =
            (test.only_configuration(), now.only_configuration())
        {
            lost.extend(lost_shards(target, shards, reached));
            continue;
        }
        if test
            .executed()
            .any(|(id, _)| !now.configurations.contains_key(id))
        {
            lost.push(format!(
                "{target}: cannot match configurations {} -> {}",
                test.ids(),
                now.ids()
            ));
            continue;
        }
        for (id, shards) in test.executed() {
            match now.configurations.get(id) {
                Some(reached) if !reached.is_empty() => {
                    lost.extend(lost_shards(target, shards, reached));
                }
                _ => lost.push(format!("{target}: configuration {id} ran -> did not run")),
            }
        }
    }
    lost
}

fn lost_shards(target: &str, before: &Shards, after: &Shards) -> Vec<String> {
    before
        .iter()
        .filter_map(|(shard, cases)| match after.get(shard) {
            None => Some(format!("{target} shard {shard}: {cases} cases -> missing")),
            Some(left) if left < cases => {
                Some(format!("{target} shard {shard}: {cases} cases -> {left}"))
            }
            Some(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{check, lost_tests, read_tests};
    use serde_json::{Value, json};
    use std::fs;
    use std::path::Path;

    struct Case {
        name: &'static str,
        before: Vec<Vec<Value>>,
        after: Vec<Vec<Value>>,
        lost: &'static [&'static str],
    }

    fn unrun(target: &str, outcome: &str) -> Value {
        json!({"target": target, "outcome": outcome, "configuration": "plain"})
    }

    fn skipped(target: &str, configuration: &str) -> Value {
        json!({"target": target, "outcome": "skipped", "configuration": configuration})
    }

    fn passed(target: &str, cases: u64) -> Value {
        ran(target, "passed", "plain", 1, cases)
    }

    fn ran(target: &str, outcome: &str, configuration: &str, shard: u32, cases: u64) -> Value {
        json!({
            "target": target,
            "outcome": outcome,
            "configuration": configuration,
            "shard": shard,
            "cases_total": cases,
        })
    }

    fn skipping(target: &str, cases: u64, skipped: u64) -> Value {
        let mut result = passed(target, cases);
        result["cases_skipped"] = json!(skipped);
        result
    }

    fn write_report(dir: &Path, name: &str, results: &[Value]) {
        let report = json!({"complete": true, "results": results});
        fs::create_dir_all(dir).expect("results dir");
        fs::write(dir.join(name), report.to_string()).expect("results");
    }

    fn assert_lost(cases: Vec<Case>) {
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
    fn a_label_is_lost_when_it_is_missing_or_did_not_run() {
        assert_lost(vec![
            Case {
                name: "same tests in another order",
                before: vec![vec![passed("//a:t", 2), unrun("//a:u", "skipped")]],
                after: vec![vec![unrun("//a:u", "skipped"), passed("//a:t", 2)]],
                lost: &[],
            },
            Case {
                name: "missing",
                before: vec![vec![passed("//a:t", 2), unrun("//a:u", "skipped")]],
                after: vec![vec![passed("//b:t", 2)]],
                lost: &["//a:t: passed -> missing", "//a:u: skipped -> missing"],
            },
            Case {
                name: "newly skipped, filtered or not built",
                before: vec![vec![
                    passed("//a:t", 1),
                    ran("//a:u", "failed", "plain", 1, 1),
                    ran("//a:v", "no_cases", "plain", 1, 0),
                ]],
                after: vec![vec![
                    unrun("//a:t", "skipped"),
                    unrun("//a:u", "filtered"),
                    unrun("//a:v", "failed_to_build"),
                    passed("//a:w", 1),
                ]],
                lost: &[
                    "//a:t: passed -> skipped",
                    "//a:u: failed -> filtered",
                    "//a:v: no_cases -> failed_to_build",
                ],
            },
            Case {
                name: "another verdict, a retry and a newly run test",
                before: vec![vec![
                    passed("//a:t", 3),
                    ran("//a:u", "timeout", "plain", 1, 1),
                    unrun("//a:v", "skipped"),
                ]],
                after: vec![vec![
                    ran("//a:t", "failed", "plain", 1, 1),
                    ran("//a:t", "passed_after_retry", "plain", 1, 3),
                    passed("//a:u", 1),
                    passed("//a:v", 1),
                ]],
                lost: &[],
            },
        ]);
    }

    #[test]
    fn a_case_is_lost_when_fewer_run() {
        assert_lost(vec![
            Case {
                name: "fewer cases, and none",
                before: vec![vec![passed("//a:t", 50), passed("//a:u", 2)]],
                after: vec![vec![
                    passed("//a:t", 1),
                    ran("//a:u", "no_cases", "plain", 1, 0),
                ]],
                lost: &[
                    "//a:t shard 1: 50 cases -> 1",
                    "//a:u shard 1: 2 cases -> 0",
                ],
            },
            Case {
                name: "cases newly skipped",
                before: vec![vec![skipping("//a:t", 5, 1), skipping("//a:u", 5, 1)]],
                after: vec![vec![skipping("//a:t", 5, 5), skipping("//a:u", 6, 2)]],
                lost: &["//a:t shard 1: 4 cases -> 0"],
            },
        ]);
    }

    #[test]
    fn a_lost_shard_or_configuration_is_not_hidden_by_the_others() {
        assert_lost(vec![
            Case {
                name: "one shard without cases, one missing",
                before: vec![vec![
                    ran("//a:t", "passed", "plain", 1, 3),
                    ran("//a:t", "passed", "plain", 2, 3),
                    ran("//a:t", "passed", "plain", 3, 3),
                ]],
                after: vec![vec![
                    ran("//a:t", "passed", "plain", 1, 9),
                    ran("//a:t", "no_cases", "plain", 2, 0),
                ]],
                lost: &[
                    "//a:t shard 2: 3 cases -> 0",
                    "//a:t shard 3: 3 cases -> missing",
                ],
            },
            Case {
                name: "coverage renames the only configuration",
                before: vec![vec![ran("//a:t", "passed", "x", 1, 5)]],
                after: vec![vec![ran("//a:t", "passed", "cov-x", 1, 5)]],
                lost: &[],
            },
            Case {
                name: "the renamed configuration ran fewer cases",
                before: vec![vec![ran("//a:t", "passed", "x", 1, 5)]],
                after: vec![vec![ran("//a:t", "passed", "cov-x", 1, 3)]],
                lost: &["//a:t shard 1: 5 cases -> 3"],
            },
            Case {
                name: "a skipped configuration runs in place of another",
                before: vec![vec![
                    ran("//a:t", "passed", "x", 1, 5),
                    skipped("//a:t", "y"),
                ]],
                after: vec![vec![
                    skipped("//a:t", "cov-x"),
                    ran("//a:t", "passed", "cov-y", 1, 5),
                ]],
                lost: &["//a:t: cannot match configurations x, y -> cov-x, cov-y"],
            },
            Case {
                name: "another renamed configuration has as many cases",
                before: vec![vec![
                    ran("//a:t", "passed", "x", 1, 5),
                    ran("//a:t", "passed", "y", 1, 2),
                ]],
                after: vec![vec![
                    ran("//a:t", "passed", "cov-x", 1, 3),
                    ran("//a:t", "passed", "cov-y", 1, 5),
                ]],
                lost: &["//a:t: cannot match configurations x, y -> cov-x, cov-y"],
            },
            Case {
                name: "one renamed configuration stands for two",
                before: vec![vec![
                    ran("//a:t", "passed", "x", 1, 5),
                    ran("//a:t", "passed", "y", 1, 2),
                ]],
                after: vec![vec![ran("//a:t", "passed", "cov-x", 1, 5)]],
                lost: &["//a:t: cannot match configurations x, y -> cov-x"],
            },
            Case {
                name: "the same configurations with one more",
                before: vec![vec![
                    ran("//a:t", "passed", "x", 1, 5),
                    skipped("//a:t", "y"),
                ]],
                after: vec![vec![
                    ran("//a:t", "passed", "x", 1, 5),
                    skipped("//a:t", "y"),
                    ran("//a:t", "passed", "z", 1, 1),
                ]],
                lost: &[],
            },
            Case {
                name: "one of two configurations did not run",
                before: vec![vec![
                    ran("//a:t", "passed", "x", 1, 2),
                    ran("//a:t", "passed", "y", 1, 2),
                ]],
                after: vec![vec![
                    ran("//a:t", "passed", "x", 1, 2),
                    skipped("//a:t", "y"),
                ]],
                lost: &["//a:t: configuration y ran -> did not run"],
            },
            Case {
                name: "two phases that both ran a test joined into one",
                before: vec![
                    vec![ran("//a:t", "passed", "x", 1, 5)],
                    vec![ran("//a:t", "passed", "y", 1, 2)],
                ],
                after: vec![vec![ran("//a:t", "passed", "z", 1, 5)]],
                lost: &["//a:t: cannot match configurations x, y -> z"],
            },
            Case {
                name: "two phases joined into one",
                before: vec![
                    vec![unrun("//a:t", "filtered"), passed("//a:u", 1)],
                    vec![
                        ran("//a:t", "passed", "coverage", 1, 1),
                        json!({"target": "//a:u", "outcome": "filtered", "configuration": "coverage"}),
                    ],
                ],
                after: vec![vec![
                    ran("//a:t", "passed", "coverage", 1, 1),
                    ran("//a:u", "passed", "coverage", 1, 1),
                ]],
                lost: &[],
            },
        ]);
    }

    #[test]
    fn results_that_cannot_show_which_tests_ran_are_rejected() {
        let cases = [
            ("no file", None, "has no results of a test that ran"),
            ("cut off", Some("{"), "is not valid JSON"),
            (
                "incomplete",
                Some(
                    r#"{"complete":false,"results":[{"target":"//a:t","outcome":"passed","cases_total":1}]}"#,
                ),
                "is incomplete",
            ),
            (
                "nothing ran",
                Some(r#"{"complete":true,"results":[{"target":"//a:t","outcome":"skipped"}]}"#),
                "has no results of a test that ran",
            ),
            (
                "passed without a case count",
                Some(r#"{"complete":true,"results":[{"target":"//a:t","outcome":"passed"}]}"#),
                "does not say how many cases //a:t ran",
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
