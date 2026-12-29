use dx_exec_core::common::git_output;
use dx_exec_core::failure::Failure;
use dx_module_bazel::IgnoredDirs;
use dx_path::bazel_package;
use dx_plan::resolve::{QueryRunner, ResolveError, RuleGraph};
use dx_process_core::capture;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Candidate {
    pub(super) dirty: bool,
    pub(super) sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Unavailable {
    Failed(String),
    NotGit,
}

fn inside_work_tree(workspace: &Path, runner: &dyn QueryRunner) -> Result<bool, Unavailable> {
    let answer = git_output(
        runner,
        workspace,
        "rev-parse --is-inside-work-tree",
        &["rev-parse", "--is-inside-work-tree"],
    );
    match answer {
        Ok(out) => Ok(out.trim_ascii() == b"true"),
        Err(_) if capture::no_repository(workspace) => Ok(false),
        Err(error) => Err(Unavailable::Failed(error.message().to_owned())),
    }
}

pub(super) fn candidate(workspace: &Path, runner: &dyn QueryRunner) -> Option<Candidate> {
    if !inside_work_tree(workspace, runner).is_ok_and(|inside| inside) {
        return None;
    }
    let sha = git_output(
        runner,
        workspace,
        "rev-parse HEAD",
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
    )
    .ok()?;
    let sha_text = String::from_utf8_lossy(&sha).trim().to_owned();
    if sha_text.is_empty() {
        return None;
    }
    let status = git_output(
        runner,
        workspace,
        "status",
        &["status", "--porcelain", "--untracked-files=no"],
    )
    .ok()?;
    Some(Candidate {
        dirty: !status.iter().all(u8::is_ascii_whitespace),
        sha: sha_text,
    })
}

fn has_package(workspace: &Path, file: &str, cache: &mut HashMap<String, bool>) -> bool {
    let mut dir = file.rsplit_once('/').map_or("", |(dir, _)| dir);
    let mut walked: Vec<&str> = Vec::new();
    let found = loop {
        if let Some(known) = cache.get(dir) {
            break *known;
        }
        walked.push(dir);
        if bazel_package::is_package_dir(&workspace.join(dir)) {
            break true;
        }
        if dir.is_empty() {
            break false;
        }
        dir = dir.rsplit_once('/').map_or("", |(parent, _)| parent);
    };
    for seen in walked {
        let _unused = cache.insert(seen.to_owned(), found);
    }
    found
}

fn graph_failed(error: &ResolveError) -> Unavailable {
    let excerpt = Failure::resolve(error).excerpt;
    let cause = excerpt.map_or_else(String::new, |excerpt| {
        format!(": {}", excerpt.text.trim_end())
    });
    Unavailable::Failed(format!("rule graph query failed: {error}{cause}"))
}

pub(super) fn tracked_orphans(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, Unavailable> {
    if !inside_work_tree(workspace, runner)? {
        return Err(Unavailable::NotGit);
    }
    let listed = git_output(
        runner,
        workspace,
        "ls-files",
        &["ls-files", "-z", "--cached"],
    )
    .map_err(|error| Unavailable::Failed(error.message().to_owned()))?;
    let tracked: Vec<String> = listed
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect();
    let ignored =
        IgnoredDirs::read(workspace).map_err(|error| Unavailable::Failed(error.to_string()))?;
    let mut cache = HashMap::new();
    let candidates: Vec<String> = dx_lcov::orphan_candidates(&tracked)
        .into_iter()
        .filter(|path| !ignored.ignores_file(path) && has_package(workspace, path, &mut cache))
        .collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let graph = RuleGraph::load_main(workspace, runner, startup_options)
        .and_then(RuleGraph::require_complete)
        .map_err(|error| graph_failed(&error))?;
    let used = graph.main_repo_input_paths();
    let mut orphans = Vec::new();
    for path in candidates.into_iter().filter(|path| !used.contains(path)) {
        let translation = dx_families::is_qt_translation_file(&workspace.join(&path))
            .map_err(|error| Unavailable::Failed(format!("cannot read {path}: {error}")))?;
        if translation != Some(true) {
            orphans.push(path);
        }
    }
    Ok(orphans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::VecDeque;
    use core::cell::RefCell;
    use dx_plan::args::BuildMode;
    use dx_plan::resolve::{QueryResult, with_analysis_query};
    use dx_testing::cli;
    use dx_testing::cli::strings;
    use std::fs;
    use std::io;

    #[derive(Default)]
    struct Script(RefCell<VecDeque<QueryResult>>);

    impl Script {
        fn push(&self, code: i32, stdout: &str, stderr: &str) {
            self.0.borrow_mut().push_back(QueryResult {
                code: Some(code),
                stdout: stdout.as_bytes().to_vec(),
                stderr: stderr.as_bytes().to_vec(),
            });
        }

        fn script_checkout_git(&self, code: i32, stdout: &str) {
            self.push(code, stdout, "");
        }

        fn script_failure(&self, code: i32, stderr: &str) {
            self.push(code, "", stderr);
        }

        fn script_graph(&self, rules: &[String]) {
            self.push(0, &cli::graph_stdout(rules), "");
        }
    }

    impl QueryRunner for Script {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.0
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| io::Error::other("unscripted query"))
        }
    }

    fn script() -> Script {
        Script::default()
    }

    fn workspace(files: &[&str], ignore: &str) -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-exec-test-reports-");
        for file in files {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, "").expect("write");
        }
        if !ignore.is_empty() {
            fs::write(
                dir.path().join("REPO.bazel"),
                format!("ignore_directories([\"{ignore}\"])\n"),
            )
            .expect("ignore");
        }
        dir
    }

    fn run(
        dir: &dx_test_scratch::TempDir,
        tracked: &str,
        rules: &[String],
    ) -> Result<Vec<String>, Unavailable> {
        let query = script();
        query.script_checkout_git(0, "true\n");
        query.script_checkout_git(0, tracked);
        query.script_graph(rules);
        tracked_orphans(dir.path(), &query, &[])
    }

    #[test]
    fn candidate_reads_head_and_dirty() {
        let query = script();
        query.script_checkout_git(0, "true\n");
        query.script_checkout_git(0, "abc123\n");
        query.script_checkout_git(0, " M a.rs\n");
        let got = candidate(Path::new("/w"), &query).expect("candidate");
        assert_eq!((got.sha.as_str(), got.dirty), ("abc123", true));
        let clean = script();
        clean.script_checkout_git(0, "true\n");
        clean.script_checkout_git(0, "abc123\n");
        clean.script_checkout_git(0, "");
        assert!(!candidate(Path::new("/w"), &clean).expect("candidate").dirty);
    }

    #[test]
    fn candidate_is_none_outside_git() {
        let query = script();
        query.script_checkout_git(128, "");
        assert_eq!(candidate(Path::new("/w"), &query), None);
    }

    #[test]
    fn not_a_work_tree_is_unavailable() {
        let test = "coverage_candidate::tests::not_a_work_tree_is_unavailable";
        dx_testing::outside_git(test, || {
            let dir = workspace(&["BUILD.bazel"], "");
            let query = script();
            query.script_checkout_git(128, "");
            assert_eq!(
                tracked_orphans(dir.path(), &query, &[]),
                Err(Unavailable::NotGit)
            );
        });
    }

    #[test]
    fn a_repository_git_refuses_to_read_is_an_error_with_git_s_message() {
        let dir = workspace(&["BUILD.bazel", ".git/HEAD"], "");
        let query = script();
        query.script_failure(128, "fatal: detected dubious ownership in repository\n");
        let found = tracked_orphans(dir.path(), &query, &[]);
        assert!(
            matches!(&found, Err(Unavailable::Failed(message)) if message.contains("dubious ownership")),
            "{found:?}"
        );
    }

    #[test]
    fn git_failure_is_an_error() {
        let dir = workspace(&["BUILD.bazel"], "");
        let query = script();
        query.script_checkout_git(0, "true\n");
        query.script_checkout_git(1, "");
        assert!(matches!(
            tracked_orphans(dir.path(), &query, &[]),
            Err(Unavailable::Failed(message)) if message.contains("ls-files")
        ));
    }

    #[test]
    fn query_failure_is_an_error() {
        let dir = workspace(&["BUILD.bazel", "a.rs"], "");
        let query = script();
        query.script_checkout_git(0, "true\n");
        query.script_checkout_git(0, "a.rs\0");
        query.script_failure(3, "ERROR: partial\n");
        assert!(matches!(
            tracked_orphans(dir.path(), &query, &[]),
            Err(Unavailable::Failed(message)) if message.contains("rule graph")
        ));
    }

    struct RemoteRepos {
        broken: bool,
    }

    impl QueryRunner for RemoteRepos {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            let has = |wanted: &str| argv.iter().any(|arg| arg == wanted);
            let answer = |code: i32, stdout: String, stderr: String| {
                Ok(QueryResult {
                    code: Some(code),
                    stdout: stdout.into_bytes(),
                    stderr: stderr.into_bytes(),
                })
            };
            if has("rev-parse") {
                return answer(0i32, "true\n".to_owned(), String::new());
            }
            if has("ls-files") {
                return answer(0i32, "p/a.rs\0q/b.rs\0".to_owned(), String::new());
            }
            if !has("query") {
                return answer(1i32, String::new(), String::new());
            }
            let loaded = cli::graph_rule("//p:a", &["//p:a.rs"], &[]);
            if self.broken || has("--repository_disable_download") {
                let stderr = "ERROR: no such package '@@x+//d': download is disabled.\n";
                return answer(3i32, cli::graph_stdout(&[loaded]), stderr.to_owned());
            }
            let other = cli::graph_rule("//q:b", &["//q:b.rs"], &[]);
            answer(0i32, cli::graph_stdout(&[loaded, other]), String::new())
        }
    }

    #[test]
    fn sources_of_a_package_that_loads_from_an_unfetched_repo_are_never_orphans() {
        let dir = workspace(&["p/BUILD.bazel", "p/a.rs", "q/BUILD.bazel", "q/b.rs"], "");
        for broken in [false, true] {
            let bazel = RemoteRepos { broken };
            let found = with_analysis_query(&bazel, &[], BuildMode::Dev, |query| {
                tracked_orphans(dir.path(), query, &[])
            });
            if broken {
                assert!(
                    matches!(&found, Err(Unavailable::Failed(message)) if message.contains("@@x+//d")),
                    "{found:?}"
                );
            } else {
                assert_eq!(found, Ok(Vec::new()));
            }
        }
    }

    #[test]
    fn used_files_are_not_orphans_and_one_real_orphan_is_listed() {
        let dir = workspace(
            &[
                "BUILD.bazel",
                "p/BUILD.bazel",
                "p/used.rs",
                "p/data.go",
                "p/arm.rs",
                "p/manual.rs",
                "p/orphan.rs",
            ],
            "",
        );
        let tracked = "p/used.rs\0p/data.go\0p/arm.rs\0p/manual.rs\0p/orphan.rs\0p/BUILD.bazel\0";
        let rules = [
            cli::graph_rule("//p:lib", &["//p:used.rs", "//p:arm.rs"], &[]),
            cli::graph_rule("//p:t", &["//p:data.go"], &[]),
            cli::graph_rule("//p:m", &["//p:manual.rs"], &["manual"]),
        ];
        assert_eq!(run(&dir, tracked, &rules), Ok(strings(&["p/orphan.rs"])));
    }

    #[test]
    fn a_qt_translation_is_not_an_orphan() {
        let dir = workspace(&["p/BUILD.bazel", "p/app.ts", "p/de.ts"], "");
        fs::write(dir.path().join("p/de.ts"), "<!DOCTYPE TS>\n<TS/>\n").expect("write");
        let rules = [cli::graph_rule("//p:lib", &[], &[])];
        assert_eq!(
            run(&dir, "p/app.ts\0p/de.ts\0", &rules),
            Ok(strings(&["p/app.ts"]))
        );
    }

    #[test]
    fn ignored_dx_and_unpackaged_files_are_skipped() {
        let dir = workspace(
            &["p/BUILD.bazel", "p/a.rs", "vendor/x.rs", "loose/y.rs"],
            "vendor",
        );
        let tracked = "vendor/x.rs\0.dx/s.rs\0loose/y.rs\0p/a.rs\0";
        let rules = [cli::graph_rule("//p:lib", &["//p:a.rs"], &[])];
        assert_eq!(run(&dir, tracked, &rules), Ok(Vec::new()));
    }
}
