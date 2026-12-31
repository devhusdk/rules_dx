#[cfg(test)]
mod tests {
    use dx_test_scratch::TempDir;
    use dx_testing::serve::ToolServer;
    use dx_testing::{command_for, env_rlocation, run_command, write};
    use std::path::Path;
    use std::process::Command;

    const PLAIN: &str = "AllCops:\n  NewCops: enable\n";
    const PERFORMANCE: &str = "plugins:\n  - rubocop-performance\nAllCops:\n  NewCops: enable\n";
    const SORBET: &str = "plugins:\n  - rubocop-sorbet\nAllCops:\n  NewCops: enable\n";
    const SOURCES: [(&str, &str); 3] = [
        (
            "detect.rb",
            "# frozen_string_literal: true\n\nx = [1, 2].select { |a| a > 1 }.first\nputs x\n",
        ),
        ("clean.rb", "# frozen_string_literal: true\n\nputs 1\n"),
        ("quotes.rb", "# frozen_string_literal: true\n\nputs \"1\"\n"),
    ];

    const NAMED: [(&str, &str); 4] = [
        (
            "minitest.yml",
            "Minitest/AssertEqual:\n  Enabled: false\nAllCops:\n  NewCops: enable\n",
        ),
        (
            "inherited.yml",
            "inherit_from: parent.yml\nAllCops:\n  NewCops: enable\n",
        ),
        ("parent.yml", "Performance/Detect:\n  Enabled: true\n"),
        (
            "declared.yml",
            "plugins:\n  - rubocop-performance\nPerformance/Detect:\n  Enabled: true\n",
        ),
    ];

    fn workspace() -> TempDir {
        let root = TempDir::new().expect("scratch");
        for (file, text) in SOURCES
            .into_iter()
            .chain([
                ("plain.yml", PLAIN),
                ("performance.yml", PERFORMANCE),
                ("sorbet.yml", SORBET),
            ])
            .chain(NAMED)
        {
            write(&root.path().join(file), text);
        }
        root
    }

    fn arguments<'a>(config: &'a str, source: &'a str) -> [&'a str; 7] {
        [
            "--cache", "false", "--format", "json", "--config", config, source,
        ]
    }

    fn rubocop(root: &Path) -> Command {
        let mut command = command_for(&env_rlocation("SERVER"), &[]).expect("rubocop command");
        let _command = command.current_dir(root).env_remove("COVERAGE");
        command
    }

    fn fresh(root: &Path, argv: &[&str]) -> (i32, String, String) {
        let run = run_command(rubocop(root).args(argv)).expect("run rubocop");
        (
            run.status.code().expect("exit code"),
            run.stdout,
            run.stderr,
        )
    }

    fn outcome(
        server: &mut ToolServer,
        root: &Path,
        argv: &[&str],
    ) -> Option<(i32, String, String)> {
        server
            .ask(root, argv)
            .map(|answer| (answer.code, answer.stdout, answer.stderr))
    }

    #[test]
    fn one_server_answers_as_fresh_runs_do() {
        let root = workspace();
        for config in ["plain.yml", "performance.yml", "sorbet.yml"] {
            let mut server = ToolServer::start(&mut rubocop(root.path()));
            for (source, _) in SOURCES {
                let argv = arguments(config, source);
                assert_eq!(
                    outcome(&mut server, root.path(), &argv),
                    Some(fresh(root.path(), &argv)),
                    "{argv:?}"
                );
            }
        }
    }

    #[test]
    fn a_config_that_names_a_bundled_plugin_cop_loads_the_plugin() {
        let root = workspace();
        for (config, detects) in [
            ("minitest.yml", false),
            ("inherited.yml", true),
            ("declared.yml", true),
            ("plain.yml", false),
        ] {
            let (code, stdout, _stderr) = fresh(root.path(), &arguments(config, "detect.rb"));
            assert!(code == 0 || code == 1, "{config}: {code} {stdout}");
            assert_eq!(
                stdout.contains("Performance/Detect"),
                detects,
                "{config}: {stdout}"
            );
        }
    }

    #[test]
    fn a_server_leaves_a_config_with_other_plugins_to_a_fresh_run() {
        let root = workspace();
        for [first, second] in [
            ["plain.yml", "performance.yml"],
            ["performance.yml", "plain.yml"],
        ] {
            let mut server = ToolServer::start(&mut rubocop(root.path()));
            assert!(
                server
                    .ask(root.path(), &arguments(first, "detect.rb"))
                    .is_some()
            );
            assert_eq!(
                outcome(&mut server, root.path(), &arguments(second, "detect.rb")),
                None,
                "{first} then {second}"
            );
        }
    }
}
