#[cfg(test)]
mod tests {
    use core::time::Duration;
    use dx_testing::{env_file, path_text, run_command, write};
    use quality_adapter::parsers::sarif::parse_sarif;
    use quality_commands::commands::ast_grep_check;
    use quality_finding::ColumnEncoding;
    use std::process::Command;

    struct Case {
        name: &'static str,
        text: &'static str,
        want: &'static [(u64, &'static str)],
    }

    const CASES: &[Case] = &[
        Case {
            name: "noqa.py",
            text: "x = 1  # noqa: E501\n",
            want: &[(1, "ruff_suppression")],
        },
        Case {
            name: "string.py",
            text: "s = \"# noqa\"\n# a plain note\n",
            want: &[],
        },
        Case {
            name: "stub.pyi",
            text: "def f() -> int: ...  # noqa\n",
            want: &[(1, "ruff_suppression")],
        },
        Case {
            name: "cop.rb",
            text: "x = 1 # rubocop:disable Style/Foo\n",
            want: &[(1, "rubocop_suppression")],
        },
        Case {
            name: "both.ts",
            text: "// eslint-disable-next-line\nconst a = 1;\n/* biome-ignore lint: x */\nconst b = 2;\n",
            want: &[(1, "eslint_suppression"), (3, "biome_suppression")],
        },
        Case {
            name: "view.tsx",
            text: "const a = <b />; // eslint-disable-line\n",
            want: &[(1, "eslint_suppression")],
        },
        Case {
            name: "plain.mjs",
            text: "const a = \"eslint-disable\";\n",
            want: &[],
        },
        Case {
            name: "style.css",
            text: "a { color: red; } /* stylelint-disable */\n",
            want: &[(1, "stylelint_suppression")],
        },
        Case {
            name: "data.json",
            text: "{\n  // biome-ignore lint: x\n  \"a\": 1\n}\n",
            want: &[(2, "biome_suppression")],
        },
        Case {
            name: "page.vue",
            text: "<!-- eslint-disable -->\n<template></template>\n",
            want: &[],
        },
    ];

    #[test]
    fn the_pack_flags_each_suppression_comment_and_nothing_else() {
        let ast_grep = env_file("AST_GREP");
        let pack = env_file("PACK");
        let scratch = dx_test_scratch::tempdir("dx-ast-grep-pack-");
        for Case { name, text, want } in CASES {
            let file = scratch.path().join(name);
            write(&file, text);
            let shown = path_text(&file);
            let invocation = ast_grep_check(&ast_grep, &[file.as_path()], &pack);
            let (program, args) = invocation.argv.split_first().expect("program");
            let out = run_command(
                Command::new(program).args(args).current_dir(scratch.path()),
                Duration::from_secs(60),
            )
            .expect("run ast-grep");
            let code = out.status.code();
            assert_eq!(code, Some(i32::from(!want.is_empty())), "{name}: {out:?}");
            let found = parse_sarif(
                "ast_grep",
                out.stdout.as_bytes(),
                code,
                &[&shown],
                ColumnEncoding::Scalars,
            )
            .unwrap_or_else(|error| panic!("{name}: ast-grep SARIF does not parse: {error:?}"));
            let mut got: Vec<(u64, &str)> = found
                .iter()
                .map(|hit| (hit.finding.start.line, hit.finding.rule_id.as_str()))
                .collect();
            got.sort_unstable();
            assert_eq!(got, *want, "{name}");
        }
    }
}
