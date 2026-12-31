use super::config_tools::argv_pairs;
use super::explicit_cases::{REDOCLY, SQLFLUFF, TFLINT};
use super::fixtures::{scratch_path, slashed};
use super::shard::{
    CLEAN, Out, Planned, Shard, Texts, commands, env_value, exit, made_dirs, made_file, staged,
};
use super::tool_case::{arguments, found_in};
use quality_exec::schema::SCRATCH;
use quality_result::proto::Severity;
use serde_json::json;

const REDOCLY_UNSUPPORTED: &str = "validating api/openapi.yaml...\nSomething went wrong when processing api/openapi.yaml:\n\n  - Unsupported specification\n\n";

const TYPECHECK: Shard = Shard {
    capability: "typecheck",
    class: "",
    config: None,
    files: &[],
    id: "",
    tool_files: &[],
};

const SQL: &str = "select a,b from t\n";
const FORMAT_SQL: Shard = Shard {
    capability: "format",
    ..SQLFLUFF.shard
};
const NESTED_SQL: Shard = Shard {
    files: &[("sql/a.sql", SQL), ("sql/sub/b.sql", SQL)],
    tool_files: &[("sql/sub/.sqlfluff", "[sqlfluff]\ntemplater = placeholder\n")],
    ..SQLFLUFF.shard
};

const CUE_MODULE: &str = "module: \"x.com/app\"\nlanguage: version: \"v0.17.0\"\n";
const CUE: Shard = Shard {
    class: "cue",
    files: &[
        ("app/cue.mod/module.cue", CUE_MODULE),
        ("app/lib/g.cue", "package lib\n#T: l: #T\n"),
        ("app/main.cue", "package app\nname: 1\n"),
    ],
    id: "cue",
    ..TYPECHECK
};

const PROTO: &str = "syntax = \"proto3\";\n\npackage hello.v1;\n\nmessage Hello {\n}\n";
const BUF: Shard = Shard {
    class: "protobuf",
    files: &[("hello/v1/hello.proto", PROTO)],
    id: "buf",
    ..TYPECHECK
};

fn located(planned: &Planned, outs: &[Out<'_>]) -> Vec<(String, String)> {
    let result = planned.checked(outs).unwrap();
    found_in(&planned.plan.stages[0].tool, &result.initial_diagnostics)
        .into_iter()
        .map(|found| (found.0, found.3))
        .collect()
}

#[test]
fn sqlfluff_runs_once_for_each_dialect_of_the_tool_or_the_suffixes() {
    let shard = Shard {
        files: &[
            ("db/a.sql", SQL),
            ("db/b.postgresql.sql", SQL),
            ("db/c.transactsql.sql", SQL),
        ],
        ..SQLFLUFF.shard
    };
    let runs = |planned: &Planned| -> Vec<(Vec<String>, Vec<String>)> {
        let stage = &planned.plan.stages[0];
        stage
            .checks
            .iter()
            .map(|step| {
                (
                    argv_pairs(&step.command.argv, "--dialect"),
                    step.files.clone().unwrap(),
                )
            })
            .collect()
    };
    let mut by_suffix = runs(&shard.planned());
    by_suffix.sort();
    let run = |dialect: &str, files: &[&str]| {
        (
            vec![dialect.to_owned()],
            files.iter().map(|&file| file.to_owned()).collect(),
        )
    };
    assert_eq!(
        by_suffix,
        [
            run("ansi", &["db/a.sql"]),
            run("postgres", &["db/b.postgresql.sql"]),
            run("tsql", &["db/c.transactsql.sql"]),
        ]
    );
    let bound = shard.planned_with(|_, doc| {
        doc["tools"]["sqlfluff"]["dialect"] = json!("sparksql");
    });
    assert_eq!(
        runs(&bound),
        [run(
            "sparksql",
            &["db/a.sql", "db/b.postgresql.sql", "db/c.transactsql.sql"]
        )]
    );
    let configured = Shard {
        config: Some(("db/.sqlfluff", "[sqlfluff]\ndialect = duckdb\n")),
        files: &[
            ("db/a.sql", SQL),
            ("db/b.postgresql.sql", SQL),
            ("db/lake/c.sql", SQL),
        ],
        tool_files: &[("db/lake/.sqlfluff", "[sqlfluff]\ndialect = trino\n")],
        ..SQLFLUFF.shard
    };
    let mut by_config = runs(&configured.planned());
    by_config.sort();
    assert_eq!(
        by_config,
        [
            run("duckdb", &["db/a.sql"]),
            run("postgres", &["db/b.postgresql.sql"]),
            run("trino", &["db/lake/c.sql"]),
        ]
    );
}

#[test]
fn sqlfluff_format_checks_only_the_format_rules_and_rewrites_the_files() {
    let planned = FORMAT_SQL.planned();
    let rules = argv_pairs(&planned.check().argv, "--rules");
    assert_eq!(rules, [quality_commands::commands::SQLFLUFF_FORMAT_RULES]);
    let groups = &planned.fix().groups;
    assert_eq!(
        groups
            .iter()
            .map(|group| arguments(&group.command))
            .collect::<Vec<_>>(),
        [[
            "format",
            "--config",
            "${scratch}/sql/.sqlfluff",
            "--dialect",
            "ansi",
            "--ignore-local-config",
            "--disregard-sqlfluffignores",
            "--nocolor",
            "--disable-progress-bar",
            "--processes",
            "1",
            "--",
            "${files}",
        ]]
    );
    let fixed = planned
        .settled(
            &[SQLFLUFF.dirty],
            &[("db/a.sql", "select a, b from t\n")],
            &[SQLFLUFF.clean],
        )
        .unwrap();
    assert_eq!(fixed.initial_diagnostics.len(), 1);
    assert_eq!(fixed.terminal_diagnostics, []);
    assert_eq!(fixed.replacements[0].path, "db/a.sql");
}

#[test]
fn sqlfluff_has_no_plan_for_a_file_whose_inline_directive_loads_a_library() {
    const FILES: Texts = &[(
        "db/a.sql",
        "-- sqlfluff:templater:jinja:library_path:/some/dir\nselect a from t\n",
    )];
    for shard in [FORMAT_SQL, SQLFLUFF.shard] {
        let error = Shard {
            files: FILES,
            ..shard
        }
        .refused();
        assert!(
            error.contains("inline sqlfluff directive") && error.contains("(in db/a.sql)"),
            "{}: {error}",
            shard.capability
        );
    }
}

#[test]
fn sqlfluff_merges_a_nested_config_for_the_files_below_it() {
    for capability in ["format", "lint"] {
        let planned = Shard {
            capability,
            ..NESTED_SQL
        }
        .planned();
        let bound = "${scratch}/sql/.sqlfluff";
        let merged = "${scratch}/.dx-sqlfluff/1.sqlfluff";
        let stage = &planned.plan.stages[0];
        let configs: Vec<(String, Vec<String>)> = stage
            .checks
            .iter()
            .map(|step| {
                (
                    slashed(&argv_pairs(&step.command.argv, "--config").remove(0)),
                    step.files.clone().unwrap(),
                )
            })
            .collect();
        let wanted = [(bound, "sql/a.sql"), (merged, "sql/sub/b.sql")]
            .map(|(config, file)| (config.to_owned(), vec![file.to_owned()]));
        assert_eq!(configs, wanted, "{capability}");
        if let Some(fix) = &stage.fix {
            assert_eq!(
                fix.groups
                    .iter()
                    .map(|group| {
                        let config = argv_pairs(&group.command.argv, "--config").remove(0);
                        (slashed(&config), group.files.clone())
                    })
                    .collect::<Vec<_>>(),
                wanted
            );
        }
        let made = made_file(&stage.checks[1].command, merged);
        assert!(made.contains("placeholder"), "{made}");
    }
    let plain = Shard {
        tool_files: &[],
        ..NESTED_SQL
    }
    .planned();
    assert_eq!(plain.batches().len(), 1);
}

#[test]
fn sqlfluff_merges_the_config_of_a_folder_over_the_root_file_and_no_shipped_base() {
    let made = |root: &'static str| {
        let planned = Shard {
            config: Some((root, "[sqlfluff]\ndialect = duckdb\ntemplater = jinja\n")),
            files: &[("sql/sub/b.sql", SQL)],
            ..NESTED_SQL
        }
        .planned_with(|_, doc| {
            doc["stages"][0]["config"] = json!("sql/sub/.sqlfluff");
        });
        let merged = "${scratch}/.dx-sqlfluff/0.sqlfluff";
        made_file(planned.check(), merged).to_owned()
    };
    assert_eq!(
        made(".sqlfluff"),
        "[sqlfluff]\ndialect = duckdb\ntemplater = placeholder\n\n"
    );
    assert_eq!(made("base.cfg"), "[sqlfluff]\ntemplater = placeholder\n\n");
}

#[test]
fn cue_vets_each_package_from_the_module_root() {
    let planned = CUE.planned();
    assert_eq!(
        planned.steps(),
        [
            ["vet", "-c=false", "-E", ".:app"],
            ["vet", "-c=false", "-E", "./lib:lib"],
        ]
    );
    for command in commands(&planned.plan) {
        assert_eq!(command.cwd, "app");
        for (key, dir) in [("CUE_CACHE_DIR", "cache"), ("CUE_CONFIG_DIR", "config")] {
            let wanted = format!("{SCRATCH}/.dx-cue-state/{dir}");
            assert_eq!(env_value(command, key), Some(wanted));
        }
    }
    let unversioned = exit(
        1,
        "",
        "no language version declared in module.cue; run 'cue mod fix'\n",
    );
    for (outs, wanted) in [
        ([CLEAN, CLEAN], None),
        (
            [
                exit(
                    1,
                    "",
                    "name: conflicting values 1 and string:\n    ./main.cue:1:1\n",
                ),
                CLEAN,
            ],
            Some(("app/main.cue", "name: conflicting values 1 and string")),
        ),
        (
            [CLEAN, exit(1, "", "#T.l: structural cycle\n")],
            Some(("app/lib/g.cue", "#T.l: structural cycle")),
        ),
        (
            [unversioned, unversioned],
            Some((
                "app/cue.mod/module.cue",
                "no language version declared in module.cue; run 'cue mod fix'",
            )),
        ),
    ] {
        let found = located(&planned, &outs);
        let wanted: Vec<(String, String)> = wanted
            .iter()
            .map(|&(path, message)| (path.to_owned(), message.to_owned()))
            .collect();
        assert_eq!(found, wanted);
    }
}

#[test]
fn pkl_evaluates_each_module_in_its_own_run() {
    let planned = Shard {
        class: "pkl",
        files: &[("app/lib/dep.pkl", "y = 1\n"), ("app/main.pkl", "x = y\n")],
        id: "pkl",
        ..TYPECHECK
    }
    .planned();
    let modules: Vec<String> = planned
        .steps()
        .into_iter()
        .map(|mut args| args.pop().unwrap())
        .collect();
    assert_eq!(
        modules,
        ["${scratch}/app/lib/dep.pkl", "${scratch}/app/main.pkl"]
    );
    for command in commands(&planned.plan) {
        for key in ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
            assert_eq!(env_value(command, key), None);
        }
    }
}

#[test]
fn tflint_runs_once_for_each_directory() {
    let planned = Shard {
        files: &[("infra/a/main.tf", "ok\n"), ("infra/b/main.tf", "ok\n")],
        ..TFLINT.shard
    }
    .planned();
    let directories: Vec<String> = planned
        .steps()
        .into_iter()
        .flatten()
        .filter(|arg| arg.starts_with("--chdir="))
        .collect();
    assert_eq!(directories, ["--chdir=infra/a", "--chdir=infra/b"]);
    assert!(
        commands(&planned.plan)
            .iter()
            .all(|command| command.short_tmp)
    );
}

#[test]
fn redocly_places_a_fragment_finding_on_the_root() {
    let shard = Shard {
        files: &[(
            "api/openapi.yaml",
            "openapi: 3.1.0\ninfo:\n  title: Pets\n  version: '1'\npaths: {}\ncomponents:\n  schemas:\n    Pet:\n      $ref: schemas/pet.yaml#/Pet\n",
        )],
        ..REDOCLY.shard
    };
    let report = exit(
        1,
        r##"{"totals":{"errors":1,"warnings":0,"ignored":0},"version":"2.71.1","problems":[{"ruleId":"struct","severity":"error","message":"Expected type `Schema` (object) but got `string`","location":[{"source":{"ref":"api/schemas/pet.yaml"},"pointer":"#/Pet/type","reportOnKey":false,"start":{"line":2,"col":3},"end":{"line":2,"col":9}}],"suggest":[]}]}"##,
        "",
    );
    for key in ["siblings", "resolves"] {
        let planned = shard.planned_with(|root, doc| {
            doc[key] = staged(root, &[("api/schemas/pet.yaml", "Pet:\n  type: 7\n")]);
        });
        let found = planned.checked(&[report]).unwrap().initial_diagnostics;
        assert_eq!(found.len(), 1, "{key}");
        assert_eq!(found[0].path, "api/openapi.yaml", "{key}");
        assert_eq!(found[0].start_byte, None, "{key}");
        assert!(
            found[0].message.starts_with("api/schemas/pet.yaml:2:3: "),
            "{key}: {}",
            found[0].message
        );
    }
    let on_root = REDOCLY.shard.planned().checked(&[REDOCLY.dirty]).unwrap();
    assert_eq!(on_root.initial_diagnostics[0].start_byte, Some(56));
}

#[test]
fn redocly_reports_a_spec_it_cannot_resolve_by_that_reason_alone() {
    let unsupported = exit(1, "", REDOCLY_UNSUPPORTED);
    let unparsed = exit(
        1,
        "",
        "validating api/openapi.yaml...\nFailed to parse API description at api/openapi.yaml:\n\n  - deficient indentation in \"${scratch}/api/openapi.yaml\" (2:1)\n\n",
    );
    for (files, out, rule) in [
        (
            &[("api/openapi.yaml", "swagger: '2.0'\n")],
            REDOCLY.dirty,
            "dx/api-spec-root",
        ),
        (
            &[("api/openapi.yaml", "info: {}\n")],
            unsupported,
            "dx/api-spec-root",
        ),
        (
            &[("api/openapi.yaml", "openapi: [3\n")],
            unparsed,
            "dx/api-spec-syntax",
        ),
        (
            &[(
                "api/openapi.yaml",
                "openapi: 3.1.0\nx:\n  $ref: https://example.com/a.yaml\n",
            )],
            REDOCLY.dirty,
            "dx/api-spec-remote-ref",
        ),
        (
            &[(
                "api/openapi.yaml",
                "openapi: 3.1.0\nx:\n  $ref: missing.yaml\n",
            )],
            REDOCLY.dirty,
            "dx/api-spec-unresolved-ref",
        ),
    ] {
        let planned = Shard {
            files,
            ..REDOCLY.shard
        }
        .planned();
        let found = planned.checked(&[out]).unwrap();
        let rules: Vec<(String, String)> = found_in("redocly", &found.initial_diagnostics)
            .into_iter()
            .map(|entry| (entry.0, entry.1))
            .collect();
        assert_eq!(rules, [("api/openapi.yaml".to_owned(), rule.to_owned())]);
    }
}

#[test]
fn redocly_fails_when_it_reports_nothing_about_a_spec_that_resolves() {
    let planned = REDOCLY.shard.planned();
    for (stderr, wanted) in [
        (REDOCLY_UNSUPPORTED, "Unsupported specification"),
        ("An unexpected error occurred.\n", "without a report"),
    ] {
        let error = planned.checked(&[exit(1, "", stderr)]).unwrap_err();
        assert!(error.contains(wanted), "{error}");
    }
}

#[test]
fn buf_format_compares_the_printed_file_and_rewrites_it() {
    const FORMATTED: &str = "syntax = \"proto3\";\n";
    let planned = Shard {
        capability: "format",
        files: &[("a/v1/a.proto", "syntax  = \"proto3\";\n")],
        ..BUF
    }
    .planned();
    assert_eq!(
        planned.steps(),
        [["format", "--path", "${scratch}/a/v1/a.proto", "${scratch}/"]]
    );
    let cache = format!("{SCRATCH}/dx-buf/cache");
    assert!(made_dirs(planned.check()).contains(&cache));
    assert_eq!(env_value(planned.check(), "BUF_CACHE_DIR"), Some(cache));
    let printed = [exit(0, FORMATTED, "")];
    let fixed = planned
        .settled(&printed, &[("a/v1/a.proto", FORMATTED)], &printed)
        .unwrap();
    assert_eq!(
        found_in("buf", &fixed.initial_diagnostics),
        [(
            "a/v1/a.proto".to_owned(),
            String::new(),
            i32::from(Severity::Error),
            "file is not formatted".to_owned()
        )]
    );
    assert_eq!(fixed.terminal_diagnostics, []);
}

#[test]
fn buf_names_the_import_that_does_not_compile() {
    let planned = Shard {
        capability: "lint",
        files: &[(
            "order/v1/order.proto",
            "syntax = \"proto3\";\n\npackage order.v1;\n\nimport \"item/v1/item.proto\";\n",
        )],
        ..BUF
    }
    .planned_with(|root, doc| {
        doc["resolves"] = staged(
            root,
            &[(
                "item/v1/item.proto",
                "syntax = \"proto3\";\n\npackage item.v1;\n\nmessage Item {\n",
            )],
        );
    });
    let error = planned
        .checked(&[exit(
            100,
            "{\"path\":\"${scratch_json}/item/v1/item.proto\",\"start_line\":5,\"start_column\":19,\"type\":\"COMPILE\",\"message\":\"syntax error: unexpected '{'\"}\n",
            "",
        )])
        .unwrap_err();
    assert!(error.contains("item/v1/item.proto:5:19"), "{error}");
    for wrong in ["invalid tool output", "unchecked file"] {
        assert!(!error.contains(wrong), "{error}");
    }
}

#[test]
fn buf_checks_a_file_of_a_config_module_where_the_config_looks_for_it() {
    const ORDER: &str =
        "syntax = \"proto3\";\n\npackage order.v1;\n\nimport \"item/v1/item.proto\";\n";
    const ITEM: &str = "syntax = \"proto3\";\n\npackage item.v1;\n";
    let planned = Shard {
        capability: "lint",
        config: Some(("buf.yaml", "version: v2\nmodules:\n  - path: proto\n")),
        files: &[("proto/order/v1/order.proto", ORDER)],
        ..BUF
    }
    .planned_with(|root, doc| {
        doc["resolves"] = staged(
            root,
            &[
                ("order/v1/order.proto", ORDER),
                ("item/v1/item.proto", ITEM),
            ],
        );
    });
    let check = planned.check();
    let checked = scratch_path(SCRATCH, "proto/order/v1/order.proto");
    assert!(argv_pairs(&check.argv, "--path").contains(&checked));
    let dependency = format!("{SCRATCH}/proto/item/v1/item.proto");
    assert_eq!(made_file(check, &dependency), ITEM);
}

#[test]
fn buf_compares_against_a_base_image_only_when_the_request_names_one() {
    let lint = Shard {
        capability: "lint",
        ..BUF
    };
    assert_eq!(lint.planned().batches().len(), 1);
    let planned = lint.planned_with(|_, doc| {
        doc["tools"]["buf"]["env"] =
            json!([{"key": "DX_BUF_BREAKING_AGAINST", "value": "base/image.binpb"}]);
    });
    let removed = exit(
        100,
        "{\"path\":\"${scratch_json}/hello/v1/hello.proto\",\"start_line\":5,\"start_column\":1,\"type\":\"FIELD_NO_DELETE\",\"message\":\"Previously present field \\\"2\\\" with name \\\"name\\\" was deleted.\"}\n",
        "",
    );
    let found = planned.checked(&[CLEAN, removed]).unwrap();
    let rules: Vec<(String, String)> = found_in("buf", &found.initial_diagnostics)
        .into_iter()
        .map(|entry| (entry.0, entry.1))
        .collect();
    assert_eq!(
        rules,
        [(
            "hello/v1/hello.proto".to_owned(),
            "FIELD_NO_DELETE".to_owned()
        )]
    );
    assert_eq!(located(&planned, &[CLEAN, CLEAN]), []);
}
