use super::check_runs::CHECK_ONLY;
use super::shard::{Shard, env_value, exit, made_dirs};
use super::tool_case::{Pairs, ToolCase, ToolFix};
use quality_result::proto::Severity::{Error, Warning};

const FORMAT: Shard = Shard {
    capability: "format",
    ..CHECK_ONLY.shard
};

const LATEX_DIRTY: &str = "\\begin{itemize}\n\\item one\n\\end{itemize}\n";
const LATEX_CLEAN: &str = "\\begin{itemize}\n\t\\item one\n\\end{itemize}\n";

const LATEXINDENT_ENV: Pairs = &[
    ("HOME", "${scratch}/dx-latexindent/home"),
    ("USERPROFILE", "${scratch}/dx-latexindent/home"),
    #[cfg(windows)]
    ("LC_ALL", "C"),
    #[cfg(windows)]
    ("PAR_GLOBAL_TEMP", "${scratch_parent}/dx-latexindent-par"),
];

const LATEXINDENT: ToolCase = ToolCase {
    args: &[
        "-k",
        "-g=${scratch}/.dx-latexindent/indent.log",
        "-c=${scratch}/.dx-latexindent/",
        "-l=${scratch}/cfg/localSettings.yaml",
        "${files}",
    ],
    clean: exit(0, LATEX_CLEAN, ""),
    dirty: exit(1, LATEX_CLEAN, ""),
    each_file: true,
    env: LATEXINDENT_ENV,
    failures: &[
        (exit(7, LATEX_CLEAN, ""), "exited 7"),
        (
            exit(
                3,
                "FATAL: I couldn't find a.tex, are you sure it exists?\n",
                "",
            ),
            "exited 3",
        ),
        (
            exit(0, LATEX_CLEAN, "Can't locate YAML/Tiny.pm\n"),
            "Can't locate YAML/Tiny.pm",
        ),
    ],
    fix: Some(ToolFix {
        args: &[
            "-w",
            "-g=${scratch}/.dx-latexindent/indent.log",
            "-c=${scratch}/.dx-latexindent/",
            "-l=${scratch}/cfg/localSettings.yaml",
            "${files}",
        ],
        changed: &[("docs/a.tex", LATEX_CLEAN)],
    }),
    found: &[("docs/a.tex", "", Warning, "file is not formatted")],
    shard: Shard {
        class: "latex",
        config: Some(("cfg/localSettings.yaml", "defaultIndent: \"  \"\n")),
        files: &[("docs/a.tex", LATEX_DIRTY), ("docs/b.tex", LATEX_CLEAN)],
        id: "latexindent",
        ..FORMAT
    },
};

const LATEXINDENT_DEFAULTS: ToolCase = ToolCase {
    args: &[
        "-k",
        "-g=${scratch}/.dx-latexindent/indent.log",
        "-c=${scratch}/.dx-latexindent/",
        "${files}",
    ],
    fix: Some(ToolFix {
        args: &[
            "-w",
            "-g=${scratch}/.dx-latexindent/indent.log",
            "-c=${scratch}/.dx-latexindent/",
            "${files}",
        ],
        changed: &[("docs/a.tex", LATEX_CLEAN)],
    }),
    shard: Shard {
        config: None,
        ..LATEXINDENT.shard
    },
    ..LATEXINDENT
};

const CHKTEX: ToolCase = ToolCase {
    args: &[
        "-q",
        "-I0",
        "-n44",
        "-S",
        "TabSize=1",
        "-f",
        "%f:%l:%c:%d:%k:%n:%m\n",
        "${files}",
    ],
    dirty: exit(
        2,
        "${scratch}/docs/a.tex:1:5:5:Warning:2:Non-breaking space (`~') should have been used.\n",
        "",
    ),
    each_file: true,
    env: &[("TEXMFCNF", "${execroot}/texmf-dist/web2c")],
    failures: &[
        (exit(3, "", ""), "outside the pinned grammar: exit 3"),
        (exit(7, "", ""), "exited 7"),
        (exit(0, "not a diagnostic\n", ""), "not a diagnostic"),
    ],
    found: &[(
        "docs/a.tex",
        "2",
        Warning,
        "Non-breaking space (`~') should have been used.",
    )],
    shard: Shard {
        class: "latex",
        files: &[
            ("docs/a.tex", "See \\ref{a}.\n"),
            ("docs/b.tex", LATEX_CLEAN),
        ],
        id: "chktex",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const MBAKE: ToolCase = ToolCase {
    args: &[
        "format",
        "--check",
        "--config",
        "${scratch}/cfg/.bake.toml",
        "${files}",
    ],
    clean: exit(0, "\nSummary: Processed 1 files\n", ""),
    dirty: exit(
        1,
        "Would reformat: ${scratch}/Makefile\n\nSummary: Processed 1 files\n",
        "",
    ),
    env: &[
        ("NO_COLOR", "1"),
        ("TERM", "dumb"),
        ("COLUMNS", "100000"),
        ("PYTHONUTF8", "1"),
    ],
    failures: &[(
        exit(
            1,
            "Error: Configuration file not found at /x/.bake.toml.\n",
            "",
        ),
        "without a report",
    )],
    fix: Some(ToolFix {
        args: &[
            "format",
            "--config",
            "${scratch}/cfg/.bake.toml",
            "${files}",
        ],
        changed: &[("Makefile", "GOOD\n")],
    }),
    found: &[("Makefile", "", Warning, "file is not formatted")],
    shard: Shard {
        class: "make",
        config: Some((
            "cfg/.bake.toml",
            "[formatter]\nensure_final_newline = true\n",
        )),
        files: &[("Makefile", "BAD\n")],
        id: "mbake",
        ..FORMAT
    },
    ..CHECK_ONLY
};

const TYPSTYLE: ToolCase = ToolCase {
    args: &["--check", "${files}"],
    dirty: exit(1, "Would reformat: docs/a.typ\n", ""),
    env: &[("NO_COLOR", "1")],
    failures: &[
        (exit(7, "", ""), "exited 7"),
        (exit(0, "all good\n", ""), "all good"),
    ],
    fix: Some(ToolFix {
        args: &["-i", "${files}"],
        changed: &[("docs/a.typ", "#let x = 1\n")],
    }),
    found: &[("docs/a.typ", "", Warning, "file is not formatted")],
    shard: Shard {
        class: "typst",
        files: &[
            ("docs/a.typ", "#let   x = 1\n"),
            ("docs/b.typ", "#let x = 1\n"),
        ],
        id: "typstyle",
        ..FORMAT
    },
    ..CHECK_ONLY
};

const TYPSTYLE_UNPARSED: ToolCase = ToolCase {
    dirty: exit(
        0,
        "",
        "warn: Failed to parse docs/a.typ. The source is erroneous.\n",
    ),
    fix: Some(ToolFix {
        args: &["-i", "${files}"],
        changed: &[],
    }),
    found: &[(
        "docs/a.typ",
        "",
        Error,
        "syntax error: the source is erroneous",
    )],
    ..TYPSTYLE
};

const TOPIARY: ToolCase = ToolCase {
    args: &["${files}"],
    dirty: exit(1, "${scratch}/a.ml\n", ""),
    failures: &[(
        exit(2, "", "${scratch}/a.ml:1:5: syntax error\n"),
        "exited 2",
    )],
    fix: Some(ToolFix {
        args: &["--write", "${files}"],
        changed: &[("a.ml", "let x = 1\n")],
    }),
    found: &[("a.ml", "", Warning, "file is not formatted")],
    shard: Shard {
        class: "ocaml",
        files: &[("a.ml", "let   x=1\n"), ("a.mli", "val x : int\n")],
        id: "topiary",
        ..FORMAT
    },
    ..CHECK_ONLY
};

const NIXFMT: ToolCase = ToolCase {
    args: &["--check", "${files}"],
    dirty: exit(1, "", "${scratch}/a.nix: not formatted\n"),
    fix: Some(ToolFix {
        args: &["${files}"],
        changed: &[("a.nix", "{ a = 1; }\n")],
    }),
    found: &[("a.nix", "", Warning, "file is not formatted")],
    shard: Shard {
        class: "nix",
        files: &[("a.nix", "{a=1;}\n"), ("b.nix", "{ a = 1; }\n")],
        id: "nixfmt",
        ..FORMAT
    },
    ..CHECK_ONLY
};

const NIXFMT_UNPARSED: ToolCase = ToolCase {
    dirty: exit(
        1,
        "",
        "${scratch}/a.nix:1:7:\n  |\n1 | { a = ; }\n  |       ^^^^\nunexpected \";\"\nexpecting expression\n\n",
    ),
    fix: Some(ToolFix {
        args: &["${files}"],
        changed: &[],
    }),
    found: &[("a.nix", "", Error, "unexpected \";\"; expecting expression")],
    ..NIXFMT
};

const NOTEBOOK: &str = "{\n  \"cells\": [\n    {\n      \"cell_type\": \"markdown\",\n      \"metadata\": {},\n      \"source\": [\"# Title\"]\n    },\n    {\n      \"cell_type\": \"code\",\n      \"execution_count\": 7,\n      \"metadata\": {\"tags\": [\"keep\"]},\n      \"outputs\": [{\"name\": \"stdout\", \"output_type\": \"stream\", \"text\": [\"hi\\n\"]}],\n      \"source\": [\"print('hi')\"]\n    }\n  ],\n  \"metadata\": {\"kernelspec\": {\"language\": \"R\"}},\n  \"nbformat\": 4,\n  \"nbformat_minor\": 5\n}\n";

const NOTEBOOK_STRIPPED: &str = "{\n  \"cells\": [\n    {\n      \"cell_type\": \"markdown\",\n      \"metadata\": {},\n      \"source\": [\"# Title\"]\n    },\n    {\n      \"cell_type\": \"code\",\n      \"execution_count\": null,\n      \"metadata\": {\"tags\": [\"keep\"]},\n      \"outputs\": [],\n      \"source\": [\"print('hi')\"]\n    }\n  ],\n  \"metadata\": {\"kernelspec\": {\"language\": \"R\"}},\n  \"nbformat\": 4,\n  \"nbformat_minor\": 5\n}\n";

const NOTEBOOK_OUTPUTS: ToolCase = ToolCase {
    args: &["outputs", "${files}"],
    dirty: exit(
        1,
        concat!(
            r#"{"path":"${scratch_json}/n.ipynb","cell":2,"line":10,"column":26,"rule":"execution-count","message":"cell 2: code cell has a non-null execution_count"}"#,
            "\n",
            r#"{"path":"${scratch_json}/n.ipynb","cell":2,"line":12,"column":18,"rule":"cell-outputs","message":"cell 2: code cell has saved outputs"}"#,
            "\n",
        ),
        "",
    ),
    failures: &[
        (exit(1, "not json\n", ""), "not the pinned JSON grammar"),
        (exit(101, "", "panicked\n"), "exited 101"),
    ],
    fix: Some(ToolFix {
        args: &["outputs", "--fix", "${files}"],
        changed: &[("n.ipynb", NOTEBOOK_STRIPPED)],
    }),
    found: &[
        (
            "n.ipynb",
            "execution-count",
            Error,
            "cell 2: code cell has a non-null execution_count",
        ),
        (
            "n.ipynb",
            "cell-outputs",
            Error,
            "cell 2: code cell has saved outputs",
        ),
    ],
    shard: Shard {
        class: "python",
        files: &[("n.ipynb", NOTEBOOK)],
        id: "notebook_outputs",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

pub(super) const FORMAT_CASES: &[ToolCase] = &[
    LATEXINDENT,
    LATEXINDENT_DEFAULTS,
    CHKTEX,
    MBAKE,
    TYPSTYLE,
    TYPSTYLE_UNPARSED,
    TOPIARY,
    NIXFMT,
    NIXFMT_UNPARSED,
    NOTEBOOK_OUTPUTS,
];

#[test]
fn chktex_reads_the_texmf_tree_beside_its_binary() {
    let planned = CHKTEX.shard.planned_with(|_, doc| {
        doc["tools"]["chktex"]["binary"] = serde_json::json!("external/texlive/bin/arch/chktex");
    });
    assert_eq!(
        env_value(planned.check(), "TEXMFCNF").unwrap(),
        "${execroot}/external/texlive/texmf-dist/web2c"
    );
}

#[test]
fn latexindent_has_the_directories_it_writes_to_and_keeps_the_line_ending() {
    let planned = LATEXINDENT.shard.planned();
    let made = made_dirs(planned.check());
    for wanted in [
        "${scratch}/.dx-latexindent",
        "${scratch}/dx-latexindent/home",
    ] {
        assert!(made.iter().any(|dir| dir == wanted), "{wanted}: {made:?}");
    }
    assert!(planned.fix().match_newlines);
}

#[test]
fn an_invalid_notebook_has_no_plan() {
    let error = Shard {
        files: &[("n.ipynb", "{ not json")],
        ..NOTEBOOK_OUTPUTS.shard
    }
    .refused();
    assert!(error.contains("n.ipynb"), "{error}");
}
