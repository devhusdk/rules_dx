#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Checks check flags.

#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use std::env;
    use std::fs;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::Command;

    const RECORDER: &str = "#!/bin/sh\n{\n  printf 'launcher\\n'\n  for word in $DX_LAUNCHER_BAZEL_FLAGS; do printf '%s\\n' \"$word\"; done\n  printf 'check\\n'\n  after=\n  for arg in \"$@\"; do\n    if [ -n \"$after\" ]; then printf '%s\\n' \"$arg\"; fi\n    if [ \"$arg\" = -- ]; then after=1; fi\n  done\n} > \"$DX_RECORD\"\n";

    /// A fake `gh` that serves the run list and the jobs of a run from fixture files and applies the `--jq` filter
    /// it is given with the real `jq`, so a filter that does not match the fixture shape fails a test. A listing of
    /// jobs may have one file per call (`jobs-<run>-<call>`), to model a job that starts between two looks.
    const TRIM_GH: &str = r#"#!/bin/bash
dir=$(dirname "$0")
[ -e "$dir/gh_fails" ] && exit 1
if [ "$1" = run ]; then echo "$3" >> "$dir/cancelled"; exit 0; fi
path=$2
filter=
while [ $# -gt 0 ]; do
  if [ "$1" = --jq ]; then filter=$2; fi
  shift
done
case "$path" in
  */actions/workflows/ci.yml/runs\?branch=main\&event=push\&per_page=100) file=$dir/runs;;
  */actions/runs/*/jobs\?per_page=100)
    run=${path#*/runs/}; run=${run%%/*}
    echo x >> "$dir/calls-$run"
    calls=$(wc -l < "$dir/calls-$run")
    file=$dir/jobs-$run-$calls
    [ -e "$file" ] || file=$dir/jobs-$run;;
  *) exit 1;;
esac
[ -e "$file" ] || file=$dir/empty
jq -r "$filter" "$file"
"#;

    struct Listing<'listing> {
        behind: u32,
        gh_exit: u8,
        runs: &'listing str,
        unfinished: &'listing [(&'listing str, u32)],
    }

    struct Recorded {
        check: Vec<String>,
        launcher: Vec<String>,
    }

    fn record(env: &[(&str, &str)]) -> Recorded {
        let dir = dx_test_scratch::scratch("check-flags").unwrap();
        let recorder = dir.path().join("dx");
        let record = dir.path().join("record");
        dx_testing::write(&recorder, RECORDER);
        fs::set_permissions(&recorder, Permissions::from_mode(0o755))
            .expect("make the recorder executable");
        let mut command = Command::new("bash");
        let _unused = command
            .arg(dx_testing::env_file("DX_CHECK_SCRIPT"))
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("DX_RECORD", &record);
        for &(key, value) in env {
            let _with_env = command.env(key, value);
        }
        let script = recorder.to_str().expect("utf-8 path").to_owned();
        let _with_bin = command.env("DX_CHECK_BIN", script);
        let done = command.output().expect("run check.sh");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        let text = dx_testing::read(&record);
        let mut lines = Recorded {
            check: Vec::new(),
            launcher: Vec::new(),
        };
        let mut into_check = false;
        for line in text.lines() {
            match line {
                "launcher" => {}
                "check" => into_check = true,
                word if into_check => lines.check.push(word.to_owned()),
                word => lines.launcher.push(word.to_owned()),
            }
        }
        lines
    }

    fn is_selection(word: &str) -> bool {
        [
            "--test_tag_filters=",
            "--build_tag_filters=",
            "--keep_going",
        ]
        .iter()
        .any(|prefix| word.starts_with(prefix))
    }

    #[test]
    fn bootstrap_build_uses_the_build_flags_of_the_check() {
        let cases: &[&[(&str, &str)]] = &[
            &[],
            &[
                ("BAZEL_CONFIG", "--config=ci"),
                (
                    "BB_ARGS",
                    "--credential_helper=remote.buildbuddy.io=/tmp/helper.sh",
                ),
                (
                    "TESTS",
                    "--test_tag_filters=-audit --build_tag_filters=-resources:nested_bazel:1",
                ),
                ("SCOPE", "--affected --base=HEAD^1"),
            ],
            &[
                ("BAZEL_CONFIG", "--config=ci --config=ci-pr"),
                ("TESTS", "--test_tag_filters=-audit"),
            ],
        ];
        for env in cases {
            let recorded = record(env);
            let (shared, own) = recorded
                .launcher
                .split_at(recorded.launcher.len() - dx_process::BAZEL_SETTINGS.len());
            assert_eq!(own, dx_process::BAZEL_SETTINGS, "{env:?}");
            let (build, selection) = recorded.check.split_at(shared.len());
            assert_eq!(shared, build, "{env:?}");
            assert!(selection.iter().all(|word| is_selection(word)), "{env:?}");
            for flag in [
                "--lockfile_mode=error",
                "--allow_analysis_cache_discard=false",
            ] {
                assert!(recorded.launcher.iter().any(|word| word == flag), "{env:?}");
                assert!(recorded.check.iter().any(|word| word == flag), "{env:?}");
            }
        }
    }

    #[test]
    fn config_flags_reach_the_bootstrap_build() {
        let recorded = record(&[("BAZEL_CONFIG", "--config=ci"), ("SCOPE", "--affected")]);
        assert!(recorded.launcher.iter().any(|word| word == "--config=ci"));
    }

    fn push_base(listing: &Listing<'_>) -> (bool, String) {
        let dir = dx_test_scratch::scratch("push-base").unwrap();
        let mut unfinished = String::new();
        for &(id, count) in listing.unfinished {
            writeln!(unfinished, "*/runs/{id}/jobs*) echo {count};;").unwrap();
        }
        let gh = dir.path().join("gh");
        dx_testing::write(
            &gh,
            &format!(
                "#!/bin/sh\ncase \"$2\" in\n{unfinished}*/jobs*) echo 0;;\n*/compare/*) echo {behind};;\n*) printf '%s' '{runs}';;\nesac\nexit {gh_exit}\n",
                behind = listing.behind,
                runs = listing.runs,
                gh_exit = listing.gh_exit,
            ),
        );
        fs::set_permissions(&gh, Permissions::from_mode(0o755)).expect("make gh executable");
        let path = format!(
            "{}:{}",
            dir.path().display(),
            env::var("PATH").unwrap_or_default()
        );
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_PUSH_BASE_SCRIPT"))
            .env_clear()
            .env("PATH", path)
            .env("GITHUB_REPOSITORY", "owner/repo")
            .env("GITHUB_REF_NAME", "main")
            .env("GITHUB_SHA", "head")
            .env(
                "GITHUB_WORKFLOW_REF",
                "owner/repo/.github/workflows/ci.yml@refs/heads/main",
            )
            .env("GITHUB_RUN_ID", "500")
            .output()
            .expect("run push_base.sh");
        (
            done.status.success(),
            String::from_utf8_lossy(&done.stdout).into_owned(),
        )
    }

    fn runs_only(runs: &str) -> Listing<'_> {
        Listing {
            runs,
            unfinished: &[],
            behind: 1,
            gh_exit: 0,
        }
    }

    #[test]
    fn push_base_skips_cancelled_runs_so_their_commits_get_checked() {
        let runs = "499 cancelled c499\n498 cancelled c498\n497 failure c497\n496 success c496\n";
        assert_eq!(push_base(&runs_only(runs)), (true, "sha=c497\n".to_owned()));
    }

    #[test]
    fn push_base_skips_a_failed_run_whose_jobs_timed_out() {
        let runs = "499 failure c499\n498 failure c498\n497 success c497\n";
        let listing = Listing {
            unfinished: &[("499", 2), ("498", 0)],
            ..runs_only(runs)
        };
        assert_eq!(push_base(&listing), (true, "sha=c498\n".to_owned()));
    }

    #[test]
    fn push_base_is_empty_when_the_window_exceeds_the_cap() {
        for (behind, want) in [(50, "sha=c499\n"), (51, "")] {
            let listing = Listing {
                behind,
                ..runs_only("499 success c499\n")
            };
            assert_eq!(push_base(&listing), (true, want.to_owned()), "{behind}");
        }
    }

    #[test]
    fn push_base_ignores_runs_newer_than_this_one() {
        let runs = "501 success c501\n500 success c500\n499 success c499\n";
        assert_eq!(push_base(&runs_only(runs)), (true, "sha=c499\n".to_owned()));
    }

    #[test]
    fn push_base_is_empty_when_no_finished_run_checked_anything() {
        for runs in ["", "499 cancelled c499\n"] {
            assert_eq!(push_base(&runs_only(runs)), (true, String::new()), "{runs:?}");
        }
    }

    #[test]
    fn push_base_fails_when_the_run_listing_fails() {
        let listing = Listing {
            gh_exit: 1,
            ..runs_only("499 success c499\n")
        };
        assert!(!push_base(&listing).0);
    }

    fn job(name: &str, status: &str) -> String {
        format!(r#"{{"name":"{name}","status":"{status}"}}"#)
    }

    fn run(id: u32, status: &str, attempt: u32) -> String {
        format!(r#"{{"id":{id},"status":"{status}","run_attempt":{attempt}}}"#)
    }

    /// Runs the trim script as run 500. `runs` are the listed workflow runs and `jobs` the job listings per run,
    /// each a list of calls. Returns whether the script succeeded and the ids it cancelled.
    fn trimmed(runs: &[String], jobs: &[(u32, &[&[String]])], gh_fails: bool) -> (bool, Vec<String>) {
        let dir = dx_test_scratch::scratch("trim-main-queue").unwrap();
        let gh = dir.path().join("gh");
        dx_testing::write(&gh, TRIM_GH);
        fs::set_permissions(&gh, Permissions::from_mode(0o755)).expect("make gh executable");
        dx_testing::write(
            &dir.path().join("runs"),
            &format!(r#"{{"workflow_runs":[{}]}}"#, runs.join(",")),
        );
        dx_testing::write(&dir.path().join("empty"), r#"{"jobs":[]}"#);
        for &(id, calls) in jobs {
            for (call, listing) in (1usize..).zip(calls.iter()) {
                let name = if calls.len() == 1 {
                    format!("jobs-{id}")
                } else {
                    format!("jobs-{id}-{call}")
                };
                dx_testing::write(
                    &dir.path().join(name),
                    &format!(r#"{{"jobs":[{}]}}"#, listing.join(",")),
                );
            }
        }
        if gh_fails {
            dx_testing::write(&dir.path().join("gh_fails"), "");
        }
        let path = format!(
            "{}:{}",
            dir.path().display(),
            env::var("PATH").unwrap_or_default()
        );
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_TRIM_MAIN_QUEUE_SCRIPT"))
            .env_clear()
            .env("PATH", path)
            .env("GITHUB_REPOSITORY", "owner/repo")
            .env("GITHUB_REF_NAME", "main")
            .env(
                "GITHUB_WORKFLOW_REF",
                "owner/repo/.github/workflows/ci.yml@refs/heads/main",
            )
            .env("GITHUB_RUN_ID", "500")
            .output()
            .expect("run trim_main_queue.sh");
        let cancelled = fs::read_to_string(dir.path().join("cancelled"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        (done.status.success(), cancelled)
    }

    fn waiting(id: u32) -> String {
        run(id, "queued", 1)
    }

    #[test]
    fn the_trim_keeps_the_oldest_waiting_run_and_cancels_the_rest() {
        let runs = [waiting(497), waiting(498), waiting(499), waiting(500)];
        let queued = [job("check (linux_x86_64)", "queued")];
        let jobs: [(u32, &[&[String]]); 1] = [(498, &[&queued])];
        assert_eq!(trimmed(&runs, &jobs, false), (true, vec!["498".to_owned(), "499".to_owned()]));
    }

    #[test]
    fn the_trim_never_touches_a_run_with_a_check_job_started() {
        let runs = [waiting(495), waiting(497), waiting(498), waiting(499), run(496, "completed", 1)];
        let started = [job("check (linux_x86_64)", "queued"), job("check (macos_arm64)", "in_progress")];
        let other = [job("e2e scope", "in_progress")];
        let jobs: [(u32, &[&[String]]); 2] = [(495, &[&started]), (497, &[&other])];
        assert_eq!(trimmed(&runs, &jobs, false), (true, vec!["498".to_owned(), "499".to_owned()]));
    }

    #[test]
    fn the_trim_leaves_newer_runs_re_runs_and_a_lone_waiting_run_alone() {
        let runs = [waiting(499), run(498, "in_progress", 2), waiting(500), waiting(501)];
        assert_eq!(trimmed(&runs, &[], false), (true, Vec::new()));
        assert_eq!(trimmed(&[], &[], false), (true, Vec::new()));
    }

    #[test]
    fn the_trim_does_not_cancel_a_run_whose_check_job_started_after_the_first_look() {
        let runs = [waiting(497), waiting(498), waiting(499)];
        let queued = [job("check (linux_x86_64)", "requested")];
        let started = [job("check (linux_x86_64)", "in_progress")];
        let jobs: [(u32, &[&[String]]); 1] = [(498, &[&queued, &started])];
        assert_eq!(trimmed(&runs, &jobs, false), (true, vec!["499".to_owned()]));
    }

    #[test]
    fn the_trim_succeeds_when_the_api_fails() {
        let runs = [waiting(497), waiting(498), waiting(499)];
        assert_eq!(trimmed(&runs, &[], true), (true, Vec::new()));
    }
}
