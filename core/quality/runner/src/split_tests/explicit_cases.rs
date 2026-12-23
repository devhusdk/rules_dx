use super::check_runs::CHECK_ONLY;
use super::shard::{Shard, exit};
use super::tool_case::ToolCase;
use quality_result::proto::Severity::{Error, Warning};

pub(super) const REDOCLY: ToolCase = ToolCase {
    args: &[
        "lint",
        "--format=json",
        "--max-problems=1000000",
        "--lint-config=error",
        "--config",
        "${scratch}/cfg/redocly.yaml",
        "api/openapi.yaml",
    ],
    clean: exit(
        0,
        r#"{"totals":{"errors":0,"warnings":0,"ignored":0},"version":"2.71.1","problems":[]}"#,
        "",
    ),
    dirty: exit(
        1,
        r##"{"totals":{"errors":1,"warnings":0,"ignored":0},"version":"2.71.1","problems":[{"ruleId":"operation-operationId-unique","severity":"error","message":"Every operation must have a unique `operationId`.","location":[{"source":{"ref":"api/openapi.yaml"},"pointer":"#/paths","reportOnKey":true,"start":{"line":5,"col":7},"end":{"line":5,"col":18}}],"suggest":[]}]}"##,
        "",
    ),
    env: &[
        ("REDOCLY_TELEMETRY", "off"),
        ("REDOCLY_SUPPRESS_UPDATE_NOTICE", "true"),
    ],
    failures: &[(exit(2, "", "Unknown rule: not-a-rule\n"), "exited 2")],
    found: &[(
        "api/openapi.yaml",
        "operation-operationId-unique",
        Warning,
        "Every operation must have a unique `operationId`.",
    )],
    shard: Shard {
        class: "openapi",
        config: Some(("cfg/redocly.yaml", "")),
        files: &[(
            "api/openapi.yaml",
            "openapi: 3.1.0\ninfo:\n  title: Pets\n  version: '1'\npaths: {}\n",
        )],
        id: "redocly",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

pub(super) const TFLINT: ToolCase = ToolCase {
    args: &[
        "--config",
        "${scratch}/cfg/.tflint.hcl",
        "--chdir=infra/a",
        "--format=json",
        "--no-color",
        "--call-module-type=none",
        "--filter=main.tf",
        "--filter=vars.tf",
    ],
    clean: exit(0, r#"{"issues":[],"errors":[]}"#, ""),
    dirty: exit(
        2,
        r#"{"issues":[{"rule":{"name":"terraform_typed_variables","severity":"warning","link":""},"message":"variable has no type","range":{"filename":"infra/a/main.tf","start":{"line":1,"column":1},"end":{"line":1,"column":3}}}],"errors":[]}"#,
        "",
    ),
    env: &[
        ("TFLINT_PLUGIN_DIR", "${scratch}/dx-tflint-plugins"),
        ("TFLINT_LOG", ""),
    ],
    failures: &[
        (
            exit(
                1,
                r#"{"issues":[],"errors":[{"message":"Failed to initialize plugins; Plugin \"aws\" not found. Did you run \"tflint --init\"?","severity":"error"}]}"#,
                "",
            ),
            "tflint --init",
        ),
        (exit(2, "", "ruleset plugin crashed\n"), "without a report"),
    ],
    found: &[(
        "infra/a/main.tf",
        "terraform_typed_variables",
        Warning,
        "variable has no type",
    )],
    shard: Shard {
        class: "terraform",
        config: Some((
            "cfg/.tflint.hcl",
            "config {\n  call_module_type = \"none\"\n}\n",
        )),
        files: &[
            ("infra/a/main.tf", "variable \"a\" {}\n"),
            ("infra/a/vars.tf", "ok\n"),
        ],
        id: "tflint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

pub(super) const SQLFLUFF: ToolCase = ToolCase {
    args: &[
        "lint",
        "--format",
        "json",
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
        "${scratch}/db/a.sql",
        "${scratch}/db/b.sql",
    ],
    clean: exit(
        0,
        r#"[{"filepath":"${scratch_json}/db/a.sql","violations":[],"statistics":{},"timings":{}},{"filepath":"${scratch_json}/db/b.sql","violations":[],"statistics":{},"timings":{}}]"#,
        "",
    ),
    dirty: exit(
        1,
        r#"[{"filepath":"${scratch_json}/db/a.sql","violations":[{"start_line_no":1,"start_line_pos":9,"code":"LT01","description":"Expected single whitespace.","name":"layout.spacing","warning":false}],"statistics":{},"timings":{}},{"filepath":"${scratch_json}/db/b.sql","violations":[],"statistics":{},"timings":{}}]"#,
        "",
    ),
    failures: &[
        (
            exit(2, "", "User Error: No dialect was specified.\n"),
            "exited 2",
        ),
        (exit(0, "not json", ""), "sqlfluff"),
        (
            exit(
                0,
                "[]",
                "WARNING    Length of file is over the limit. Skipping",
            ),
            "db/a.sql",
        ),
    ],
    found: &[("db/a.sql", "LT01", Warning, "Expected single whitespace.")],
    shard: Shard {
        class: "sql",
        config: Some(("sql/.sqlfluff", "[sqlfluff]\ntemplater = raw\n")),
        files: &[
            ("db/a.sql", "select a,b from t\n"),
            ("db/b.sql", "select a from t\n"),
        ],
        id: "sqlfluff",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const PKL: ToolCase = ToolCase {
    args: &[
        "eval",
        "--no-cache",
        "--no-project",
        "--allowed-modules",
        "pkl:,file:",
        "--allowed-resources",
        "prop:,env:,file:",
        "--root-dir",
        "${scratch}",
        "${scratch}/app/main.pkl",
    ],
    clean: exit(0, "x = 1\n", ""),
    dirty: exit(
        1,
        "",
        "\u{2013}\u{2013} Pkl Error \u{2013}\u{2013}\nBoom.\n\n1 | x\n    ^\nat m#x (file://${scratch}/app/main.pkl, line 1)\n",
    ),
    failures: &[(
        exit(
            1,
            "",
            "\u{2013}\u{2013} Pkl Error \u{2013}\u{2013}\nBoom.\n\n1 | x\n    ^\nat m#x (file://${scratch}/app/lib/dep.pkl, line 1)\n",
        ),
        "pkl",
    )],
    found: &[("app/main.pkl", "", Error, "Boom.")],
    shard: Shard {
        capability: "typecheck",
        class: "pkl",
        files: &[("app/main.pkl", "x = y\n")],
        id: "pkl",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const PKL_ABSTRACT: ToolCase = ToolCase {
    args: &[
        "eval",
        "--no-cache",
        "--no-project",
        "--allowed-modules",
        "pkl:,file:,repl:",
        "--allowed-resources",
        "prop:,env:,file:",
        "--root-dir",
        "${scratch}",
        "-x",
        "1",
        "${scratch}/app/main.pkl",
    ],
    shard: Shard {
        files: &[("app/main.pkl", "abstract module m\nname: String\n")],
        ..PKL.shard
    },
    ..PKL
};

const TRIVY_CONFIG: ToolCase = ToolCase {
    args: &[
        "config",
        "--format",
        "json",
        "--exit-code",
        "0",
        "--quiet",
        "--skip-check-update",
        "--disable-telemetry",
        "--skip-version-check",
        "--severity",
        "UNKNOWN,LOW,MEDIUM,HIGH,CRITICAL",
        "--cache-dir",
        "${scratch}/dx-trivy-cache",
        "--",
        "${scratch}/app/Dockerfile",
    ],
    clean: exit(
        0,
        r#"{"SchemaVersion":2,"Results":[{"Target":"Dockerfile","Misconfigurations":[]}]}"#,
        "",
    ),
    dirty: exit(
        0,
        r#"{"SchemaVersion":2,"Results":[{"Target":"Dockerfile","Misconfigurations":[{"ID":"DS-0002","Title":"Image user should not be 'root'","Severity":"HIGH","CauseMetadata":{"StartLine":1,"EndLine":1}}]}]}"#,
        "",
    ),
    found: &[(
        "app/Dockerfile",
        "DS-0002",
        Error,
        "Image user should not be 'root'",
    )],
    shard: Shard {
        class: "dockerfile",
        files: &[("app/Dockerfile", "FROM scratch\n")],
        id: "trivy_config",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

pub(super) const EXPLICIT_CASES: &[ToolCase] =
    &[REDOCLY, TFLINT, SQLFLUFF, PKL, PKL_ABSTRACT, TRIVY_CONFIG];
