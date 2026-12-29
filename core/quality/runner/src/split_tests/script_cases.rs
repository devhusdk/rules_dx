use super::check_runs::CHECK_ONLY;
use super::shard::{Shard, exit, wrote};
use super::tool_case::{ToolCase, ToolFix};
use quality_result::proto::Severity::{Error, Warning};

const FORMAT: Shard = Shard {
    capability: "format",
    ..CHECK_ONLY.shard
};

const RUFF: ToolCase = ToolCase {
    args: &[
        "check",
        "--isolated",
        "--config",
        "src = [${file_dirs}]",
        "--no-cache",
        "--no-respect-gitignore",
        "--ignore",
        "EXE001,EXE002",
        "--output-format",
        "json",
        "${files}",
    ],
    clean: exit(0, "[]", ""),
    dirty: exit(
        1,
        r#"[{"cell":null,"code":"F401","end_location":{"column":10,"row":1},"filename":"${scratch_json}/pkg/a.py","fix":{"applicability":"safe","edits":[],"message":"Remove unused import"},"location":{"column":8,"row":1},"message":"`os` imported but unused","name":"unused-import","noqa_row":1,"severity":"error","url":"https://docs.astral.sh/ruff/rules/unused-import"}]"#,
        "",
    ),
    failures: &[(exit(2, "", "ruff failed\n"), "exited 2")],
    fix: Some(ToolFix {
        args: &[
            "check",
            "--isolated",
            "--config",
            "src = [${file_dirs}]",
            "--no-cache",
            "--no-respect-gitignore",
            "--ignore",
            "EXE001,EXE002",
            "--fix",
            "${files}",
        ],
        changed: &[("pkg/a.py", "x = 1\n")],
    }),
    found: &[("pkg/a.py", "F401", Warning, "`os` imported but unused")],
    shard: Shard {
        class: "python",
        files: &[("pkg/a.py", "import os\nx = 1\n"), ("pkg/b.py", "y = 1\n")],
        id: "ruff",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const RUFF_CONFIGURED: ToolCase = ToolCase {
    args: &[
        "check",
        "--config",
        "${scratch}/cfg/ruff.toml",
        "--no-cache",
        "--no-respect-gitignore",
        "--ignore",
        "EXE001,EXE002",
        "--output-format",
        "json",
        "${files}",
    ],
    fix: Some(ToolFix {
        args: &[
            "check",
            "--config",
            "${scratch}/cfg/ruff.toml",
            "--no-cache",
            "--no-respect-gitignore",
            "--ignore",
            "EXE001,EXE002",
            "--fix",
            "${files}",
        ],
        changed: &[("pkg/a.py", "x = 1\n")],
    }),
    shard: Shard {
        config: Some(("cfg/ruff.toml", "line-length = 80\n")),
        ..RUFF.shard
    },
    ..RUFF
};

const RUFF_FORMAT: ToolCase = ToolCase {
    args: &[
        "format",
        "--isolated",
        "--config",
        "src = [${file_dirs}]",
        "--no-cache",
        "--no-respect-gitignore",
        "--check",
        "--output-format",
        "json",
        "${files}",
    ],
    dirty: exit(
        1,
        r#"[{"cell":null,"code":"unformatted","end_location":{"column":7,"row":1},"filename":"${scratch_json}/pkg/a.py","fix":null,"location":{"column":6,"row":1},"message":"File would be reformatted","name":"unformatted","noqa_row":null,"severity":"error","url":null}]"#,
        "",
    ),
    fix: Some(ToolFix {
        args: &[
            "format",
            "--isolated",
            "--config",
            "src = [${file_dirs}]",
            "--no-cache",
            "--no-respect-gitignore",
            "${files}",
        ],
        changed: &[("pkg/a.py", "x = 1\n")],
    }),
    found: &[(
        "pkg/a.py",
        "unformatted",
        Warning,
        "File would be reformatted",
    )],
    shard: Shard {
        capability: "format",
        files: &[("pkg/a.py", "x = 1  \n")],
        ..RUFF.shard
    },
    ..RUFF
};

const TY: ToolCase = ToolCase {
    args: &[
        "check",
        "--output-format",
        "concise",
        "--no-progress",
        "--no-respect-ignore-files",
        "--extra-search-path",
        "${scratch}",
        "${scratch}/a.py",
    ],
    clean: exit(0, "All checks passed!\n", ""),
    dirty: exit(
        1,
        "a.py:1:10: error[invalid-assignment] Object of type `Literal[\"hello\"]` is not assignable to `int`\nFound 1 diagnostic\n",
        "",
    ),
    failures: &[(exit(1, "garbage\n", ""), "without a report")],
    found: &[(
        "a.py",
        "invalid-assignment",
        Error,
        "Object of type `Literal[\"hello\"]` is not assignable to `int`",
    )],
    shard: Shard {
        capability: "typecheck",
        class: "python",
        files: &[("a.py", "x: int = \"hello\"\n")],
        id: "ty",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const PYDOCLINT: ToolCase = ToolCase {
    args: &["--quiet", "${files}"],
    dirty: exit(
        1,
        "",
        "${scratch}/a.py\n    2: DOC201: Function `foo` does not have a return section in docstring\n",
    ),
    found: &[(
        "a.py",
        "DOC201",
        Warning,
        "Function `foo` does not have a return section in docstring",
    )],
    shard: Shard {
        class: "python",
        files: &[("a.py", "def foo():\n    return 1\n")],
        id: "pydoclint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const BIOME: ToolCase = ToolCase {
    args: &[
        "lint",
        "--reporter=json",
        "--colors=off",
        "--no-errors-on-unmatched",
        "--config-path",
        "${scratch}/cfg",
        "--error-on-warnings",
        "--vcs-enabled=false",
        "${files}",
    ],
    clean: exit(
        0,
        r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[],"command":"lint"}"#,
        "",
    ),
    dirty: exit(
        1,
        r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[{"severity":"warning","message":"This variable unusedVar is unused.","category":"lint/correctness/noUnusedVariables","location":{"path":"${scratch_json}/src/a.js","start":{"line":1,"column":7},"end":{"line":1,"column":16}}}],"command":"lint"}"#,
        "",
    ),
    fix: Some(ToolFix {
        args: &[
            "lint",
            "--reporter=json",
            "--colors=off",
            "--no-errors-on-unmatched",
            "--config-path",
            "${scratch}/cfg",
            "--write",
            "--vcs-enabled=false",
            "${files}",
        ],
        changed: &[("src/a.js", "const usedVar = 1;\n")],
    }),
    found: &[(
        "src/a.js",
        "lint/correctness/noUnusedVariables",
        Error,
        "This variable unusedVar is unused.",
    )],
    shard: Shard {
        class: "javascript",
        config: Some(("cfg/biome.json", "{}")),
        files: &[("src/a.js", "const unusedVar = 1;\n")],
        id: "biome",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const BIOME_FORMAT: ToolCase = ToolCase {
    args: &[
        "format",
        "--reporter=json",
        "--colors=off",
        "--no-errors-on-unmatched",
        "--config-path",
        "${scratch}/cfg",
        "${files}",
    ],
    clean: exit(
        0,
        r#"{"summary":{},"diagnostics":[],"command":"format"}"#,
        "",
    ),
    dirty: exit(
        1,
        r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[{"severity":"error","message":"Formatter would have printed the following content:","category":"format","location":{"path":"${scratch_json}/src/a.js","start":{"line":0,"column":0},"end":{"line":0,"column":0}}}],"command":"format"}"#,
        "",
    ),
    fix: Some(ToolFix {
        args: &[
            "format",
            "--reporter=json",
            "--colors=off",
            "--no-errors-on-unmatched",
            "--config-path",
            "${scratch}/cfg",
            "--write",
            "${files}",
        ],
        changed: &[("src/a.js", "const x = 1;\n")],
    }),
    found: &[("src/a.js", "", Warning, "file is not formatted")],
    shard: Shard {
        capability: "format",
        files: &[("src/a.js", "const x   = 1;\n")],
        ..BIOME.shard
    },
    ..BIOME
};

const ESLINT: ToolCase = ToolCase {
    args: &[
        "-c",
        "${scratch}/cfg/eslint.config.mjs",
        "-f",
        "json",
        "--pass-on-unpruned-suppressions",
        "${files}",
    ],
    clean: exit(
        0,
        r#"[{"filePath":"${scratch_json}/src/a.js","messages":[],"errorCount":0,"warningCount":0}]"#,
        "",
    ),
    dirty: exit(
        1,
        r#"[{"filePath":"${scratch_json}/src/a.js","messages":[{"ruleId":"no-unused-vars","severity":2,"message":"'unusedVar' is assigned a value but never used.","line":1,"column":7,"endLine":1,"endColumn":16}],"errorCount":1,"warningCount":0}]"#,
        "",
    ),
    failures: &[(exit(2, "", "Oops! Something went wrong!\n"), "exited 2")],
    fix: Some(ToolFix {
        args: &[
            "-c",
            "${scratch}/cfg/eslint.config.mjs",
            "-f",
            "json",
            "--pass-on-unpruned-suppressions",
            "--fix",
            "${files}",
        ],
        changed: &[("src/a.js", "const usedVar = 1;\n")],
    }),
    found: &[(
        "src/a.js",
        "no-unused-vars",
        Warning,
        "'unusedVar' is assigned a value but never used.",
    )],
    shard: Shard {
        class: "javascript",
        config: Some(("cfg/eslint.config.mjs", "export default [];")),
        files: &[("src/a.js", "const unusedVar = 1;\n")],
        id: "eslint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const GRAPHQL_ESLINT: ToolCase = ToolCase {
    args: &[
        "--config",
        "${scratch}/api/graphql.json",
        "--root",
        "${scratch}",
        "--",
        "${files}",
    ],
    clean: exit(
        0,
        r#"[{"filePath":"${scratch_json}/api/query.graphql","messages":[],"errorCount":0,"warningCount":0}]"#,
        "",
    ),
    dirty: exit(
        1,
        r#"[{"filePath":"${scratch_json}/api/query.graphql","messages":[{"ruleId":"@graphql-eslint/fields-on-correct-type","severity":2,"message":"Cannot query field \"email\" on type \"User\".","line":1,"column":10,"endLine":1,"endColumn":15}],"errorCount":1,"warningCount":0}]"#,
        "",
    ),
    failures: &[(
        exit(
            2,
            "",
            "graphql_eslint: schema pointer api/missing.graphql matches no file\n",
        ),
        "exited 2",
    )],
    found: &[(
        "api/query.graphql",
        "@graphql-eslint/fields-on-correct-type",
        Error,
        "Cannot query field \"email\" on type \"User\".",
    )],
    shard: Shard {
        class: "graphql",
        config: Some(("api/graphql.json", r#"{"schema":"api/schema.graphql"}"#)),
        files: &[("api/query.graphql", "{ user { email } }\n")],
        id: "graphql_eslint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const PRETTIER: ToolCase = ToolCase {
    args: &["--no-editorconfig", "--check", "${files}"],
    dirty: exit(
        1,
        "",
        "[warn] docs/a.md\n[warn] Code style issues found in the above file. Run Prettier with --write to fix.\n",
    ),
    env: &[("NO_COLOR", "1")],
    fix: Some(ToolFix {
        args: &["--no-editorconfig", "--write", "${files}"],
        changed: &[("docs/a.md", "- a\n")],
    }),
    found: &[("docs/a.md", "", Warning, "file is not formatted")],
    shard: Shard {
        class: "markdown",
        files: &[("docs/a.md", "*  a\n"), ("docs/b.md", "- b\n")],
        id: "prettier",
        ..FORMAT
    },
    ..CHECK_ONLY
};

const PRETTIER_CONFIGURED: ToolCase = ToolCase {
    args: &[
        "--dx-config=${scratch}/_external/shared_prettier+/cfg/.prettierrc.json",
        "--no-editorconfig",
        "--check",
        "${files}",
    ],
    fix: Some(ToolFix {
        args: &[
            "--dx-config=${scratch}/_external/shared_prettier+/cfg/.prettierrc.json",
            "--no-editorconfig",
            "--write",
            "${files}",
        ],
        changed: &[("docs/a.md", "- a\n")],
    }),
    shard: Shard {
        config: Some(("_external/shared_prettier+/cfg/.prettierrc.json", "{}\n")),
        ..PRETTIER.shard
    },
    ..PRETTIER
};

const KEEP_SORTED: ToolCase = ToolCase {
    args: &["--mode", "lint", "${files}"],
    clean: exit(0, "[]", ""),
    dirty: exit(
        1,
        r#"[{"path":"${scratch_json}/notes.txt","lines":{"start":2,"end":4},"message":"These lines are out of order."}]"#,
        "",
    ),
    failures: &[
        (exit(1, "", ""), "without a report"),
        (exit(1, "not json", ""), "without a report"),
        (
            exit(
                1,
                r#"[{"path":"/elsewhere/notes.txt","lines":{"start":2,"end":4},"message":"These lines are out of order."}]"#,
                "",
            ),
            "/elsewhere/notes.txt",
        ),
    ],
    fix: Some(ToolFix {
        args: &["--mode", "fix", "${files}"],
        changed: &[(
            "notes.txt",
            concat!("# keep-", "sorted start\na\nb\nc\n# keep-", "sorted end\n"),
        )],
    }),
    found: &[("notes.txt", "", Warning, "These lines are out of order.")],
    shard: Shard {
        class: "text",
        files: &[(
            "notes.txt",
            concat!("# keep-", "sorted start\nc\nb\na\n# keep-", "sorted end\n"),
        )],
        id: "keep_sorted",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const TOMBI: ToolCase = ToolCase {
    args: &[
        "lint",
        "--offline",
        "--diagnostics-format",
        "json",
        "--diagnostics-file",
        "${scratch}/dx-tombi/report.json",
        "${files}",
    ],
    clean: wrote(0, "[]"),
    dirty: wrote(
        1,
        r#"[{"path":"../a.toml","level":"error","code":"syntax/expected-value","message":"expected value","range":{"start":{"line":2,"column":4},"end":{"line":2,"column":5}}}]"#,
    ),
    env: &[
        ("NO_COLOR", "1"),
        ("TOMBI_CACHE_HOME", "${scratch}/dx-tombi/cache"),
    ],
    failures: &[
        (wrote(1, "not json"), "not the pinned JSON grammar"),
        (exit(2, "", "error: unexpected argument\n"), "exited 2"),
    ],
    fix: Some(ToolFix {
        args: &["format", "--offline", "${files}"],
        changed: &[("a.toml", "a = 1\n")],
    }),
    found: &[("a.toml", "syntax/expected-value", Error, "expected value")],
    shard: Shard {
        class: "toml",
        config: Some(("cfg/tombi.toml", "[format.rules]\nindent-width = 2\n")),
        files: &[("a.toml", "a = 1\nb = \n")],
        id: "tombi",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const TOMBI_FORMAT: ToolCase = ToolCase {
    args: &[
        "format",
        "--check",
        "--offline",
        "--diagnostics-format",
        "json",
        "--diagnostics-file",
        "${scratch}/dx-tombi/report.json",
        "${files}",
    ],
    dirty: wrote(
        1,
        r#"[{"path":"../a.toml","level":"error","code":"not-formatted","message":"File is not formatted","range":null}]"#,
    ),
    fix: Some(ToolFix {
        args: &["format", "--offline", "${files}"],
        changed: &[("a.toml", "a = 1\n")],
    }),
    found: &[("a.toml", "", Warning, "file is not formatted")],
    shard: Shard {
        capability: "format",
        files: &[("a.toml", "a=1\n")],
        ..TOMBI.shard
    },
    ..TOMBI
};

pub(super) const SCRIPT_CASES: &[ToolCase] = &[
    RUFF,
    RUFF_CONFIGURED,
    RUFF_FORMAT,
    TY,
    PYDOCLINT,
    BIOME,
    BIOME_FORMAT,
    ESLINT,
    GRAPHQL_ESLINT,
    PRETTIER,
    PRETTIER_CONFIGURED,
    KEEP_SORTED,
    TOMBI,
    TOMBI_FORMAT,
];
