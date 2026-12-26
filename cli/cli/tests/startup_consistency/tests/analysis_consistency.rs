extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use core::cell::RefCell;
    use std::io;
    use std::path::Path;

    use dx_plan::args::parser::OFFLINE_OPTION;
    use dx_plan::args::{BuildMode, Command, WorkflowVerb};
    use dx_plan::plan::{
        Selection, plan_build, plan_checks_with_tests, plan_docs, plan_generate,
        plan_managed_with_roots, plan_run_targets, plan_shared_build, plan_workflow,
    };
    use dx_plan::resolve::{
        QueryResult, QueryRunner, RepositoryOptionsQuery, ResolvedScope, RuleGraph, fetch_options,
        repository_options, run_label_query_file,
    };
    use dx_process::Scope;
    use dx_process::rc::{self, BazelRcPolicy};

    const USER: [&str; 8] = [
        "--lockfile_mode=error",
        "--config=ci",
        "--jobs=2",
        "--repo_env=DX_EXAMPLE=1",
        "--override_repository=foo=/src/foo",
        "--@rules_dx//config:clippy_output_diagnostics=true",
        "--test_tag_filters=-network",
        "--keep_going",
    ];

    #[derive(Default)]
    struct Recorder {
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl QueryRunner for Recorder {
        fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
            None
        }

        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.calls.borrow_mut().push(argv.to_vec());
            Ok(QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: Vec::new(),
            })
        }
    }

    fn user() -> Vec<String> {
        USER.iter().map(|arg| (*arg).to_owned()).collect()
    }

    fn startup() -> Vec<String> {
        vec!["--output_base=/ob".to_owned()]
    }

    fn resolved() -> ResolvedScope {
        ResolvedScope {
            excluded: Vec::new(),
            kept: Vec::new(),
            scope: Scope::Labels(vec!["//a:x".to_owned()]),
            targets: vec!["//a:x".to_owned()],
        }
    }

    fn analysis_set(argv: &[String]) -> BTreeSet<String> {
        let verb = argv
            .iter()
            .skip(1)
            .position(|arg| !arg.starts_with('-'))
            .map_or(argv.len(), |index| index.saturating_add(2));
        let options = argv.get(verb..).unwrap_or_default();
        let end = options
            .iter()
            .position(|arg| arg == "--")
            .unwrap_or(options.len());
        let quality_set = dx_path::state::quality_set_option("");
        repository_options(options.get(..end).unwrap_or_default())
            .into_iter()
            .filter(|option| !option.starts_with(&quality_set) && option != OFFLINE_OPTION)
            .collect()
    }

    fn query_phases() -> Vec<(&'static str, Vec<String>)> {
        let recorder = Recorder::default();
        let runner = RepositoryOptionsQuery::new(&recorder, &user());
        let workspace = Path::new("/w");
        let label_query = run_label_query_file("//a:x", "//a:x", workspace, &runner, &startup());
        drop(label_query);
        let graph = RuleGraph::load_packages(workspace, &runner, &startup(), &["//a:x".to_owned()]);
        drop(graph);
        let calls = recorder.calls.take();
        assert_eq!(calls.len(), 2, "{calls:?}");
        ["label query", "rule graph query"]
            .into_iter()
            .zip(calls)
            .collect()
    }

    #[test]
    fn every_query_phase_fetches_like_the_module_commands() {
        let expected = fetch_options(&user());
        assert!(expected.contains(&"--config=ci".to_owned()), "{expected:?}");
        for (phase, argv) in query_phases() {
            for option in &expected {
                assert!(argv.contains(option), "{phase} lacks {option}: {argv:?}");
            }
        }
    }

    #[test]
    fn every_phase_agrees_on_the_repository_options() {
        let options = user();
        let expected: BTreeSet<String> = repository_options(&options).into_iter().collect();
        assert_eq!(
            expected,
            [
                "--lockfile_mode=error",
                "--override_repository=foo=/src/foo",
                "--repo_env=DX_EXAMPLE=1",
            ]
            .map(str::to_owned)
            .into_iter()
            .collect()
        );
        let mut phases: Vec<(&str, Vec<String>)> = vec![
            (
                "generate",
                plan_generate(&resolved(), &options, true, &startup(), None)
                    .expect("generate")
                    .argv,
            ),
            (
                "quality",
                plan_build(
                    Command::Lint,
                    &resolved(),
                    &options,
                    "/tmp/bep.json",
                    &startup(),
                )
                .expect("quality")
                .argv,
            ),
            (
                "test",
                plan_workflow(
                    WorkflowVerb::Test,
                    &resolved(),
                    &options,
                    Some("/tmp/bep.json"),
                    None,
                    &startup(),
                )
                .expect("test")
                .argv,
            ),
        ];
        phases.extend(query_phases());
        for (phase, argv) in phases {
            assert_eq!(analysis_set(&argv), expected, "{phase}: {argv:?}");
        }
    }

    #[test]
    fn every_command_of_the_loop_builds_in_the_same_mode() {
        let rc = "build:dx_build_dev --copt=-g\n";
        rc::configure(BazelRcPolicy::from_env(
            &|_name| None,
            Path::new("/w"),
            &|path| (path == Path::new("/w/.bazelrc")).then(|| rc.to_owned()),
        ));
        let (scope, options, bep) = (resolved(), user(), "/tmp/bep.json");
        let workflow = |verb| {
            plan_workflow(
                verb,
                &scope,
                &options,
                Some(bep),
                Some(BuildMode::Dev),
                &startup(),
            )
        };
        let plans = [
            ("build", workflow(WorkflowVerb::Build)),
            ("test", workflow(WorkflowVerb::Test)),
            (
                "run",
                plan_run_targets(&scope.targets, &options, &[], BuildMode::Dev, &startup()),
            ),
            (
                "generate",
                plan_generate(&scope, &options, false, &startup(), None),
            ),
            (
                "lint",
                plan_build(Command::Lint, &scope, &options, bep, &startup()),
            ),
            (
                "check",
                plan_shared_build(
                    &[Command::Format, Command::Lint, Command::Typecheck],
                    &scope,
                    &options,
                    bep,
                    &startup(),
                    Selection::default(),
                ),
            ),
            (
                "check with tests",
                plan_checks_with_tests(
                    (
                        &[Command::Format, Command::Lint, Command::Typecheck],
                        Command::Test,
                    ),
                    &scope,
                    &options,
                    bep,
                    &startup(),
                    Selection::default(),
                ),
            ),
            (
                "check with coverage",
                plan_checks_with_tests(
                    (
                        &[Command::Format, Command::Lint, Command::Typecheck],
                        Command::Coverage,
                    ),
                    &scope,
                    &options,
                    bep,
                    &startup(),
                    Selection::default(),
                ),
            ),
            (
                "docs",
                plan_docs(&scope, &options, bep, &startup(), &BTreeSet::new()),
            ),
            (
                "sync",
                plan_managed_with_roots(Command::Sync, &scope.targets, &options, bep, &startup()),
            ),
        ];
        for (command, plan) in plans {
            let argv = plan.expect(command).argv;
            let modes: Vec<&String> = argv
                .iter()
                .filter(|arg| arg.starts_with("--config=dx_build_"))
                .collect();
            assert_eq!(modes, ["--config=dx_build_dev"], "{command}: {argv:?}");
        }
    }
}
