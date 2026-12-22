#[cfg(test)]
mod tests {
    use dx_test_scratch::TempDir;
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    const RECORD: &str = "for word in \"${0##*/}\" \"$@\"; do printf '%s ' \"$word\"; done >> \"$DX_CALLS\"\necho >> \"$DX_CALLS\"\n";
    const BLOCKED: &str = "blocked-issues";
    const COMPARE: &str = "gh api repos/a/b/compare/v2...abc --jq .status";
    const LIST_OPEN: &str = "gh pr list --head locks/refresh --base main --state open --json number --jq .[0].number // empty";
    const PUSH: &str = "git push --force origin HEAD:refs/heads/locks/refresh";
    const PLAN: &str =
        "bazel run --noshow_progress //cli/exec_update:plan_merges -- main locks/refresh";
    const BASE_TREE: &str = "git checkout --quiet --detach HEAD~1";
    const CHANGES: [&str; 5] = ["bazel", "gh pr", "git checkout", "git commit", "git push"];

    struct Harness {
        scratch: TempDir,
    }

    impl Harness {
        fn new(name: &str, gh: &str) -> Self {
            let harness = Self {
                scratch: dx_test_scratch::tempdir(name),
            };
            harness.stub("gh", gh);
            harness
        }

        fn stub(&self, tool: &str, answers: &str) {
            dx_testing::shell_script(
                &self.work().join("bin").join(tool),
                &format!("{RECORD}case \"$*\" in\n{answers}\nesac\n"),
            );
        }

        fn work(&self) -> &Path {
            self.scratch.path()
        }

        fn output(&self, script: &str, env: &[(&str, &str)]) -> Output {
            Command::new("bash")
                .arg(dx_testing::env_file(script))
                .current_dir(self.work())
                .env_clear()
                .env(
                    "PATH",
                    format!("{}:/usr/bin:/bin", self.work().join("bin").display()),
                )
                .env("DX_CALLS", self.work().join("calls"))
                .env("GH_REPO", "owner/repo")
                .env("GITHUB_STEP_SUMMARY", self.work().join("summary"))
                .env("RUNNER_TEMP", self.work())
                .envs(env.iter().copied())
                .run_output()
                .unwrap_or_else(|error| panic!("run {script}: {error}"))
        }

        fn run(&self, script: &str, env: &[(&str, &str)]) -> String {
            let done = self.output(script, env);
            dx_testing::assert_success(&done);
            dx_testing::exit_codes::stdout(&done)
        }

        fn unblock(&self) -> String {
            self.run("DX_BLOCKED_ISSUES_SH", &[])
        }

        fn refresh(&self) {
            drop(self.run(
                "DX_LOCK_PULL_REQUEST_SH",
                &[("BASE", "main"), ("BRANCH", "locks/refresh")],
            ));
        }

        fn calls(&self, wanted: &[&str]) -> Vec<String> {
            dx_testing::read(&self.work().join("calls"))
                .lines()
                .map(str::trim_end)
                .filter(|call| wanted.iter().any(|start| call.starts_with(start)))
                .map(str::to_owned)
                .collect()
        }
    }

    #[test]
    fn issues_without_a_priority_are_listed_and_warned_about() {
        let harness = Harness::new(
            "unlabelled",
            "'issue list '*) printf '%s\\n' '#3 a * title' '#9 other' ;;",
        );
        assert_eq!(
            harness.run("DX_UNLABELLED_ISSUES_SH", &[]),
            "::warning title=Unlabelled issue::#3 a * title needs a P0 to P3 label\n\
             ::warning title=Unlabelled issue::#9 other needs a P0 to P3 label\n"
        );
        let summary = dx_testing::read(&harness.work().join("summary"));
        let (heading, list) = summary.split_once('\n').expect("a heading line");
        assert!(heading.ends_with(": 2"), "{heading}");
        assert_eq!(list, "\n- #3 a * title\n- #9 other\n");
    }

    #[test]
    fn no_unlabelled_issue_gives_no_warning() {
        let harness = Harness::new("labelled", "");
        assert_eq!(harness.run("DX_UNLABELLED_ISSUES_SH", &[]), "");
        let summary = dx_testing::read(&harness.work().join("summary"));
        assert!(summary.ends_with(": 0\n\n"), "{summary}");
    }

    #[test]
    fn the_nightly_issue_is_opened_once_and_closed_by_a_pass() {
        for (open_issue, passed, expected) in [
            (
                "",
                "false",
                "gh issue create --title nightly CI failed --body Nightly CI failed in https://run",
            ),
            (
                "7",
                "false",
                "gh issue comment 7 --body Nightly CI failed again in https://run",
            ),
            (
                "7",
                "true",
                "gh issue close 7 --comment Nightly CI passed in https://run",
            ),
            ("", "true", ""),
        ] {
            let harness = Harness::new(
                "nightly-issue",
                &format!("'issue list '*) echo {open_issue} ;;"),
            );
            drop(harness.run(
                "DX_NIGHTLY_ISSUE_SH",
                &[("PASSED", passed), ("RUN_URL", "https://run")],
            ));
            assert_eq!(
                harness.calls(&["gh issue c"]).concat(),
                expected,
                "{open_issue:?} {passed}"
            );
        }
    }

    #[test]
    fn only_labels_absent_from_the_repository_are_reported() {
        let harness = Harness::new(
            "labels",
            "'label list '*) printf '%s\\n' bug enhancement needs-host tracking P0 P1 P2 P3 dogfood-old inline ;;",
        );
        for (name, text) in [
            (
                "one.md",
                "---\nlabels: [inline, \"quoted\"]\ntitle: x\n---\nlabels: body\n",
            ),
            (
                "two.md",
                "---\nlabels:\n  - listed\nassignees:\n  - someone\n---\n",
            ),
        ] {
            dx_test_scratch::write_file(
                harness.work(),
                &format!(".github/ISSUE_TEMPLATE/{name}"),
                text,
            );
        }
        assert_eq!(
            harness.run("DX_MISSING_LABELS_SH", &[]),
            ["dogfood", "listed", "quoted"]
                .map(|name| format!(
                    "::warning title=Missing label::label {name} is documented or used by an issue template but does not exist\n"
                ))
                .concat()
        );
    }

    #[test]
    fn a_blocked_issue_without_a_blocker_is_asked_once() {
        let harness = Harness::new(
            BLOCKED,
            "'issue list '*) printf '4\\t\\n6\\t\\n' ;;\n'issue view 6 '*) echo '<!-- blocked-on-missing -->' ;;",
        );
        let log = harness.unblock();
        assert_eq!(log.lines().count(), 2, "{log}");
        assert_eq!(
            harness.calls(&["gh issue comment", "gh issue edit"]),
            ["gh issue comment 4 --body <!-- blocked-on-missing -->"]
        );
    }

    #[test]
    fn an_issue_is_unblocked_only_when_every_blocker_is_closed() {
        let harness = Harness::new(
            BLOCKED,
            "'issue list '*) printf '1\\tBlocked on: #10, a/b#11\\n2\\tBlocked on: #10, #12\\n3\\tBlocked on: owner\\n5\\tBlocked on: #13\\n' ;;\n*/issues/10\\ * | */issues/11\\ *) echo true ;;\n*/issues/12\\ *) echo false ;;\n*/issues/13\\ *) exit 1 ;;",
        );
        assert_eq!(harness.unblock(), "");
        assert_eq!(
            harness.calls(&["gh issue comment", "gh issue edit"]),
            [
                "gh issue comment 1 --body Unblocked: a/b#11 closed, #10 closed",
                "gh issue edit 1 --remove-label blocked",
            ]
        );
    }

    #[test]
    fn every_blocker_on_the_line_is_looked_up_in_its_own_repository() {
        let cases: [(&str, &[&str], &str); 11] = [
            (
                "#4 and #5",
                &["owner/repo/issues/4", "owner/repo/issues/5"],
                "#4 closed, #5 closed",
            ),
            (
                "a/b#2, #3",
                &["a/b/issues/2", "owner/repo/issues/3"],
                "a/b#2 closed, #3 closed",
            ),
            (
                "https://github.com/owner/repo/pull/9 https://github.com/a.c/b_d/issues/7",
                &["owner/repo/issues/9", "a.c/b_d/issues/7"],
                "https://github.com/owner/repo/pull/9 closed, https://github.com/a.c/b_d/issues/7 closed",
            ),
            (
                "https://github.com/a/b/pull/ a/b# x/y# /y # 1 \u{e9} #6",
                &["owner/repo/issues/6"],
                "#6 closed",
            ),
            (
                "x/a/b#1y#2",
                &["a/b/issues/1", "owner/repo/issues/2"],
                "a/b#1 closed, #2 closed",
            ),
            ("a/b#1 released", &["a/b/issues/1"], "a/b#1 closed"),
            (
                "https://github.com/a/release-please/pull/5",
                &["a/release-please/issues/5"],
                "https://github.com/a/release-please/pull/5 closed",
            ),
            (
                "https://github.com/a/b/pull/8 (merged and in a b release)",
                &["a/b/pulls/8", "a/b/releases/latest", "a/b/compare/v2...abc"],
                "https://github.com/a/b/pull/8 released in v2",
            ),
            (
                "a/b#7, Release",
                &["a/b/pulls/7", "a/b/releases/latest", "a/b/compare/v2...abc"],
                "a/b#7 released in v2",
            ),
            (
                "#4, owner/repo#5, Owner/Repo#6 in a release",
                &[
                    "owner/repo/issues/5",
                    "Owner/Repo/issues/6",
                    "owner/repo/issues/4",
                ],
                "owner/repo#5 closed, Owner/Repo#6 closed, #4 closed",
            ),
            ("owner cuts the release", &[], ""),
        ];
        for (line, lookups, written) in cases {
            let harness = Harness::new(
                BLOCKED,
                &format!(
                    "'issue list '*) printf '1\\tBlocked on: {line}\\n' ;;\napi\\ */issues/*) echo true ;;\napi\\ */pulls/*) echo abc ;;\napi\\ */releases/latest\\ *) echo v2 ;;\napi\\ */compare/*) echo behind ;;"
                ),
            );
            assert_eq!(harness.unblock(), "", "{line}");
            let asked: Vec<String> = harness
                .calls(&["gh api repos/"])
                .iter()
                .filter_map(|call| call.split(' ').nth(2))
                .map(|path| path.trim_start_matches("repos/").to_owned())
                .collect();
            assert_eq!(asked, lookups, "{line}");
            let comments = harness.calls(&["gh issue comment"]);
            let expected: Vec<String> = (!written.is_empty())
                .then(|| format!("gh issue comment 1 --body Unblocked: {written}"))
                .into_iter()
                .collect();
            assert_eq!(comments, expected, "{line}");
        }
    }

    fn release(tag: &str, status: &str) -> Harness {
        Harness::new(
            BLOCKED,
            &format!(
                "'issue list '*) printf '1\\tBlocked on: a/b#11 (merged and in a b release)\\n' ;;\n*/pulls/11\\ *) echo abc ;;\n*/releases/latest\\ *) {tag} ;;\n*/compare/*) echo {status} ;;"
            ),
        )
    }

    #[test]
    fn a_release_blocker_waits_for_a_release_with_the_merge_commit() {
        let released = release("echo v2", "behind");
        assert_eq!(released.unblock(), "");
        assert_eq!(
            released.calls(&[
                "gh api repos/a/b/compare",
                "gh issue comment",
                "gh issue edit"
            ]),
            [
                COMPARE,
                "gh issue comment 1 --body Unblocked: a/b#11 released in v2",
                "gh issue edit 1 --remove-label blocked",
            ]
        );
        let waiting = release("echo v2", "ahead");
        assert_eq!(waiting.unblock(), "");
        assert_eq!(
            waiting.calls(&[
                "gh api repos/a/b/compare",
                "gh issue comment",
                "gh issue edit"
            ]),
            [COMPARE]
        );
    }

    #[test]
    fn a_release_blocker_without_any_release_warns() {
        let harness = release("exit 1", "behind");
        assert_eq!(
            harness.unblock(),
            "::warning title=No release to check::#1: a/b has no latest GitHub release\n"
        );
        assert_eq!(
            harness.calls(&["gh issue comment", "gh issue edit"]),
            Vec::<String>::new()
        );
    }

    fn locks(open: &str, git: &str) -> Harness {
        let harness = Harness::new(
            "locks",
            &format!("'pr list '*) echo {open} ;;\n'pr create '*) echo 5 ;;"),
        );
        harness.stub("bazel", "");
        harness.stub("git", git);
        harness
    }

    #[test]
    fn current_locks_close_an_open_pull_request() {
        let open = locks("5", "");
        open.refresh();
        assert_eq!(
            open.calls(&CHANGES),
            [
                LIST_OPEN,
                "gh pr close 5 --delete-branch --comment The locks on main are current, so this refresh is no longer needed.",
            ]
        );
        let none = locks("", "");
        none.refresh();
        assert_eq!(none.calls(&CHANGES), [LIST_OPEN]);
    }

    #[test]
    fn changed_locks_open_a_pull_request_and_plan_its_merge() {
        let harness = locks("", "'diff --cached --quiet' | 'fetch '*) exit 1 ;;");
        harness.refresh();
        assert_eq!(
            harness.calls(&CHANGES),
            [
                LIST_OPEN,
                "git commit -m locks: nightly refresh",
                PUSH,
                "gh pr create --base main --head locks/refresh --title locks: nightly refresh --body Locks regenerated by `dx generate --apply` on main. The lock-refresh run checks this commit and merges it when every check passes.",
                BASE_TREE,
                PLAN,
            ]
        );
    }

    #[test]
    fn a_branch_that_holds_the_locks_is_not_pushed_again() {
        let same = locks("5", "'diff --cached --quiet') exit 1 ;;");
        same.refresh();
        assert_eq!(same.calls(&["bazel", "git push"]), [PLAN]);
        let stale = locks(
            "5",
            "'diff --cached --quiet' | 'diff --quiet HEAD FETCH_HEAD') exit 1 ;;",
        );
        stale.refresh();
        assert_eq!(stale.calls(&["bazel", "git push"]), [PUSH, PLAN]);
    }

    #[test]
    fn only_untested_updates_are_planned_and_the_exit_code_of_dx_is_kept() {
        let notice = |code: &str, branch: &str| {
            format!(r#"{{"event":"notice","code":"{code}","scope":["{branch}"]}}"#)
        };
        let guarded = notice("update_pr", "dx-update/npm");
        let cargo = notice("update_pr_untested", "dx-update/cargo");
        let pins = notice("update_pr_untested", "dx-update/pins");
        let finished = r#"{"event":"command_finished"}"#.to_owned();
        for (events, code, plan) in [
            (
                [&guarded, &cargo, &pins, &finished],
                0,
                &[
                    "bazel run --noshow_progress //cli/exec_update:plan_merges -- main dx-update/cargo dx-update/pins",
                ][..],
            ),
            (
                [&guarded, &cargo, &finished, &finished],
                1,
                &[
                    "bazel run --noshow_progress //cli/exec_update:plan_merges -- main dx-update/cargo",
                ],
            ),
            ([&guarded, &guarded, &finished, &finished], 0, &[]),
            ([&guarded, &guarded, &finished, &finished], 3, &[]),
        ] {
            let lines = events.map(|event| format!("echo '{event}'")).join("\n");
            let harness = Harness::new("update-prs", "");
            harness.stub("bazel", "");
            harness.stub("dx", &format!("'update --pr '*) {lines}\nexit {code} ;;"));
            let done = harness.output("DX_UPDATE_PRS_SH", &[("BASE", "main")]);
            assert_eq!(done.status.code(), Some(code), "{events:?}");
            assert_eq!(harness.calls(&["bazel"]), plan, "{events:?}");
        }
    }

    #[test]
    fn only_the_checked_head_of_a_passing_pull_request_is_merged() {
        const GITHUB: &str = r#"'pr merge '*)
  number=$3 wanted=
  while [ $# -gt 0 ]; do
    case "$1" in --match-head-commit) wanted=$2 ;; esac
    shift
  done
  head=$(cat head)
  if [ "${wanted:-$head}" != "$head" ]; then
    printf '%s\n' 'Head branch was modified.' 'Review and try the merge again.' >&2
    exit 1
  fi
  echo "$number $head" > merged ;;"#;
        for (result, head, merged, reason) in [
            ("success", "tested", "7 tested\n", ""),
            ("success", "moved", "", "Head branch was modified."),
            ("failure", "tested", "", "result failure"),
            ("cancelled", "tested", "", "result cancelled"),
            ("skipped", "tested", "", "result skipped"),
            ("", "tested", "", "result missing"),
        ] {
            let harness = Harness::new("merge-tested", GITHUB);
            for (file, text) in [("head", head), ("merged", "")] {
                dx_test_scratch::write_file(harness.work(), file, text);
            }
            let done = harness.output(
                "DX_MERGE_TESTED_SH",
                &[
                    ("PR", "7"),
                    ("SHA", "tested"),
                    ("RESULT", result),
                    ("RUN_URL", "https://run"),
                ],
            );
            assert_eq!(
                dx_testing::read(&harness.work().join("merged")),
                merged,
                "{result:?} {head}"
            );
            assert_eq!(
                done.status.success(),
                !merged.is_empty(),
                "{result:?} {head}"
            );
            let comments = harness.calls(&["gh pr comment 7 "]);
            let warning = dx_testing::exit_codes::stdout(&done);
            if reason.is_empty() {
                assert_eq!(comments, Vec::<String>::new());
            } else {
                assert!(comments.concat().contains(reason), "{comments:?}");
                assert!(warning.contains(reason), "{warning}");
                assert_eq!(warning.lines().count(), 1, "{warning}");
            }
        }
    }
}
