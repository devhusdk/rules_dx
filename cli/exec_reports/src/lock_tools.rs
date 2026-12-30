#[cfg(test)]
mod tests {
    use super::{
        BEP_FILE, BazelHead, Probe, QueryResult, QueryRunner, Resolver, build, keep_analysis_state,
        label_key, parse_probes, probe, ready,
    };
    use core::cell::RefCell;
    use dx_bep_testing::encode_stream;
    use std::collections::HashMap;
    use std::io;
    use std::path::{Path, PathBuf};

    struct Answer {
        code: Option<i32>,
        stderr: &'static str,
        stdout: &'static str,
    }

    impl QueryRunner for Answer {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            let tracked = argv
                .iter()
                .rposition(|arg| arg == "--track_incremental_state")
                .expect("probe keeps incremental state");
            let untracked = argv
                .iter()
                .rposition(|arg| arg == "--notrack_incremental_state")
                .expect("head option");
            assert!(tracked > untracked, "{argv:?}");
            assert!(argv.contains(&"--keep_state_after_build".to_owned()));
            Ok(QueryResult {
                code: self.code,
                stdout: self.stdout.as_bytes().to_vec(),
                stderr: self.stderr.as_bytes().to_vec(),
            })
        }
    }

    struct Missing;

    impl QueryRunner for Missing {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Err(io::Error::other("no bazel"))
        }
    }

    struct Fixed {
        cquery: Answer,
        info: Answer,
    }

    impl QueryRunner for Fixed {
        fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(QueryResult {
                code: self.info.code,
                stdout: self.info.stdout.as_bytes().to_vec(),
                stderr: self.info.stderr.as_bytes().to_vec(),
            })
        }

        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            self.cquery.run_query(argv, cwd)
        }
    }

    struct Reports {
        code: i32,
        built: &'static [&'static str],
        calls: RefCell<usize>,
    }

    impl dx_process::Runner for Reports {
        fn run(
            &self,
            argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            *self.calls.borrow_mut() += 1;
            let mut events = String::new();
            for label in self.built {
                events.push_str("{\"id\":{\"targetCompleted\":{\"label\":\"");
                events.push_str(label);
                events.push_str("\"}},\"completed\":{\"success\":true}}\n");
            }
            let path = argv
                .iter()
                .find_map(|arg| arg.strip_prefix(BEP_FILE))
                .ok_or_else(|| io::Error::other("no event file"))?;
            std::fs::write(path, encode_stream(&events).map_err(io::Error::other)?)?;
            Ok(dx_process::ChildStatus::new(Some(self.code), None))
        }
    }

    #[test]
    fn one_build_names_the_resolvers_that_did_not_build() {
        let runner = Reports {
            code: 1,
            built: &["@@//a:lock"],
            calls: RefCell::new(0),
        };
        let failed = build(
            &runner,
            Path::new("."),
            &head(),
            &[],
            &["//a:lock", "//b:lock"],
        );
        assert_eq!(
            failed,
            HashMap::from([(
                "//b:lock",
                "//b:lock did not build: bazel exited 1".to_owned()
            )])
        );
        assert_eq!(*runner.calls.borrow(), 1);
    }

    struct Builds(i32);

    impl dx_process::Runner for Builds {
        fn run(
            &self,
            _argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            Ok(dx_process::ChildStatus::new(Some(self.0), None))
        }
    }

    fn head() -> BazelHead {
        keep_analysis_state(bare_head())
    }

    fn launcher(package: &str) -> Resolver {
        let path: PathBuf = ["/root", "bazel-out", "x", package, "lock"]
            .iter()
            .collect();
        Resolver::Built(path.to_str().map(str::to_owned))
    }

    fn bare_head() -> BazelHead {
        BazelHead::default().with_options(vec![
            "--notrack_incremental_state".to_owned(),
            "--nokeep_state_after_build".to_owned(),
            "--discard_analysis_cache".to_owned(),
        ])
    }

    #[test]
    fn probe_lines_parse_on_every_host() {
        let probes = parse_probes(
            "@@//csharp/private/tools/lock:lock incompatible\r\n\
             //zig/private/tools/lock:lock bazel-out/wx-fastbuild/bin/zig/private/tools/lock/lock.exe\r\n\
             @@rules_dx+//d/private/tools/lock:lock bazel-out/a/lock bazel-out/a/lock.exe\n\
             WARNING: not a probe line\n",
        );
        assert_eq!(
            probes,
            HashMap::from([
                (
                    "csharp/private/tools/lock:lock".to_owned(),
                    Probe::Incompatible
                ),
                (
                    "zig/private/tools/lock:lock".to_owned(),
                    Probe::Executable(
                        "bazel-out/wx-fastbuild/bin/zig/private/tools/lock/lock.exe".to_owned()
                    )
                ),
            ])
        );
    }

    fn answer(code: Option<i32>, stdout: &'static str, stderr: &'static str) -> Answer {
        Answer {
            code,
            stderr,
            stdout,
        }
    }

    #[test]
    fn probe_reports_the_cquery_exit_and_its_first_error() {
        type Case = (
            &'static str,
            Option<Answer>,
            Option<&'static str>,
            &'static [&'static str],
        );
        let launch_failure = "bazel cquery did not start: no bazel";
        let cases: [Case; 6] = [
            (
                "clean",
                Some(answer(Some(0i32), "@@//a:lock bazel-out/x/a/lock\n", "")),
                None,
                &["a:lock"],
            ),
            (
                "refused",
                Some(answer(
                    Some(2i32),
                    "",
                    "INFO: Found 2 targets...\r\nERROR: Queries based on analysis results are not allowed if incrementality state is not being kept\r\nERROR: Build did NOT complete successfully\r\n",
                )),
                Some(
                    "ERROR: Queries based on analysis results are not allowed if incrementality state is not being kept",
                ),
                &[],
            ),
            (
                "coloured",
                Some(answer(
                    Some(2i32),
                    "",
                    "INFO: Found 2 targets...\n\r\u{1b}[31m\u{1b}[1mERROR: \u{1b}[0mno such target '//b:lock'\n",
                )),
                Some("ERROR: no such target '//b:lock'"),
                &[],
            ),
            (
                "partial",
                Some(answer(
                    Some(1i32),
                    "@@//a:lock incompatible\n",
                    "ERROR: no such target '//b:lock'\n",
                )),
                Some("ERROR: no such target '//b:lock'"),
                &["a:lock"],
            ),
            (
                "killed",
                Some(answer(None, "", "")),
                Some("bazel cquery exited by signal"),
                &[],
            ),
            ("not started", None, Some(launch_failure), &[]),
        ];
        for (name, reply, failure, keys) in cases {
            let probed = match reply {
                Some(reply_inner) => probe(
                    &reply_inner,
                    Path::new("."),
                    &head(),
                    &["//a:lock", "//b:lock"],
                ),
                None => probe(&Missing, Path::new("."), &head(), &["//a:lock", "//b:lock"]),
            };
            let mut found: Vec<_> = probed.answers.keys().cloned().collect();
            found.sort();
            assert_eq!(found, keys, "{name}");
            assert_eq!(probed.failure.as_deref(), failure, "{name}");
        }
    }

    #[test]
    fn ready_surfaces_every_failure_instead_of_falling_back_to_runs() {
        let both = ["//a:lock", "//b:lock"];
        let probed = "@@//a:lock bazel-out/x/a/lock\n@@//b:lock bazel-out/x/b/lock\n";
        let cases: [(&str, Fixed, i32, [Resolver; 2]); 4] = [
            (
                "launchers",
                Fixed {
                    cquery: answer(Some(0i32), probed, ""),
                    info: answer(Some(0i32), "/root\n", ""),
                },
                0,
                [launcher("a"), launcher("b")],
            ),
            (
                "probe failed",
                Fixed {
                    cquery: answer(
                        Some(1i32),
                        "@@//a:lock bazel-out/x/a/lock\n",
                        "ERROR: boom\n",
                    ),
                    info: answer(Some(0i32), "/root\n", ""),
                },
                0,
                [
                    launcher("a"),
                    Resolver::Unbuilt("//b:lock has no probe answer: ERROR: boom".to_owned()),
                ],
            ),
            (
                "no execution root",
                Fixed {
                    cquery: answer(Some(0i32), probed, ""),
                    info: answer(Some(1i32), "", "ERROR: no server\n"),
                },
                0,
                [
                    Resolver::Unbuilt("//a:lock has no launcher path: ERROR: no server".to_owned()),
                    Resolver::Unbuilt("//b:lock has no launcher path: ERROR: no server".to_owned()),
                ],
            ),
            (
                "build failed",
                Fixed {
                    cquery: answer(Some(0i32), probed, ""),
                    info: answer(Some(0i32), "/root\n", ""),
                },
                1,
                [
                    Resolver::Unbuilt("//a:lock did not build: bazel exited 1".to_owned()),
                    Resolver::Unbuilt("//b:lock did not build: bazel exited 1".to_owned()),
                ],
            ),
        ];
        for (name, query, build_code, expected) in cases {
            let states = ready(
                &query,
                &Builds(build_code),
                Path::new("."),
                &head(),
                &[],
                &both,
            );
            for (resolver, state) in both.iter().zip(expected) {
                assert_eq!(states.get(resolver), Some(&state), "{name} {resolver}");
            }
        }
    }

    #[test]
    fn lock_builds_keep_analysis_state_after_the_head_options() {
        let argv = keep_analysis_state(bare_head()).argv("build");
        let last = |flag: &str| argv.iter().rposition(|arg| arg == flag);
        assert!(last("--track_incremental_state") > last("--notrack_incremental_state"));
        assert!(last("--keep_state_after_build") > last("--nokeep_state_after_build"));
        assert!(last("--nodiscard_analysis_cache") > last("--discard_analysis_cache"));
    }

    #[test]
    fn apparent_and_canonical_labels_of_one_target_share_a_key() {
        let key = Some("php/private/tools/lock:lock".to_owned());
        assert_eq!(label_key("@rules_dx//php/private/tools/lock"), key);
        assert_eq!(label_key("@@rules_dx+//php/private/tools/lock:lock"), key);
        assert_eq!(label_key("//lock"), Some("lock:lock".to_owned()));
        assert_eq!(label_key("lock"), None);
    }
}

use core::iter;
use dx_bep::{built_target, for_each_event};
use dx_plan::plan::PROBE_EXPR;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{BazelHead, Runner};
use dx_tool_sys::text::plain_stderr;
use dx_update::backend;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufReader};
use std::path::Path;

const BEP_FILE: &str = "--build_event_binary_file=";

const KEEP_ANALYSIS_STATE: [&str; 3] = [
    "--track_incremental_state",
    "--keep_state_after_build",
    "--nodiscard_analysis_cache",
];

#[derive(Debug, PartialEq, Eq)]
pub enum Resolver {
    Built(Option<String>),
    Incompatible,
    Unbuilt(String),
}

#[derive(Debug, PartialEq, Eq)]
enum Probe {
    Executable(String),
    Incompatible,
}

struct Probed {
    answers: HashMap<String, Probe>,
    failure: Option<String>,
}

#[inline]
#[must_use]
pub fn ready<'a>(
    query: &dyn QueryRunner,
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
    run_env: &[(&str, &str)],
    resolvers: &[&'a str],
) -> HashMap<&'a str, Resolver> {
    let probed_set = probe(query, workspace, head, resolvers);
    let probed = |resolver: &str| {
        let key = label_key(resolver)?;
        probed_set.answers.get(&key)
    };
    let mut states = HashMap::new();
    let mut compatible = Vec::new();
    for resolver in resolvers {
        if matches!(probed(resolver), Some(Probe::Incompatible)) {
            drop(states.insert(*resolver, Resolver::Incompatible));
        } else if let (None, Some(failure)) = (probed(resolver), &probed_set.failure) {
            drop(states.insert(
                *resolver,
                Resolver::Unbuilt(format!("{resolver} has no probe answer: {failure}")),
            ));
        } else {
            compatible.push(*resolver);
        }
    }
    let unbuilt = build(runner, workspace, head, run_env, &compatible);
    let root = compatible
        .iter()
        .any(|resolver| matches!(probed(resolver), Some(Probe::Executable(_))))
        .then(|| execution_root(query, workspace, head));
    for resolver in compatible {
        let state = match (unbuilt.get(resolver), &root, probed(resolver)) {
            (Some(detail), _, _) => Resolver::Unbuilt(detail.clone()),
            (None, Some(Err(failure)), Some(Probe::Executable(_))) => {
                Resolver::Unbuilt(format!("{resolver} has no launcher path: {failure}"))
            }
            (None, Some(Ok(base)), Some(Probe::Executable(path))) => Resolver::Built(
                dx_tool_resolve::join_under(base, path)
                    .to_str()
                    .map(str::to_owned),
            ),
            (None, _, _) => Resolver::Built(None),
        };
        drop(states.insert(resolver, state));
    }
    states
}

#[inline]
#[must_use]
pub fn keep_analysis_state(mut head: BazelHead) -> BazelHead {
    head.options.extend(KEEP_ANALYSIS_STATE.map(str::to_owned));
    head
}

#[inline]
#[must_use]
pub fn incompatible(
    query: &dyn QueryRunner,
    workspace: &Path,
    head: &BazelHead,
    resolver: &str,
) -> bool {
    matches!(
        label_key(resolver).and_then(|key| probe(query, workspace, head, &[resolver])
            .answers
            .remove(&key)),
        Some(Probe::Incompatible)
    )
}

#[inline]
#[must_use]
pub fn run_argv(
    head: &BazelHead,
    resolver: &str,
    launcher: Option<&str>,
    args: &[&str],
) -> Vec<String> {
    match launcher {
        Some(launcher) => iter::once(launcher)
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect(),
        None => backend::resolver_run_argv(head, resolver, args),
    }
}

#[inline]
#[must_use]
pub const fn launcher_env(workspace: &str) -> [(&'static str, &str); 2] {
    [
        ("BUILD_WORKSPACE_DIRECTORY", workspace),
        ("BUILD_WORKING_DIRECTORY", workspace),
    ]
}

#[inline]
#[must_use]
pub fn exit_text(code: Option<i32>) -> String {
    code.map_or_else(|| "by signal".to_owned(), |code| code.to_string())
}

fn probe(
    query: &dyn QueryRunner,
    workspace: &Path,
    head: &BazelHead,
    resolvers: &[&str],
) -> Probed {
    if resolvers.is_empty() {
        return Probed {
            answers: HashMap::new(),
            failure: None,
        };
    }
    match query.run_query(&probe_argv(head, resolvers), workspace) {
        Ok(result) => Probed {
            answers: parse_probes(&String::from_utf8_lossy(&result.stdout)),
            failure: (result.code != Some(0)).then(|| query_failure("cquery", &result)),
        },
        Err(error) => Probed {
            answers: HashMap::new(),
            failure: Some(format!("bazel cquery did not start: {error}")),
        },
    }
}

fn probe_argv(head: &BazelHead, resolvers: &[&str]) -> Vec<String> {
    let mut argv = head.argv("cquery");
    argv.extend([
        "--keep_going".to_owned(),
        "--output=starlark".to_owned(),
        PROBE_EXPR.to_owned(),
        resolvers.join(" + "),
    ]);
    argv
}

#[inline]
#[must_use]
pub fn incompatible_keys(stdout: &str) -> Vec<String> {
    parse_probes(stdout)
        .into_iter()
        .filter_map(|(key, probe)| (probe == Probe::Incompatible).then_some(key))
        .collect()
}

fn parse_probes(stdout: &str) -> HashMap<String, Probe> {
    stdout
        .lines()
        .filter_map(|line| {
            let (label, answer) = line.trim().split_once(' ')?;
            let probe = match answer {
                "incompatible" => Probe::Incompatible,
                path if path.starts_with("bazel-out/") && !path.contains(' ') => {
                    Probe::Executable(path.to_owned())
                }
                _ => return None,
            };
            Some((label_key(label)?, probe))
        })
        .collect()
}

fn query_failure(verb: &str, result: &QueryResult) -> String {
    let stderr = plain_stderr(&result.stderr);
    stderr
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("ERROR:"))
        .map_or_else(
            || format!("bazel {verb} exited {}", exit_text(result.code)),
            str::to_owned,
        )
}

#[inline]
#[must_use]
pub fn label_key(label: &str) -> Option<String> {
    let (_, target) = label.split_once("//")?;
    Some(if target.contains(':') {
        target.to_owned()
    } else {
        let name = target.rsplit_once('/').map_or(target, |(_, name)| name);
        format!("{target}:{name}")
    })
}

fn build<'a>(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
    run_env: &[(&str, &str)],
    resolvers: &[&'a str],
) -> HashMap<&'a str, String> {
    if resolvers.is_empty() {
        return HashMap::new();
    }
    let (detail, built) = match keep_going_build(runner, workspace, head, run_env, resolvers) {
        Ok((None, _)) => return HashMap::new(),
        Ok((Some(detail), built)) => (detail, built),
        Err(error) => (error.to_string(), HashSet::new()),
    };
    resolvers
        .iter()
        .filter(|resolver| !label_key(resolver).is_some_and(|key| built.contains(&key)))
        .map(|resolver| (*resolver, format!("{resolver} did not build: {detail}")))
        .collect()
}

fn keep_going_build(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
    run_env: &[(&str, &str)],
    resolvers: &[&str],
) -> io::Result<(Option<String>, HashSet<String>)> {
    let events = tempfile::NamedTempFile::new()?.into_temp_path();
    let mut argv = backend::resolver_build_argv(head, resolvers);
    let targets = argv.split_off(argv.len() - resolvers.len());
    argv.push("--keep_going".to_owned());
    argv.push(format!("{BEP_FILE}{}", events.display()));
    argv.extend(targets);
    let status = runner.run(&argv, workspace, run_env)?;
    if status.code == Some(0i32) {
        return Ok((None, HashSet::new()));
    }
    let mut built = HashSet::new();
    for_each_event(BufReader::new(File::open(&events)?), |event| {
        built.extend(built_target(&event).and_then(label_key));
    })
    .map_err(io::Error::other)?;
    Ok((
        Some(format!("bazel exited {}", exit_text(status.code))),
        built,
    ))
}

fn execution_root(
    query: &dyn QueryRunner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<String, String> {
    let mut argv = dx_process::settingless_argv(dx_process::SettinglessVerb::Info, &head.startup);
    argv.push("execution_root".to_owned());
    let result = query
        .run_info(&argv, workspace)
        .map_err(|error| format!("bazel info did not start: {error}"))?;
    let root = String::from_utf8_lossy(&result.stdout).trim().to_owned();
    if result.code == Some(0) && !root.is_empty() {
        Ok(root)
    } else {
        Err(query_failure("info", &result))
    }
}
