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
    const QUEUE: &str = "gh pr merge 5 --auto --squash";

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

        fn run(&self, script: &str, env: &[(&str, &str)]) -> String {
            let done: Output = Command::new("bash")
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
                .envs(env.iter().copied())
                .run_output()
                .unwrap_or_else(|error| panic!("run {script}: {error}"));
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
        harness.stub("git", git);
        harness
    }

    #[test]
    fn current_locks_close_an_open_pull_request() {
        let changes = ["gh pr", "git commit", "git push"];
        let open = locks("5", "");
        open.refresh();
        assert_eq!(
            open.calls(&changes),
            [
                LIST_OPEN,
                "gh pr close 5 --delete-branch --comment The locks on main are current, so this refresh is no longer needed.",
            ]
        );
        let none = locks("", "");
        none.refresh();
        assert_eq!(none.calls(&changes), [LIST_OPEN]);
    }

    #[test]
    fn changed_locks_open_a_pull_request_that_merges_itself() {
        let harness = locks("", "'diff --cached --quiet' | 'fetch '*) exit 1 ;;");
        harness.refresh();
        assert_eq!(
            harness.calls(&["gh pr", "git commit", "git push"]),
            [
                LIST_OPEN,
                "git commit -m locks: nightly refresh",
                PUSH,
                "gh pr create --base main --head locks/refresh --title locks: nightly refresh --body Locks regenerated by `dx generate --apply` on main. Merges once CI is green.",
                QUEUE,
            ]
        );
    }

    #[test]
    fn a_branch_that_holds_the_locks_is_not_pushed_again() {
        let same = locks("5", "'diff --cached --quiet') exit 1 ;;");
        same.refresh();
        assert_eq!(same.calls(&["git push", "gh pr merge"]), [QUEUE]);
        let stale = locks(
            "5",
            "'diff --cached --quiet' | 'diff --quiet HEAD FETCH_HEAD') exit 1 ;;",
        );
        stale.refresh();
        assert_eq!(stale.calls(&["git push", "gh pr merge"]), [PUSH, QUEUE]);
    }
}
