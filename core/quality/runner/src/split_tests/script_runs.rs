use super::shard::{Out, Shard, commands, env_value, exit, wrote};
use super::tool_case::arguments;
use quality_commands::commands::LAUNCHER_BATCH_BUDGET;
use quality_exec::schema::{FILES, Runfiles};
use serde_json::json;

const LINT: Shard = Shard {
    capability: "lint",
    class: "",
    config: None,
    files: &[],
    id: "",
    tool_files: &[],
};

const RUFF: Shard = Shard {
    class: "python",
    files: &[("services/api/a.py", "import os\n")],
    id: "ruff",
    ..LINT
};

const BIOME: Shard = Shard {
    class: "javascript",
    files: &[("src/a.js", "let a = 1;\n")],
    id: "biome",
    ..LINT
};

const ESLINT: Shard = Shard {
    class: "javascript",
    config: Some(("eslint.config.mjs", "export default [];")),
    files: &[("src dir/my file.js", "const unusedVar = 1;\n")],
    id: "eslint",
    ..LINT
};

const TOMBI: Shard = Shard {
    class: "toml",
    config: Some(("cfg/tombi.toml", "")),
    files: &[("a.toml", "a = 1\nb = \n")],
    id: "tombi",
    ..LINT
};

const KEEP_SORTED: Shard = Shard {
    class: "text",
    files: &[(
        "notes.txt",
        concat!("# keep-", "sorted start\nc\nb\na\n# keep-", "sorted end\n"),
    )],
    id: "keep_sorted",
    ..LINT
};

#[test]
fn a_tool_that_finds_its_config_from_its_directory_runs_where_the_config_is() {
    for (shard, configs) in [
        (
            RUFF,
            [
                (Some("services/api/ruff.toml"), "services/api"),
                (Some("ruff.toml"), ""),
                (Some("_external/r/ruff.toml"), ""),
                (None, ""),
            ]
            .as_slice(),
        ),
        (
            BIOME,
            &[(Some("cfg/biome.json"), "cfg"), (Some("biome.json"), "")],
        ),
        (TOMBI, &[(Some("cfg/tombi.toml"), "cfg")]),
    ] {
        for &(config, wanted) in configs {
            for capability in ["lint", "format"] {
                let planned = Shard {
                    capability,
                    config: config.map(|rel| (rel, "{}")),
                    ..shard
                }
                .planned();
                for command in commands(&planned.plan) {
                    assert_eq!(command.cwd, wanted, "{} {capability} {config:?}", shard.id);
                }
            }
        }
    }
}

#[test]
fn ruff_and_eslint_find_a_root_config_and_the_nested_ones_themselves() {
    let both = ["lint", "format"].as_slice();
    for (shard, flag, capabilities, config, wanted) in [
        (RUFF, "--config", both, "ruff.toml", None),
        (RUFF, "--config", both, ".ruff.toml", None),
        (
            RUFF,
            "--config",
            both,
            "lint/ruff.toml",
            Some("${scratch}/lint/ruff.toml"),
        ),
        (
            RUFF,
            "--config",
            both,
            "_external/r/ruff.toml",
            Some("${scratch}/_external/r/ruff.toml"),
        ),
        (ESLINT, "-c", &["lint"], "eslint.config.mjs", None),
        (ESLINT, "-c", &["lint"], "eslint.config.js", None),
        (
            ESLINT,
            "-c",
            &["lint"],
            "lint/eslint.config.mjs",
            Some("${scratch}/lint/eslint.config.mjs"),
        ),
        (
            ESLINT,
            "-c",
            &["lint"],
            "own.mjs",
            Some("${scratch}/own.mjs"),
        ),
    ] {
        for &capability in capabilities {
            let planned = Shard {
                capability,
                config: Some((config, "")),
                ..shard
            }
            .planned();
            for command in commands(&planned.plan) {
                let argv = arguments(command);
                let passed = argv
                    .iter()
                    .position(|arg| *arg == flag)
                    .map(|at| argv[at + 1].as_str());
                assert_eq!(passed, wanted, "{capability} {config}");
                assert!(argv.iter().all(|arg| *arg != "--isolated"), "{argv:?}");
            }
        }
    }
}

#[test]
fn a_finding_starts_at_the_byte_of_its_line_and_column() {
    let cases: [(Shard, Out<'_>, u64); 2] = [
        (
            KEEP_SORTED,
            exit(
                1,
                r#"[{"path":"${scratch_json}/notes.txt","lines":{"start":2,"end":4},"message":"These lines are out of order."}]"#,
                "",
            ),
            20,
        ),
        (
            TOMBI,
            wrote(
                1,
                r#"[{"path":"${scratch_json}/a.toml","level":"error","code":"syntax/expected-value","message":"expected value","range":{"start":{"line":2,"column":4},"end":{"line":2,"column":5}}}]"#,
            ),
            9,
        ),
    ];
    for (shard, out, wanted) in cases {
        let result = shard.planned().checked(&[out]).unwrap();
        let starts: Vec<Option<u64>> = result
            .initial_diagnostics
            .iter()
            .map(|found| found.start_byte)
            .collect();
        assert_eq!(starts, [Some(wanted)], "{}", shard.id);
    }
}

#[test]
fn eslint_launches_the_declared_program_with_the_declared_env() {
    let planned = ESLINT.planned_with(|_, doc| {
        doc["tools"]["eslint"]["env"] = json!([{"key": "JS_BINARY__NO_CD_BINDIR", "value": "1"}]);
    });
    for command in commands(&planned.plan) {
        assert_eq!(command.argv[0], "external/eslint/eslint");
        assert_eq!(arguments(command).last().unwrap(), FILES);
        assert_eq!(
            env_value(command, "JS_BINARY__NO_CD_BINDIR").as_deref(),
            Some("1")
        );
    }
    assert_eq!(planned.plan.stages[0].files, ["src dir/my file.js"]);
    let error = ESLINT.refused_with(|_, doc| doc["tools"]["eslint"]["binary"] = json!(""));
    assert!(error.contains("empty exec path"), "{error}");
}

#[test]
fn a_batch_launcher_gets_smaller_batches_than_a_program() {
    let budgets = |binary: &str| {
        let planned = RUFF.planned_with(|_, doc| doc["tools"]["ruff"]["binary"] = json!(binary));
        let stage = &planned.plan.stages[0];
        [
            stage.check_budget.unwrap(),
            stage.fix.as_ref().unwrap().batch_budget,
        ]
    };
    let launcher = u64::try_from(LAUNCHER_BATCH_BUDGET).unwrap();
    assert_eq!(budgets("external/ruff/ruff.bat"), [launcher, launcher]);
    assert!(
        budgets("external/ruff/ruff")
            .iter()
            .all(|&budget| budget > launcher)
    );
}

#[test]
fn a_command_says_how_its_program_and_its_temp_directory_are_found() {
    let own = (Runfiles::Own, false, false);
    let beside = (Runfiles::OwnIfPresent, false, false);
    for (id, capability, config, wanted) in [
        ("ansible_lint", "lint", None, own),
        ("cfn_lint", "lint", None, own),
        ("cmakelint", "lint", None, own),
        (
            "docstrfmt",
            "format",
            Some("pyproject.toml"),
            (Runfiles::Own, false, true),
        ),
        ("mbake", "format", Some(".bake.toml"), own),
        ("sqlfluff", "lint", Some(".sqlfluff"), own),
        ("eslint", "lint", Some("eslint.config.mjs"), beside),
        ("graphql_eslint", "lint", Some("graphql.json"), beside),
        ("redocly", "lint", Some("redocly.yaml"), beside),
        ("stylelint", "lint", Some("stylelint.json"), beside),
        (
            "psscriptanalyzer",
            "lint",
            None,
            (Runfiles::None, true, false),
        ),
        ("terraform", "format", None, (Runfiles::None, false, true)),
        (
            "tflint",
            "lint",
            Some(".tflint.hcl"),
            (Runfiles::None, false, true),
        ),
    ] {
        let planned = Shard {
            capability,
            class: "any",
            config: config.map(|rel| (rel, "")),
            files: &[("src/a.any", "x\n")],
            id,
            ..LINT
        }
        .planned();
        for command in commands(&planned.plan) {
            assert_eq!(
                (command.runfiles, command.resolve_program, command.short_tmp),
                wanted,
                "{id}"
            );
        }
    }
}
