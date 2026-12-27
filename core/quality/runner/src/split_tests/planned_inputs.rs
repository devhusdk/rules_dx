use super::fixtures::{scratch_path, slashed};
use super::shard::{CLEAN, Shard, commands, exit, made_dirs, made_file, staged};
use super::tool_case::arguments;
use quality_exec::schema::{FILES, SCRATCH};
use serde_json::{Value, json};
use std::fs;

const LINT: Shard = Shard {
    capability: "lint",
    class: "",
    config: None,
    files: &[],
    id: "",
    tool_files: &[],
};

const ANSIBLE_LINT: Shard = Shard {
    class: "ansible",
    files: &[("site.yml", "---\n")],
    id: "ansible_lint",
    ..LINT
};

const SELENE: Shard = Shard {
    class: "lua",
    config: Some(("cfg/selene.toml", "std = \"lua53+lua54\"\n")),
    files: &[("a.lua", "x = 1\n")],
    id: "selene",
    tool_files: &[("dx-selene/lua54.yml", "std\n")],
    ..LINT
};

const EDITORCONFIG: &str = "${scratch}/.editorconfig";

#[test]
fn a_tool_without_a_bound_config_reads_the_one_the_plan_makes() {
    for (shard, flag) in [
        (
            Shard {
                class: "cmake",
                files: &[("CMakeLists.txt", "project(a)\n")],
                id: "cmakelint",
                ..LINT
            },
            "--config=",
        ),
        (
            Shard {
                class: "cloudformation",
                files: &[(
                    "infra/a.yaml",
                    "AWSTemplateFormatVersion: \"2010-09-09\"\nResources: {}\n",
                )],
                id: "cfn_lint",
                ..LINT
            },
            "",
        ),
    ] {
        let planned = shard.planned();
        let args = arguments(planned.check());
        let made = slashed(&planned.check().make_files[0].0);
        assert!(args.contains(&format!("{flag}{made}")), "{args:?}");
    }
}

#[test]
fn shfmt_and_fantomas_read_one_root_editorconfig_on_check_and_fix() {
    let shfmt = Shard {
        capability: "format",
        class: "shell",
        files: &[("a.sh", "x\n")],
        id: "shfmt",
        ..LINT
    };
    for (shard, wanted) in [
        (
            Shard {
                config: Some((
                    "core/quality/configs/shfmt/config.editorconfig",
                    "[*]\nindent_style = tab\n",
                )),
                ..shfmt
            },
            "root = true\n\n[*]\nindent_style = tab\n",
        ),
        (
            Shard {
                config: Some((".editorconfig", "[*]\nindent_size = 2\n")),
                ..shfmt
            },
            "root = true\n\n[*]\nindent_size = 2\n",
        ),
        (shfmt, "root = true\n\n"),
        (
            Shard {
                capability: "format",
                class: "fsharp",
                files: &[("a.fs", "let x = 1\n")],
                id: "fantomas",
                ..LINT
            },
            "root = true\n\n[*.{fs,fsi,fsx}]\nend_of_line = lf\n",
        ),
    ] {
        let planned = shard.planned();
        for command in [planned.check(), &planned.fix().command] {
            assert_eq!(made_file(command, EDITORCONFIG), wanted, "{}", shard.id);
        }
        assert!(
            !planned.tool_files().contains(&".editorconfig"),
            "{}",
            shard.id
        );
    }
}

#[test]
fn scalafmt_reads_the_dialect_of_the_user_then_of_the_target_then_of_the_shipped_config() {
    const USER: &str = "cfg/.scalafmt.conf";
    const SHIPPED: &str = "core/quality/configs/scalafmt/config.conf";
    const FETCHED: &str = "_external/rules_dx+/core/quality/configs/scalafmt/config.conf";
    for (rel, config, written) in [
        (
            USER,
            "runner.dialect = scala213\n",
            "runner.dialect = scala3\nrunner.dialect = scala213\n",
        ),
        (
            USER,
            "maxColumn = 90",
            "runner.dialect = scala3\nmaxColumn = 90",
        ),
        (
            USER,
            "\u{feff}maxColumn = 90\n",
            "\u{feff}runner.dialect = scala3\nmaxColumn = 90\n",
        ),
        (
            USER,
            "{\n  maxColumn = 90\n}\n",
            "{runner.dialect = scala3\n\n  maxColumn = 90\n}\n",
        ),
        (
            USER,
            "# {\n\n// b\r\n{ maxColumn = 90 }\n# after\n",
            "# {\n\n// b\r\n{runner.dialect = scala3\n maxColumn = 90 }\n# after\n",
        ),
        (
            SHIPPED,
            "runner.dialect = scala213\n",
            "runner.dialect = scala213\nrunner.dialect = scala3\n",
        ),
        (
            FETCHED,
            "runner.dialect = scala213\n",
            "runner.dialect = scala213\nrunner.dialect = scala3\n",
        ),
    ] {
        let planned = Shard {
            capability: "format",
            class: "scala",
            config: Some((rel, config)),
            files: &[("a.scala", "object A\n")],
            id: "scalafmt",
            ..LINT
        }
        .planned_with(|_, doc| {
            doc["tools"]["scalafmt"]["dialect"] = json!("scala3");
        });
        for command in [planned.check(), &planned.fix().command] {
            assert_eq!(made_file(command, &format!("{SCRATCH}/{rel}")), written);
        }
        assert!(!planned.tool_files().contains(&rel));
    }
}

#[test]
fn scalafix_drops_the_scala_2_rule_from_the_shipped_config_on_scala_3() {
    const USER: &str = "cfg/.scalafix.conf";
    const SHIPPED: &str = "core/quality/configs/scalafix/config.conf";
    const FETCHED: &str = "_external/rules_dx+/core/quality/configs/scalafix/config.conf";
    const RULES: &str = "rules = [\n  RemoveUnused\n  ExplicitResultTypes\n]\n";
    const SCALA3: [&str; 2] = ["--scala-version", "3.3.9"];
    const SOURCE3: [&str; 2] = ["--scalac-options", "-Xsource:3"];
    for (rel, args, dropped) in [
        (SHIPPED, SCALA3, true),
        (FETCHED, SCALA3, true),
        (USER, SCALA3, false),
        (SHIPPED, SOURCE3, false),
    ] {
        let planned = Shard {
            class: "scala",
            config: Some((rel, RULES)),
            files: &[("a.scala", "object A\n")],
            id: "scalafix",
            ..LINT
        }
        .planned_with(|_, doc| {
            doc["tools"]["scalafix"]["args"] = json!(args);
        });
        for command in [planned.check(), &planned.fix().command] {
            assert!(
                command.argv.windows(2).any(|pair| pair == args),
                "{rel}: {:?}",
                command.argv
            );
            if dropped {
                assert_eq!(
                    made_file(command, &format!("{SCRATCH}/{rel}")),
                    "rules = [\n  RemoveUnused\n]\n"
                );
            }
        }
        assert_eq!(planned.tool_files().contains(&rel), !dropped, "{rel}");
    }
}

#[test]
fn selene_reads_the_shipped_std_unless_the_user_ships_one() {
    assert_eq!(
        SELENE.planned().tool_files(),
        ["cfg/selene.toml", "lua54.yml"]
    );
    for (shipped, source, tool_file) in [
        (
            "lua54.yaml",
            &[("a.lua", "x = 1\n"), ("lua54.yaml", "std\n")],
            &[("lua54.yaml", "std\n"), ("dx-selene/lua54.yml", "std\n")],
        ),
        (
            "cfg/lua54.yml",
            &[("a.lua", "x = 1\n"), ("cfg/lua54.yml", "std\n")],
            &[("cfg/lua54.yml", "std\n"), ("dx-selene/lua54.yml", "std\n")],
        ),
        (
            "lua54.toml",
            &[("a.lua", "x = 1\n"), ("lua54.toml", "std\n")],
            &[("lua54.toml", "std\n"), ("dx-selene/lua54.yml", "std\n")],
        ),
    ] {
        let staged = Shard {
            tool_files: tool_file,
            ..SELENE
        };
        assert_eq!(
            staged.planned().tool_files(),
            ["cfg/selene.toml", shipped],
            "{shipped}"
        );
        let linted = Shard {
            files: source,
            ..SELENE
        };
        assert_eq!(
            linted.planned().tool_files(),
            ["cfg/selene.toml"],
            "{shipped}"
        );
    }
}

#[test]
fn bicep_reads_the_bound_config_with_its_cache_and_modules_in_the_scratch_home() {
    const MODULE: &str = "dx-bicep/home/.bicep/br/example/m$/main.json";
    for (capability, steps) in [("format", 2usize), ("lint", 1usize)] {
        let planned = Shard {
            capability,
            class: "bicep",
            config: Some(("bicepconfig.json", "{\"bound-marker\":1}")),
            files: &[("infra/a.bicep", "param name string\n")],
            id: "bicep",
            tool_files: &[(MODULE, "{}")],
        }
        .planned();
        assert_eq!(planned.steps().len(), steps, "{capability}");
        for command in commands(&planned.plan) {
            let config: Value =
                serde_json::from_str(made_file(command, "${scratch}/bicepconfig.json")).unwrap();
            assert_eq!(config.as_object().unwrap().len(), 2);
            assert_eq!(config["bound-marker"], 1i32);
            assert_eq!(
                slashed(config["cacheRootDirectory"].as_str().unwrap()),
                "${scratch_json}/dx-bicep/home/.bicep"
            );
            assert!(made_dirs(command).contains(&"${scratch}/dx-bicep/home".to_owned()));
        }
        assert_eq!(planned.tool_files(), [MODULE], "{capability}");
    }
}

#[test]
fn bicep_reads_a_config_that_is_not_utf8_as_the_bound_file() {
    let bound = "bicepconfig.json";
    let planned = Shard {
        class: "bicep",
        config: Some((bound, "")),
        files: &[("infra/a.bicep", "param name string\n")],
        id: "bicep",
        ..LINT
    }
    .planned_with(|root, _| {
        fs::write(root.join("tool").join(bound), [0xff, 0xfe, b'{', b'}']).unwrap();
    });
    assert_eq!(planned.check().make_files, []);
    assert_eq!(planned.tool_files(), [bound]);
}

#[test]
fn ansible_lint_searches_the_external_collections_it_was_given() {
    let flag = "--dx-collections-path";
    assert!(!arguments(ANSIBLE_LINT.planned().check()).contains(&flag.to_owned()));
    let planned = Shard {
        tool_files: &[
            (
                "_external/dx_hub/ansible_collections/dxtest/tiny/MANIFEST.json",
                "{}",
            ),
            (
                "_external/dx_hub/ansible_collections/dxtest/tiny/plugins/modules/hello.py",
                "{}",
            ),
        ],
        ..ANSIBLE_LINT
    }
    .planned();
    for command in [planned.check(), &planned.fix().command] {
        assert_eq!(
            arguments(command)[..2],
            [flag, "${scratch}/_external/dx_hub"]
        );
    }
}

#[test]
fn lychee_goes_online_only_when_the_request_sets_the_env() {
    let shard = Shard {
        class: "markdown",
        files: &[("docs/a.md", "fine\n")],
        id: "lychee",
        ..LINT
    };
    let offline = "--offline".to_owned();
    assert!(arguments(shard.planned().check()).contains(&offline));
    let online = shard.planned_with(|_, doc| {
        doc["tools"]["lychee"]["env"] = json!([{"key": "DX_LINT_ONLINE", "value": "1"}]);
    });
    assert!(!arguments(online.check()).contains(&offline));
}

#[test]
fn lychee_resolves_from_the_site_root_that_the_request_names() {
    let shard = Shard {
        class: "html",
        files: &[("site/a.html", "fine\n")],
        id: "lychee",
        ..LINT
    };
    let rooted = |root: &str| {
        let planned = shard.planned_with(|_, doc| {
            doc["tools"]["lychee"]["env"] = json!([{"key": "DX_SITE_ROOT", "value": root}]);
        });
        let found = arguments(planned.check());
        found
            .iter()
            .position(|arg| arg == "--root-dir")
            .map(|flag| found[flag + 1].clone())
    };
    assert_eq!(rooted("site"), Some("${scratch}/site".to_owned()));
    assert_eq!(rooted("."), Some("${scratch}".to_owned()));
    assert_eq!(rooted(""), None);
}

#[test]
fn lychee_reads_a_made_page_for_rst_and_asciidoc() {
    let shard = Shard {
        class: "rst",
        files: &[
            ("docs/a.rst", "`x <gone.rst>`_\n"),
            ("docs/b.adoc", "= B\n\nlink:gone.pdf[]\n"),
            ("docs/c.md", "[x](gone.md)\n"),
        ],
        id: "lychee",
        ..LINT
    };
    let planned = shard.planned();
    let check = planned.check();
    let made = |path: &str, text: &str| (format!("${{scratch}}/{path}"), text.to_owned());
    let planned_files: Vec<_> = check
        .make_files
        .iter()
        .map(|(path, text)| (slashed(path), text.clone()))
        .collect();
    assert_eq!(
        planned_files,
        [
            made("docs/a.rst.dx-links.html", "<a href=\"gone.rst\"></a>\n"),
            made("docs/b.adoc.dx-links.html", "<a href=\"gone.pdf\"></a>\n"),
            made(
                "dx-lychee-files.txt",
                "${scratch}/docs/a.rst.dx-links.html\n${scratch}/docs/b.adoc.dx-links.html\n${scratch}/docs/c.md\n",
            ),
        ]
    );
    let args = arguments(check);
    assert!(!args.contains(&"${files}".to_owned()), "{args:?}");
    assert!(
        args.contains(&"--fallback-extensions".to_owned()),
        "{args:?}"
    );
    let own = Shard {
        config: Some(("lychee.toml", "fallback_extensions = [\"md\"]\n")),
        ..shard
    }
    .planned();
    assert!(!arguments(own.check()).contains(&"--fallback-extensions".to_owned()));
}

#[test]
fn a_fix_is_unsafe_only_when_the_request_asks_for_it() {
    let rubocop = Shard {
        class: "ruby",
        files: &[("a.rb", "x = 1\n")],
        id: "rubocop",
        ..LINT
    };
    let biome = Shard {
        class: "javascript",
        config: Some(("cfg/biome.json", "{}")),
        files: &[("src/a.js", "let a = 1;\n")],
        id: "biome",
        ..LINT
    };
    let ruff = Shard {
        class: "python",
        files: &[("a.py", "x = 1\n")],
        id: "ruff",
        ..LINT
    };
    for (shard, unsafe_flags) in [
        (ruff, ["--fix", "--unsafe-fixes"]),
        (ANSIBLE_LINT, ["--fix=all", "--fix=all"]),
        (biome, ["--write", "--unsafe"]),
        (rubocop, ["--autocorrect-all", "--autocorrect-all"]),
    ] {
        let safe = arguments(&shard.planned().fix().command);
        assert!(
            !safe.contains(&unsafe_flags[1].to_owned()),
            "{}: {safe:?}",
            shard.id
        );
        let planned = shard.planned_with(|_, doc| doc["unsafe_fixes"] = json!(true));
        let args = arguments(&planned.fix().command);
        for flag in unsafe_flags {
            assert!(args.contains(&flag.to_owned()), "{}: {args:?}", shard.id);
        }
    }
}

#[test]
fn a_format_stage_takes_all_its_files_in_one_check_and_one_fix() {
    let shard = Shard {
        capability: "format",
        class: "rust",
        config: Some(("rustfmt.toml", "")),
        files: &[
            ("src/a.rs", "x\n"),
            ("src/b.rs", "x  \n"),
            ("src/c.rs", "x\n"),
        ],
        id: "rustfmt",
        ..LINT
    };
    let planned = shard.planned_with(|_, doc| doc["tools"]["rustfmt"]["edition"] = json!("2024"));
    let names: Vec<String> = shard.files.iter().map(|file| file.0.to_owned()).collect();
    assert_eq!(planned.batches(), [(0, names)]);
    let fix = planned.fix();
    assert!(fix.command.argv.contains(&FILES.to_owned()));
    assert_eq!(fix.groups, []);
    let fixed = planned
        .settled(
            &[exit(1, "Diff in ${scratch}/src/b.rs:1:\n-x  \n+x\n", "")],
            &[("src/b.rs", "x\n")],
            &[CLEAN],
        )
        .unwrap();
    let rewritten: Vec<&str> = fixed
        .replacements
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(rewritten, ["src/b.rs"]);
}

#[test]
fn a_tool_has_no_fix_for_a_capability_it_only_reports_on() {
    let vale = Shard {
        class: "markdown",
        config: Some((".vale.ini", "")),
        files: &[("a.md", "a  \n")],
        id: "vale",
        ..LINT
    };
    let shfmt = Shard {
        capability: "typecheck",
        class: "shell",
        files: &[("a.sh", "a  \n")],
        id: "shfmt",
        ..LINT
    };
    let prettier = Shard {
        class: "typescript",
        files: &[("web/a.ts", "a  \n")],
        id: "prettier",
        ..LINT
    };
    for shard in [prettier, vale] {
        for stage in &shard.planned().plan.stages {
            assert!(stage.fix.is_none(), "{}", shard.id);
        }
    }
    let error = shfmt.refused();
    assert!(error.contains("has no split plan"), "{error}");
}

#[test]
fn qmllint_reads_its_settings_beside_each_source_and_the_roots_the_modules_declare() {
    let shard = Shard {
        class: "qml",
        config: Some(("cfg/qmllint.ini", "[General]\n")),
        files: &[
            ("app/Main.qml", "Item {}\n"),
            ("app/Side.qml", "Item {}\n"),
            ("top/Top.qml", "Item {}\n"),
        ],
        id: "qmllint",
        ..LINT
    };
    let planned = shard.planned_with(|root, doc| {
        doc["resolves"] = staged(
            root,
            &[
                ("mods/Foo/qmldir", "module Foo\nBar 1.0 Bar.qml\n"),
                ("libs/Acme/Ui/qmldir", "# comment\nmodule Acme.Ui\n"),
                ("plain/qmldir", "Thing 1.0 Thing.qml\n"),
                ("elsewhere/qmldir", "module Foo.Bar\n"),
                ("app/qmldir", "module App\n"),
            ],
        );
    });
    let command = planned.check();
    let roots: Vec<&str> = command
        .argv
        .iter()
        .zip(command.argv.iter().skip(1))
        .filter(|pair| pair.0 == "-I")
        .map(|pair| pair.1.as_str())
        .collect();
    assert_eq!(
        roots,
        [scratch_path(SCRATCH, "mods"), scratch_path(SCRATCH, "libs")]
    );
    let copies = ["app/.qmllint.ini", "top/.qmllint.ini"].map(|target| {
        (
            scratch_path(SCRATCH, "cfg/qmllint.ini"),
            scratch_path(SCRATCH, target),
        )
    });
    assert_eq!(command.make_copies, copies);
}
