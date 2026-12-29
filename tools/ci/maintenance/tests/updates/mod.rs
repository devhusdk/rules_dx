use crate::harness::Harness;
use dx_test_git::{commit_all, git_ok, init_bare, init_main};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::LazyLock;

const DOES_NOT_APPLY: &str = "its patch does not apply";
const LOCKS: &str = "locks/refresh";
const RUN_URL: &str = "https://github.example/run";
const UPDATE: &str = "dx-update/tool";

static START: LazyLock<GitHub> = LazyLock::new(GitHub::start);
static OPENED: LazyLock<(GitHub, String)> = LazyLock::new(GitHub::open);

type Edit<'run> = dyn Fn(&Path) + 'run;

struct GitHub {
    harness: Harness,
}

struct Published {
    checked: Output,
    merges: Vec<Merge>,
}

impl Published {
    fn numbers(&self) -> Vec<u64> {
        self.merges.iter().map(|merge| merge.number).collect()
    }
}

struct Merge {
    number: u64,
    sha: String,
}

struct Round {
    main: String,
    sha: String,
}

fn text(output: &Output) -> String {
    dx_testing::exit_codes::stdout(output)
}

fn mergeable(title: &str) -> Value {
    json!({"title": title, "body": "Notes", "merge": true})
}

impl GitHub {
    fn new(name: &str) -> Self {
        START.copy(name)
    }

    fn copy(&self, name: &str) -> Self {
        Self {
            harness: self.harness.copy(name),
        }
    }

    fn start() -> Self {
        let harness = Harness::new("start", "*) exec bash \"$FAKE_GITHUB_SH\" \"$@\" ;;");
        let github = Self { harness };
        let work = github.harness.work();
        init_bare(&github.origin(), work);
        let clone = github.clone_dir();
        fs::create_dir_all(&clone).expect("create the clone");
        init_main(&clone, work);
        for file in [
            ".github/workflows/ci.yml",
            "MODULE.bazel.lock",
            "defs.bzl",
            "pins.json",
            "tools/ci/MODULE.bazel.lock",
            "tools/ci/check.sh",
        ] {
            dx_test_scratch::write_file(&clone, file, "old\n");
        }
        commit_all(&clone, work, "start");
        drop(github.git(&["remote", "add", "origin", "../github/origin.git"]));
        drop(github.git(&["push", "--quiet", "origin", "main"]));
        github
    }

    fn origin(&self) -> PathBuf {
        self.harness.work().join("github/origin.git")
    }

    fn clone_dir(&self) -> PathBuf {
        self.harness.work().join("clone")
    }

    fn updates(&self) -> PathBuf {
        self.harness.work().join("updates")
    }

    fn git(&self, args: &[&str]) -> String {
        git_ok(&self.clone_dir(), self.harness.work(), args)
            .trim()
            .to_owned()
    }

    fn at_origin(&self, args: &[&str]) -> String {
        git_ok(&self.origin(), self.harness.work(), args)
            .trim()
            .to_owned()
    }

    fn branches(&self) -> Vec<String> {
        self.at_origin(&["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"])
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn push_file(&self, branch: &str, file: &str, content: &str) {
        drop(self.git(&["fetch", "--quiet", "origin", branch]));
        drop(self.git(&["checkout", "--quiet", "--detach", "FETCH_HEAD"]));
        dx_test_scratch::write_file(&self.clone_dir(), file, content);
        commit_all(&self.clone_dir(), self.harness.work(), "someone else");
        let target = format!("HEAD:refs/heads/{branch}");
        drop(self.git(&["push", "--quiet", "origin", &target]));
        drop(self.git(&["checkout", "--quiet", "main"]));
    }

    fn push_file_before(&self, call: &str, branch: &str, file: &str, content: &str) {
        let before = self.at_origin(&["rev-parse", branch]);
        self.push_file(branch, file, content);
        let late = self.at_origin(&["rev-parse", branch]);
        let target = format!("refs/heads/{branch}");
        drop(self.at_origin(&["update-ref", &target, &before]));
        dx_test_scratch::write_file(
            self.harness.work(),
            &format!("github/late-{call}"),
            &format!("{branch} {late}\n"),
        );
    }

    fn pull(&self, number: u64) -> Value {
        let file = self.harness.work().join(format!("github/{number}.json"));
        serde_json::from_str(&dx_testing::read(&file)).expect("the pull request parses")
    }

    fn comment(&self, number: u64) -> String {
        let pull = self.pull(number);
        assert_eq!(pull["state"], "OPEN");
        match pull["comments"].as_array().expect("comments").as_slice() {
            [comment] => comment.as_str().expect("a comment").to_owned(),
            comments => panic!("one comment expected: {comments:?}"),
        }
    }

    fn hand_over(&self, branch: &str, record: &Value, edit: &Edit<'_>) {
        let clone = self.clone_dir();
        edit(&clone);
        drop(self.git(&["add", "--all"]));
        let folder = self.updates().join(branch);
        fs::create_dir_all(&folder).expect("create the folder of the update");
        let patch = format!("--output={}", folder.join("changes.patch").display());
        drop(self.git(&[
            "diff",
            "--cached",
            "--binary",
            "--full-index",
            "--no-renames",
            &patch,
        ]));
        drop(self.git(&["reset", "--quiet", "--hard"]));
        dx_test_scratch::write_file(&folder, "update.json", &record.to_string());
    }

    fn hand_over_pins(&self, branch: &str, content: &str) {
        self.hand_over(branch, &mergeable("tool: 1 to 2"), &|root| {
            dx_test_scratch::write_file(root, "pins.json", content);
        });
    }

    fn step(&self, dir: &Path, script: &str, env: &[(&str, &str)]) -> (Output, PathBuf) {
        let answers = self.harness.work().join("step-output");
        fs::write(&answers, "").expect("empty the step output");
        let fake = dx_testing::env_file("DX_FAKE_GITHUB_SH");
        let fake = fake.canonicalize().expect("the fake exists");
        let updates = self.updates();
        let github = self.harness.work().join("github");
        let mut all = vec![
            ("BASE", "main"),
            ("FAKE_GITHUB", github.to_str().expect("utf-8 path")),
            ("FAKE_GITHUB_SH", fake.to_str().expect("utf-8 path")),
            ("GITHUB_OUTPUT", answers.to_str().expect("utf-8 path")),
            ("RUN_URL", RUN_URL),
            ("UPDATES", updates.to_str().expect("utf-8 path")),
        ];
        all.extend_from_slice(env);
        (self.harness.output_in(dir, script, &all), answers)
    }

    fn publish(&self) -> Published {
        let clone = self.clone_dir();
        let (checked, answers) = self.step(&clone, "DX_CHECK_UPDATES_SH", &[]);
        let branches = answer(&answers, "branches");
        let merges = if branches == "[]" {
            Vec::new()
        } else {
            let (published, plan) = self.step(
                &clone,
                "DX_PUBLISH_UPDATES_SH",
                &[("BRANCHES", branches.as_str())],
            );
            dx_testing::assert_success(&published);
            let merges: Vec<Value> =
                serde_json::from_str(&answer(&plan, "merges")).expect("the updates to merge");
            merges
                .iter()
                .map(|merge| Merge {
                    number: merge["number"].as_u64().expect("a number"),
                    sha: merge["sha"].as_str().expect("a commit").to_owned(),
                })
                .collect()
        };
        Published { checked, merges }
    }

    fn opened(name: &str) -> (Self, String) {
        let (github, sha) = &*OPENED;
        (github.copy(name), sha.clone())
    }

    fn open() -> (Self, String) {
        let github = Self::new("open");
        github.hand_over_pins(UPDATE, "new\n");
        let published = github.publish();
        assert_eq!(published.numbers(), [1]);
        let sha = published.merges[0].sha.clone();
        assert_eq!(github.at_origin(&["rev-parse", UPDATE]), sha);
        (github, sha)
    }

    fn start_round(&self, expected: &str) -> (Output, Round) {
        let (output, answers) = self.step(
            &self.clone_dir(),
            "DX_START_ROUND_SH",
            &[("EXPECTED", expected), ("PR", "1")],
        );
        let round = Round {
            main: answer(&answers, "main"),
            sha: answer(&answers, "sha"),
        };
        (output, round)
    }

    fn finish_round(&self, round: &Round, result: &str, last: &str) -> (Output, String) {
        let (output, answers) = self.step(
            &self.clone_dir(),
            "DX_MERGE_TESTED_SH",
            &[
                ("LAST", last),
                ("MAIN", &round.main),
                ("PR", "1"),
                ("RESULT", result),
                ("SHA", &round.sha),
            ],
        );
        (output, answer(&answers, "main_moved"))
    }

    fn file_at(&self, revision: &str, file: &str) -> String {
        self.at_origin(&["show", &format!("{revision}:{file}")])
    }
}

fn answer(file: &Path, name: &str) -> String {
    dx_testing::read(file)
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn an_update_opens_one_pull_request_and_later_runs_edit_or_close_it() {
    let github = GitHub::new("one-pull");
    let title = "tool: $(touch owned) `touch owned`";
    let publish = |content: &str, record: &Value| {
        github.hand_over(UPDATE, record, &|root| {
            dx_test_scratch::write_file(root, "pins.json", content);
        });
        let published = github.publish();
        dx_testing::assert_success(&published.checked);
        published.numbers()
    };
    assert_eq!(publish("new\n", &mergeable(title)), [1]);
    assert_eq!(github.pull(1)["title"], title);
    assert_eq!(github.file_at(UPDATE, "pins.json"), "new");
    let first = github.at_origin(&["rev-parse", UPDATE]);
    assert_eq!(publish("new\n", &mergeable("tool: again")), [1]);
    assert_eq!(github.at_origin(&["rev-parse", UPDATE]), first);
    assert_eq!(github.pull(1)["title"], "tool: again");
    let by_hand = json!({"title": "tool: 3", "body": "Notes", "merge": false});
    assert_eq!(publish("newer\n", &by_hand), Vec::<u64>::new());
    assert_eq!(github.file_at(UPDATE, "pins.json"), "newer");
    assert_eq!(
        publish("newer\n", &json!({"close": "No longer needed."})),
        Vec::<u64>::new()
    );
    assert_eq!(github.pull(1)["state"], "CLOSED");
    assert_eq!(github.pull(1)["comments"], json!(["No longer needed."]));
    assert_eq!(github.branches(), ["main"]);
    assert!(!github.clone_dir().join("owned").exists());
}

#[test]
fn a_pull_request_from_a_fork_is_not_taken_for_the_update() {
    let github = GitHub::new("fork-pull");
    let fork = json!({
        "number": 1, "state": "OPEN", "headRefName": UPDATE, "baseRefName": "main",
        "title": "fork", "isCrossRepository": true, "comments": [],
    });
    dx_test_scratch::write_file(github.harness.work(), "github/1.json", &fork.to_string());
    github.hand_over_pins(UPDATE, "new\n");
    assert_eq!(github.publish().numbers(), [2]);
    assert_eq!(github.pull(1), fork);
}

#[test]
fn a_patch_outside_the_files_of_an_update_is_refused_and_the_others_are_published() {
    let write =
        |file: &'static str| move |root: &Path| dx_test_scratch::write_file(root, file, "x\n");
    let script = write("defs.bzl");
    let new_file = write("tools/new.sh");
    let pins = write("pins.json");
    let protected_lock = write("tools/ci/MODULE.bazel.lock");
    let link = |root: &Path| {
        let sandbox = root.parent().expect("the clone has a parent");
        fs::write(root.join("pins.json"), "defs.bzl").expect("write the link target");
        drop(git_ok(root, sandbox, &["config", "core.symlinks", "false"]));
        let blob = git_ok(root, sandbox, &["hash-object", "-w", "pins.json"]);
        let entry = format!("120000,{},pins.json", blob.trim());
        drop(git_ok(
            root,
            sandbox,
            &["update-index", "--cacheinfo", &entry],
        ));
    };
    let executable = |root: &Path| {
        let sandbox = root.parent().expect("the clone has a parent");
        drop(git_ok(root, sandbox, &["config", "core.filemode", "false"]));
        drop(git_ok(
            root,
            sandbox,
            &["update-index", "--chmod=+x", "pins.json"],
        ));
    };
    let nested_module = write("app/MODULE.bazel");
    let unowned_manifest = write("powershell/Other.requirements.psd1");
    let unread_lock = write("app/package-lock.json");
    let unowned_lock = write("app/other.lock.json");
    let unowned_cabal = write("app/app.cabal");
    let nested_cabal = write("haskell/private/tools/weeder/nested/app.cabal");
    let titled = mergeable("bad");
    let cases: [(&str, &str, &Value, &Edit<'_>); 15] = [
        ("code", "dx-update/bad", &titled, &script),
        ("new file", "dx-update/bad", &titled, &new_file),
        ("symlink", "dx-update/bad", &titled, &link),
        ("executable", "dx-update/bad", &titled, &executable),
        ("nested module", "dx-update/bad", &titled, &nested_module),
        (
            "manifest without a set",
            "dx-update/bad",
            &titled,
            &unowned_manifest,
        ),
        (
            "lock that no set reads",
            "dx-update/bad",
            &titled,
            &unread_lock,
        ),
        (
            "lock without a set",
            "dx-update/bad",
            &titled,
            &unowned_lock,
        ),
        (
            "cabal file without a set",
            "dx-update/bad",
            &titled,
            &unowned_cabal,
        ),
        (
            "cabal file below a set",
            "dx-update/bad",
            &titled,
            &nested_cabal,
        ),
        ("no title", "dx-update/bad", &json!({"merge": true}), &pins),
        ("other branch", "main", &titled, &pins),
        ("nested branch", "dx-update/bad/er", &titled, &pins),
        ("locks change pins", LOCKS, &titled, &pins),
        ("locks change tools/ci", LOCKS, &titled, &protected_lock),
    ];
    for (name, branch, record, edit) in cases {
        let github = GitHub::new("refused");
        let main = github.at_origin(&["rev-parse", "main"]);
        github.hand_over(branch, record, edit);
        github.hand_over_pins(UPDATE, "new\n");
        let published = github.publish();
        assert_eq!(published.checked.status.code(), Some(1), "{name}");
        let said = text(&published.checked);
        assert!(!said.contains(DOES_NOT_APPLY), "{name}: {said}");
        assert!(
            said.starts_with("::error title=Update refused::"),
            "{name}: {said}"
        );
        assert_eq!(published.numbers(), [1], "{name}");
        assert_eq!(github.branches(), [UPDATE, "main"], "{name}");
        assert_eq!(github.at_origin(&["rev-parse", "main"]), main, "{name}");
    }
}

#[test]
fn a_patch_that_does_not_apply_is_refused() {
    let github = GitHub::new("stale-patch");
    github.hand_over_pins(UPDATE, "new\n");
    let patch = github.updates().join(UPDATE).join("changes.patch");
    let stale = dx_testing::read(&patch).replace("-old", "-other");
    fs::write(&patch, stale).expect("write the patch");
    let published = github.publish();
    assert_eq!(published.checked.status.code(), Some(1));
    assert!(text(&published.checked).contains(DOES_NOT_APPLY));
    assert_eq!(github.branches(), ["main"]);
}

#[test]
fn an_update_cut_before_its_record_is_not_published() {
    let github = GitHub::new("cut-update");
    github.hand_over_pins(UPDATE, "new\n");
    fs::remove_file(github.updates().join(UPDATE).join("update.json")).expect("cut the update");
    let published = github.publish();
    dx_testing::assert_success(&published.checked);
    assert_eq!(published.numbers(), Vec::<u64>::new());
    assert_eq!(github.branches(), ["main"]);
}

#[test]
fn an_update_of_the_ci_files_is_left_to_a_person() {
    for file in [".github/workflows/ci.yml", "tools/ci/check.sh"] {
        let github = GitHub::new("needs-person");
        github.hand_over(UPDATE, &mergeable("actions"), &|root| {
            dx_test_scratch::write_file(root, file, "new\n");
        });
        let published = github.publish();
        dx_testing::assert_success(&published.checked);
        let said = text(&published.checked);
        assert!(
            said.starts_with("::warning title=Update needs a person::"),
            "{said}"
        );
        assert!(
            said.trim_end()
                .ends_with("dx update --pr --allow-major tool"),
            "{said}"
        );
        assert_eq!(published.numbers(), Vec::<u64>::new());
        assert_eq!(github.branches(), ["main"]);
    }
}

#[test]
fn a_run_without_updates_publishes_nothing() {
    let github = GitHub::new("no-updates");
    let published = github.publish();
    dx_testing::assert_success(&published.checked);
    assert_eq!(published.numbers(), Vec::<u64>::new());
    assert_eq!(github.branches(), ["main"]);
}

#[test]
fn an_update_may_change_the_files_of_every_dependency_set() {
    let module = dx_testing::read(&dx_testing::env_file("DX_ROOT_MODULE"));
    let github = GitHub::new("allowed-files");
    let workspace = github.harness.work().join("workspace");
    dx_test_scratch::write_file(&workspace, "MODULE.bazel", &module);
    let registry = dx_adopt::dependency_sets::load(&workspace)
        .expect("the root module parses")
        .expect("the root module has dependency sets");
    let protected = |file: &str| file.starts_with(".github/") || file.starts_with("tools/ci/");
    github.hand_over(UPDATE, &mergeable("sets"), &|root| {
        for set in &registry.sets {
            for file in set.manifests.iter().chain(&set.locks) {
                if !protected(file) {
                    dx_test_scratch::write_file(root, file, "new\n");
                }
            }
        }
    });
    let published = github.publish();
    assert_eq!(text(&published.checked), "");
    assert_eq!(published.numbers(), [1]);
}

#[test]
fn an_update_may_change_the_cabal_file_of_a_set() {
    let github = GitHub::new("cabal-file");
    github.hand_over(UPDATE, &mergeable("weeder"), &|root| {
        dx_test_scratch::write_file(
            root,
            "haskell/private/tools/weeder/weeder_tool.cabal",
            "new\n",
        );
    });
    let published = github.publish();
    assert_eq!(text(&published.checked), "");
    assert_eq!(published.numbers(), [1]);
}

#[test]
fn changed_locks_are_published_and_current_locks_close_the_pull_request() {
    let github = GitHub::new("locks");
    let clone = github.clone_dir();
    for file in ["MODULE.bazel.lock", "defs.bzl"] {
        dx_test_scratch::write_file(&clone, file, "new\n");
    }
    let export = || {
        let (output, _) = github.step(&clone, "DX_EXPORT_LOCKS_SH", &[]);
        dx_testing::assert_success(&output);
        drop(github.git(&["reset", "--quiet", "--hard"]));
        github.publish().numbers()
    };
    assert_eq!(export(), [1]);
    assert_eq!(github.file_at(LOCKS, "MODULE.bazel.lock"), "new");
    assert_eq!(github.file_at(LOCKS, "defs.bzl"), "old");
    assert_eq!(export(), Vec::<u64>::new());
    assert_eq!(github.pull(1)["state"], "CLOSED");
}

#[test]
fn the_checked_commit_holds_main_and_is_merged_while_main_stays() {
    let (github, pushed) = GitHub::opened("merged");
    github.push_file("main", "defs.bzl", "moved\n");
    let (started, round) = github.start_round(&pushed);
    dx_testing::assert_success(&started);
    assert_eq!(round.main, github.at_origin(&["rev-parse", "main"]));
    assert_eq!(github.file_at(&round.sha, "defs.bzl"), "moved");
    assert_eq!(github.file_at(&round.sha, "pins.json"), "new");
    let (finished, moved) = github.finish_round(&round, "success", "false");
    dx_testing::assert_success(&finished);
    assert_eq!(moved, "");
    assert_eq!(github.pull(1)["state"], "MERGED");
    assert_eq!(
        github.at_origin(&["rev-parse", "main^{tree}"]),
        github.at_origin(&["rev-parse", &format!("{}^{{tree}}", round.sha)])
    );
}

#[test]
fn an_unchanged_update_is_handed_over_with_the_commit_of_its_branch() {
    let (github, pushed) = GitHub::opened("same-commit");
    github.hand_over_pins(UPDATE, "new\n");
    let again = github.publish();
    assert_eq!(again.numbers(), [1]);
    assert_eq!(again.merges[0].sha, pushed);
    let (_, round) = github.start_round(&pushed);
    assert_eq!(round.sha, pushed);
}

#[test]
fn main_may_change_other_files_during_the_check() {
    let (github, pushed) = GitHub::opened("other-files");
    let (_, round) = github.start_round(&pushed);
    github.push_file("main", "defs.bzl", "moved\n");
    let (output, moved) = github.finish_round(&round, "success", "false");
    dx_testing::assert_success(&output);
    assert_eq!(moved, "");
    assert_eq!(github.pull(1)["state"], "MERGED");
    assert_eq!(github.file_at("main", "defs.bzl"), "moved");
    assert_eq!(github.file_at("main", "pins.json"), "new");
}

#[test]
fn a_main_that_changed_a_file_of_the_update_starts_another_round() {
    let (github, pushed) = GitHub::opened("same-file");
    let (_, first) = github.start_round(&pushed);
    github.push_file("main", "pins.json", "new\n");
    let (output, moved) = github.finish_round(&first, "success", "false");
    dx_testing::assert_success(&output);
    assert_eq!(moved, "true");
    assert_eq!(github.pull(1)["state"], "OPEN");
    assert_eq!(github.pull(1)["comments"], json!([]));
    let (_, second) = github.start_round(&first.sha);
    assert_ne!(second.sha, first.sha);
    let (stopped, again) = github.finish_round(&first, "success", "true");
    assert_eq!(stopped.status.code(), Some(1));
    assert_eq!(again, "");
    let comment = github.comment(1);
    assert!(
        comment.contains(&first.main) && comment.ends_with(RUN_URL),
        "{comment}"
    );
}

#[test]
fn a_commit_without_passed_checks_is_not_merged() {
    for result in ["failure", "cancelled", "skipped", ""] {
        let (github, pushed) = GitHub::opened("unchecked");
        let (_, round) = github.start_round(&pushed);
        let (output, moved) = github.finish_round(&round, result, "false");
        assert_eq!(output.status.code(), Some(1), "{result}");
        assert_eq!(moved, "", "{result}");
        assert!(github.comment(1).contains(&round.sha), "{result}");
        assert_eq!(github.file_at("main", "pins.json"), "old", "{result}");
    }
}

#[test]
fn a_push_before_a_round_starts_no_check() {
    let (github, pushed) = GitHub::opened("push-before");
    github.push_file(UPDATE, "tools/ci/check.sh", "exit 0\n");
    let (output, round) = github.start_round(&pushed);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(round.sha, "");
    assert!(github.comment(1).contains(&pushed));
}

#[test]
fn a_push_while_main_is_merged_into_the_update_starts_no_check() {
    let (github, pushed) = GitHub::opened("push-while-starting");
    github.push_file("main", "defs.bzl", "moved\n");
    github.push_file_before("merges", UPDATE, "tools/ci/check.sh", "exit 0\n");
    let (output, round) = github.start_round(&pushed);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(round.sha, "");
    assert!(github.comment(1).contains(&pushed));
}

#[test]
fn a_push_during_the_check_or_right_before_the_merge_is_not_merged() {
    for late in [false, true] {
        let (github, pushed) = GitHub::opened("push-after");
        let (_, round) = github.start_round(&pushed);
        if late {
            github.push_file_before("merge", UPDATE, "tools/ci/check.sh", "exit 0\n");
        } else {
            github.push_file(UPDATE, "tools/ci/check.sh", "exit 0\n");
        }
        let (output, moved) = github.finish_round(&round, "success", "false");
        assert_eq!(output.status.code(), Some(1), "late: {late}");
        assert_eq!(moved, "", "late: {late}");
        assert!(github.comment(1).contains(&round.sha), "late: {late}");
        assert_eq!(github.file_at("main", "tools/ci/check.sh"), "old");
        assert_eq!(github.file_at("main", "pins.json"), "old");
    }
}

#[test]
fn a_checked_commit_that_changes_other_files_than_an_update_is_not_merged() {
    for file in ["tools/ci/check.sh", "defs.bzl"] {
        let (github, _) = GitHub::opened("other-paths");
        github.push_file(UPDATE, file, "exit 0\n");
        let round = Round {
            main: github.at_origin(&["rev-parse", "main"]),
            sha: github.at_origin(&["rev-parse", UPDATE]),
        };
        let (output, _) = github.finish_round(&round, "success", "false");
        assert_eq!(output.status.code(), Some(1), "{file}");
        assert!(github.comment(1).contains(file), "{file}");
        assert_eq!(github.file_at("main", file), "old");
    }
}

#[test]
fn a_conflict_with_main_leaves_a_comment_and_starts_no_check() {
    let (github, pushed) = GitHub::opened("conflict");
    github.push_file("main", "pins.json", "other\n");
    let (output, round) = github.start_round(&pushed);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(round.sha, "");
    assert!(github.comment(1).contains("Merge conflict"));
}

#[test]
fn a_closed_pull_request_starts_no_check() {
    let (github, pushed) = GitHub::opened("closed");
    let mut pull = github.pull(1);
    pull["state"] = json!("CLOSED");
    dx_test_scratch::write_file(github.harness.work(), "github/1.json", &pull.to_string());
    let (output, round) = github.start_round(&pushed);
    dx_testing::assert_success(&output);
    assert_eq!(round.sha, "");
}

#[test]
fn a_missing_token_names_the_secrets_or_the_permissions_to_fix() {
    let harness = Harness::new("no-token", "");
    for (has_secrets, wanted) in [
        ("false", ["DX_UPDATE_APP_ID", "DX_UPDATE_APP_PRIVATE_KEY"]),
        (
            "true",
            ["Contents: read and write", "Pull requests: read and write"],
        ),
    ] {
        let output = harness.output("DX_APP_TOKEN_MISSING_SH", &[("HAS_SECRETS", has_secrets)]);
        assert_eq!(output.status.code(), Some(1));
        let said = text(&output);
        assert!(said.starts_with("::error title="), "{said}");
        assert!(wanted.iter().all(|name| said.contains(name)), "{said}");
    }
}
