use super::{BIN, argv_strings, assert_argv, assert_order};
use crate::commands::{
    CHKTEX_FORMAT, PERLCRITIC_FORMAT, PKL_CHECK_EXPRESSION, YamlfmtDefaults, asciidoctor_check,
    bicep_format_check, bicep_format_fix, bicep_lint_check, buf_breaking_check, buf_build_check,
    buf_format_check, buf_format_fix, buf_lint_check, chktex_check, cue_check, cue_fix, cue_vet,
    dart_analyze, dart_format_check, dart_format_fix, dart_summary_analyze, djlint_check,
    djlint_format_check, djlint_format_fix, docstrfmt_check, docstrfmt_fix, elvis_check,
    erlfmt_check, erlfmt_fix, fortitude_check, gersemi_check, gersemi_fix, jsonnet_lint_check,
    jsonnetfmt_check, jsonnetfmt_fix, julia_format_check, julia_format_fix, latexindent_check,
    latexindent_fix, mbake_check, mbake_fix, mix_format_check, mix_format_fix, modfmt_check,
    modfmt_fix, nixfmt_check, nixfmt_fix, opa_check, opa_fmt_check, opa_fmt_fix, ormolu_check,
    ormolu_fix, perlcritic_check, perltidy_check, perltidy_fix, pkl_check, pkl_eval, pkl_fix,
    pkl_lsp_check, qmlformat_check, qmlformat_fix, qmllint_check, regal_lint, rubocop_format_check,
    rubocop_format_fix, rubocop_lint_fix, selene_check, shfmt_check, shfmt_fix, stylua_check,
    stylua_fix, swift_format_check, swift_format_fix, swift_lint, swiftlint, terraform_check,
    terraform_fix, tinymist_lint, topiary_check, topiary_fix, typstyle_check, typstyle_fix,
    xml_check, yamlfmt_check, yamlfmt_fix, yamllint_check, zanuda_check, zig_ast_check,
    zig_fmt_check, zig_fmt_fix,
};
use std::path::Path;

#[test]
fn structured_checks_encode_pinned_shapes() {
    let proto = Path::new("/scratch/proto/hello.proto");
    let root = Path::new("/scratch");
    let second = Path::new("/scratch/common/types.proto");
    let lint = buf_lint_check(Path::new(BIN), &[proto, second], root, None);
    assert_argv(
        &lint,
        &["lint", "--error-format=json"],
        &[
            ("--path", "/scratch/proto/hello.proto"),
            ("--path", "/scratch/common/types.proto"),
        ],
    );
    assert_eq!(lint.cwd_rel, "");
    let build = buf_build_check(
        Path::new(BIN),
        &[proto],
        root,
        None,
        Path::new("/scratch/.dx-buf-out/image.binpb"),
    );
    assert_argv(
        &build,
        &["build", "--error-format=json"],
        &[
            ("-o", "/scratch/.dx-buf-out/image.binpb"),
            ("--path", "/scratch/proto/hello.proto"),
        ],
    );
    let base = Path::new("/tmp/base.binpb");
    let original = Path::new("proto/hello.proto");
    let breaking = buf_breaking_check(Path::new(BIN), base, &[original], root, None);
    assert_argv(
        &breaking,
        &["breaking", "--error-format=json"],
        &[
            ("--against", "/tmp/base.binpb"),
            ("--exclude-path", "proto/hello.proto"),
        ],
    );
    let config = Path::new("/scratch/buf.yaml");
    let check = buf_format_check(Path::new(BIN), &[proto], root, Some(config));
    assert_argv(
        &check,
        &["format"],
        &[
            ("--config", "/scratch/buf.yaml"),
            ("--path", "/scratch/proto/hello.proto"),
        ],
    );
}

#[test]
fn structured_checks_encode_pinned_shapes_part2() {
    let proto = Path::new("/scratch/proto/hello.proto");
    let root = Path::new("/scratch");
    let fix = buf_format_fix(Path::new(BIN), &[proto], root);
    assert_argv(
        &fix,
        &["format", "--write"],
        &[("--path", "/scratch/proto/hello.proto")],
    );
    let qml = Path::new("/scratch/qml/Main.qml");
    let check = qmlformat_check(Path::new(BIN), &[qml], None);
    assert_argv(&check, &["/scratch/qml/Main.qml"], &[]);
    let qml_fix = qmlformat_fix(Path::new(BIN), &[qml], None);
    assert_argv(&qml_fix, &["-i"], &[]);
    let config = Path::new("/scratch/qml/.qmlformat.ini");
    let qml_check_bound = qmlformat_check(Path::new(BIN), &[qml], Some(config));
    assert_argv(
        &qml_check_bound,
        &[],
        &[("-s", "/scratch/qml/.qmlformat.ini")],
    );
    let lint = qmllint_check(Path::new(BIN), &[qml], &[], true);
    assert_argv(&lint, &[], &[("-W", "0"), ("--json", "-")]);
    let isolated = qmllint_check(
        Path::new(BIN),
        &[qml],
        &[Path::new("/scratch/mod"), Path::new("/scratch/lib")],
        false,
    );
    assert_argv(
        &isolated,
        &["--ignore-settings"],
        &[
            ("--json", "-"),
            ("-W", "0"),
            ("-I", "/scratch/mod"),
            ("-I", "/scratch/lib"),
        ],
    );
}

#[test]
fn cue_vet_is_non_concrete_and_runs_from_the_module_root() {
    let file = Path::new("/scratch/app/main.cue");
    let inv = cue_vet(Path::new(BIN), &[file], "app");
    assert_eq!(inv.cwd_rel, "app");
    assert_argv(&inv, &["vet", "-c=false", "-E"], &[]);
}

#[test]
fn pkl_eval_is_offline_sealed_and_per_module() {
    let module = Path::new("/scratch/app/main.pkl");
    let root = Path::new("/scratch");
    let inv = pkl_eval(Path::new(BIN), module, root);
    assert_eq!(inv.cwd_rel, "");
    assert_argv(
        &inv,
        &["eval", "--no-cache", "--no-project"],
        &[
            ("--allowed-modules", "pkl:,file:,repl:"),
            ("--allowed-resources", "prop:,env:,file:"),
            ("--root-dir", "/scratch"),
            ("-x", &PKL_CHECK_EXPRESSION.replace('\\', "/")),
        ],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags() {
    let cue_file = Path::new("/scratch/Sample.cue");
    assert_argv(
        &cue_check(Path::new(BIN), &[cue_file]),
        &["fmt", "--check", "--diff"],
        &[],
    );
    assert_argv(&cue_fix(Path::new(BIN), &[cue_file]), &["fmt"], &[]);
    let mod_file = Path::new("/scratch/go.mod");
    assert_argv(
        &modfmt_check(Path::new(BIN), &[mod_file]),
        &["-c", "-l"],
        &[],
    );
    assert_argv(&modfmt_fix(Path::new(BIN), &[mod_file]), &["-w"], &[]);
    let tf = Path::new("/scratch/main.tf");
    assert_argv(
        &terraform_check(Path::new(BIN), &[tf]),
        &["fmt", "-check"],
        &[],
    );
    assert_argv(&terraform_fix(Path::new(BIN), &[tf]), &["fmt"], &[]);
    let sh = Path::new("/scratch/run.sh");
    assert_argv(&shfmt_check(Path::new(BIN), &[sh]), &["-d"], &[]);
    assert_argv(&shfmt_fix(Path::new(BIN), &[sh]), &["-w"], &[]);
    let rb = Path::new("/scratch/Sample.rb");
    assert_argv(
        &rubocop_format_check(Path::new(BIN), &[rb], None),
        &["--display-only-correctable", "--force-exclusion"],
        &[
            ("--format", "json"),
            ("--cache", "false"),
            ("--only", "Layout"),
        ],
    );
    assert_argv(
        &rubocop_format_fix(Path::new(BIN), &[rb], None),
        &["--fix-layout", "--force-exclusion"],
        &[("--cache", "false")],
    );
    for (unsafe_fixes, flag, except) in [
        (
            false,
            "--autocorrect",
            "Layout,Lint/ScriptPermission,Style/ArgumentsForwarding",
        ),
        (true, "--autocorrect-all", "Layout,Lint/ScriptPermission"),
    ] {
        assert_argv(
            &rubocop_lint_fix(Path::new(BIN), &[rb], None, unsafe_fixes),
            &[flag, "--force-exclusion"],
            &[("--cache", "false"), ("--except", except)],
        );
    }
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part2() {
    let rb = Path::new("/scratch/Sample.rb");
    assert_argv(
        &rubocop_format_fix(
            Path::new(BIN),
            &[rb],
            Some(Path::new("/scratch/rubocop.yml")),
        ),
        &["--fix-layout"],
        &[("--cache", "false"), ("--config", "/scratch/rubocop.yml")],
    );
    let cmake = Path::new("/scratch/CMakeLists.txt");
    let gersemi_config = Path::new("/scratch/.gersemirc");
    assert_argv(
        &gersemi_check(Path::new(BIN), &[cmake], gersemi_config),
        &["--check", "--diff", "--no-cache", "--"],
        &[("-w", "1"), ("--config", "/scratch/.gersemirc")],
    );
    assert_argv(
        &gersemi_fix(Path::new(BIN), &[cmake], gersemi_config),
        &["-i", "--no-cache", "--"],
        &[("-w", "1"), ("--config", "/scratch/.gersemirc")],
    );
    let make = Path::new("/scratch/Makefile");
    let mbake_config = Path::new("/scratch/.bake.toml");
    assert_argv(
        &mbake_check(Path::new(BIN), &[make], mbake_config),
        &["format", "--check"],
        &[("--config", "/scratch/.bake.toml")],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part3() {
    let make = Path::new("/scratch/Makefile");
    let mbake_config = Path::new("/scratch/.bake.toml");
    assert_argv(
        &mbake_fix(Path::new(BIN), &[make], mbake_config),
        &["format"],
        &[("--config", "/scratch/.bake.toml")],
    );
    let rst = Path::new("/scratch/index.rst");
    let docstrfmt_config = Path::new("/scratch/docstrfmt.toml");
    assert_argv(
        &docstrfmt_check(Path::new(BIN), &[rst], docstrfmt_config),
        &["--check", "--ignore-cache"],
        &[
            ("--exclude", "**/.dx-never"),
            ("--pyproject-config", "/scratch/docstrfmt.toml"),
        ],
    );
    assert_argv(
        &docstrfmt_fix(Path::new(BIN), &[rst], docstrfmt_config),
        &["--ignore-cache"],
        &[
            ("--exclude", "**/.dx-never"),
            ("--pyproject-config", "/scratch/docstrfmt.toml"),
        ],
    );
    let lua = Path::new("/scratch/sample.lua");
    let selene_flags = ["--display-style=json2", "--no-exclude"];
    assert_argv(
        &selene_check(Path::new(BIN), &[lua], None),
        &selene_flags,
        &[],
    );
    assert_argv(
        &selene_check(
            Path::new(BIN),
            &[lua],
            Some(Path::new("/scratch/selene.toml")),
        ),
        &selene_flags,
        &[("--config", "/scratch/selene.toml")],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part4() {
    let lua = Path::new("/scratch/sample.lua");
    let zanuda = zanuda_check(
        Path::new(BIN),
        Path::new("/scratch/dx-zanuda/list.tsv"),
        Path::new("/scratch/dx-zanuda/out.jsonl"),
        &["if_bool"],
    );
    assert_argv(
        &zanuda,
        &[
            "-no-top_file_license",
            "-no-check-filesystem",
            "-with-no_toplevel_eval",
            "-no-if_bool",
        ],
        &[
            ("-cmt-list", "/scratch/dx-zanuda/list.tsv"),
            ("-ordjsonl", "/scratch/dx-zanuda/out.jsonl"),
        ],
    );
    assert_eq!(zanuda.cwd_rel, "");
    let stylua_config = Path::new("/scratch/stylua.toml");
    assert_argv(
        &stylua_check(Path::new(BIN), &[lua], None),
        &["--no-editorconfig", "--check", "--output-format=json"],
        &[],
    );
    assert_argv(
        &stylua_check(Path::new(BIN), &[lua], Some(stylua_config)),
        &["--no-editorconfig", "--check", "--output-format=json"],
        &[("--config-path", "/scratch/stylua.toml")],
    );
    assert_argv(
        &stylua_fix(Path::new(BIN), &[lua], None),
        &["--no-editorconfig"],
        &[],
    );
    assert_argv(
        &stylua_fix(Path::new(BIN), &[lua], Some(stylua_config)),
        &["--no-editorconfig"],
        &[("--config-path", "/scratch/stylua.toml")],
    );
    let topiary_files = [Path::new("/scratch/a.ml"), Path::new("/scratch/b.mli")];
    assert_argv(
        &topiary_check(Path::new(BIN), &topiary_files),
        &["/scratch/a.ml"],
        &[],
    );
    assert_argv(
        &topiary_fix(Path::new(BIN), &topiary_files),
        &["--write"],
        &[],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part5() {
    assert_argv(
        &fortitude_check(
            Path::new(BIN),
            &[Path::new("/scratch/a.f90"), Path::new("/scratch/b.F90")],
            None,
            "",
        ),
        &["check", "--isolated", "--no-respect-gitignore"],
        &[("--output-format", "json")],
    );
    assert_argv(
        &fortitude_check(
            Path::new(BIN),
            &[Path::new("/scratch/a.f90")],
            Some(Path::new("/scratch/cfg/fortitude.toml")),
            "cfg",
        ),
        &["check", "--no-respect-gitignore"],
        &[
            ("--config", "/scratch/cfg/fortitude.toml"),
            ("--output-format", "json"),
        ],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part6() {
    assert_argv(
        &xml_check(
            Path::new(BIN),
            &[Path::new("/scratch/a.xml"), Path::new("/scratch/b.xml")],
        ),
        &["/scratch/a.xml"],
        &[("/scratch/a.xml", "/scratch/b.xml")],
    );
    assert_argv(
        &asciidoctor_check(Path::new(BIN), &[Path::new("/scratch/guide.adoc")]),
        &[
            "--out-file=-",
            "--failure-level=WARN",
            "--safe-mode=secure",
            "/scratch/guide.adoc",
        ],
        &[],
    );
    assert_argv(
        &tinymist_lint(
            Path::new(BIN),
            Path::new("/scratch"),
            Path::new("/scratch/a.typ"),
        ),
        &["lint", "--ignore-system-fonts"],
        &[("--root", "/scratch"), ("--diagnostic-format", "short")],
    );
    let classpath = dx_testing::path_value(["/pins/pkl-lsp.jar", "/pins/natives.jar"]);
    let classpath = classpath.to_str().unwrap();
    assert_argv(
        &pkl_lsp_check(
            Path::new(BIN),
            Path::new("/jdk/bin/java"),
            Path::new("/pins/pkl-lsp.jar"),
            Path::new("/pins/natives.jar"),
            Path::new("/scratch/home"),
            &[Path::new("/scratch/a.pkl")],
        )
        .unwrap(),
        &[
            "lsp_check",
            "--",
            "/jdk/bin/java",
            "-Duser.home=/scratch/home",
            "--enable-native-access=ALL-UNNAMED",
            "org.pkl.lsp.cli.Main",
        ],
        &[("--language-id", "pkl"), ("-cp", classpath)],
    );
    let jsonnet = Path::new("/scratch/Sample.jsonnet");
    assert_argv(
        &jsonnet_lint_check(Path::new(BIN), &[jsonnet]),
        &["/scratch/Sample.jsonnet"],
        &[],
    );
    assert_argv(
        &jsonnetfmt_check(Path::new(BIN), &[jsonnet]),
        &["--test"],
        &[],
    );
    assert_argv(&jsonnetfmt_fix(Path::new(BIN), &[jsonnet]), &["-i"], &[]);
    let typst = Path::new("/scratch/sample.typ");
    assert_argv(&typstyle_check(Path::new(BIN), &[typst]), &["--check"], &[]);
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part7() {
    let typst = Path::new("/scratch/sample.typ");
    assert_argv(&typstyle_fix(Path::new(BIN), &[typst]), &["-i"], &[]);
    let tex = Path::new("/scratch/doc/sample.tex");
    assert_argv(
        &chktex_check(Path::new(BIN), tex),
        &["-I0", "-n44"],
        &[("-S", "TabSize=1"), ("-f", CHKTEX_FORMAT)],
    );
    let cruft = Path::new("/scratch/.latexindent");
    assert_argv(
        &latexindent_check(Path::new(BIN), tex, cruft, None),
        &[
            "-k",
            "-g=/scratch/.latexindent/indent.log",
            "-c=/scratch/.latexindent/",
        ],
        &[],
    );
    assert_argv(
        &latexindent_fix(
            Path::new(BIN),
            tex,
            cruft,
            Some(Path::new("/scratch/cfg.yaml")),
        ),
        &[
            "-w",
            "-g=/scratch/.latexindent/indent.log",
            "-c=/scratch/.latexindent/",
            "-l=/scratch/cfg.yaml",
        ],
        &[],
    );
    let dart = Path::new("/scratch/lib/a.dart");
    assert_argv(
        &dart_format_check(Path::new(BIN), &[dart]),
        &["--output=none", "--set-exit-if-changed"],
        &[],
    );
    assert_argv(
        &dart_format_fix(Path::new(BIN), &[dart]),
        &["--output=write"],
        &[],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part8() {
    let dart = Path::new("/scratch/lib/a.dart");
    assert_argv(
        &dart_analyze(
            Path::new(BIN),
            Path::new("/scratch/.dx-dart-analysis"),
            Path::new("/scratch/analysis_options.yaml"),
            &[dart],
        ),
        &["--format=json", "--cache=/scratch/.dx-dart-analysis"],
        &[],
    );
    assert_eq!(
        argv_strings(&dart_summary_analyze(
            Path::new(BIN),
            Path::new("/scratch"),
            Path::new("/scratch/.dx-dart-summaries"),
            Path::new("/scratch/.dx-dart-report.json"),
            Path::new("/scratch/analysis_options.yaml"),
            &[dart],
        )),
        [
            BIN,
            "analyze",
            "--project",
            "/scratch",
            "@/scratch/.dx-dart-summaries",
            "--json",
            "/scratch/.dx-dart-report.json",
            "--",
            "/scratch/analysis_options.yaml",
            "/scratch/lib/a.dart",
        ],
    );
    let zig = Path::new("/scratch/sample.zig");
    assert_argv(&zig_ast_check(Path::new(BIN), zig), &["ast-check"], &[]);
    assert_argv(
        &zig_fmt_check(Path::new(BIN), &[zig]),
        &["fmt", "--check"],
        &[],
    );
    assert_argv(&zig_fmt_fix(Path::new(BIN), &[zig]), &["fmt"], &[]);
    let perl = Path::new("/scratch/sample.pl");
    let perl_format = dx_path_core::posix_str(PERLCRITIC_FORMAT);
    assert_argv(
        &perlcritic_check(
            Path::new(BIN),
            &[perl],
            Path::new("/scratch/strict.perlcriticrc"),
        ),
        &[],
        &[
            ("--profile", "/scratch/strict.perlcriticrc"),
            ("--verbose", perl_format.as_str()),
        ],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part9() {
    let julia = Path::new("/scratch/sample.jl");
    assert_argv(
        &julia_format_check(Path::new(BIN), &[julia]),
        &["--check"],
        &[],
    );
    assert_argv(
        &julia_format_fix(Path::new(BIN), &[julia]),
        &["--apply"],
        &[],
    );
    let pm = Path::new("/scratch/sample.pm");
    assert_argv(
        &perltidy_check(Path::new(BIN), pm, None),
        &[
            "--noprofile",
            "--standard-output",
            "--standard-error-output",
            "--output-line-ending=unix",
        ],
        &[],
    );
    assert_argv(
        &perltidy_fix(Path::new(BIN), &[pm], None),
        &[
            "--noprofile",
            "-nst",
            "-b",
            "-bext=/",
            "--standard-error-output",
            "--output-line-ending=unix",
        ],
        &[],
    );
    let swift = Path::new("/scratch/sample.swift");
    assert_argv(
        &swift_format_check(Path::new(BIN), swift, None),
        &["format"],
        &[],
    );
    assert_argv(
        &swift_format_fix(Path::new(BIN), &[swift], None),
        &["format", "--in-place"],
        &[],
    );
    assert_argv(
        &swift_lint(Path::new(BIN), &[swift], None),
        &["lint", "--strict"],
        &[],
    );
    let swift_config = Some(Path::new("/scratch/.swift-format"));
    assert_argv(
        &swift_format_check(Path::new(BIN), swift, swift_config),
        &["format"],
        &[("--configuration", "/scratch/.swift-format")],
    );
    assert_argv(
        &swift_format_fix(Path::new(BIN), &[swift], swift_config),
        &["format", "--in-place"],
        &[("--configuration", "/scratch/.swift-format")],
    );
}

#[test]
fn swiftlint_reports_json_without_sourcekit_or_a_cache() {
    let files = [Path::new("/scratch/a.swift"), Path::new("/scratch/b.swift")];
    let config = Path::new("/scratch/bound/swiftlint.yml");
    for bound in [None, Some(config)] {
        let invocation = swiftlint(Path::new(BIN), &files, bound);
        assert_argv(
            &invocation,
            &["lint", "--strict", "--no-cache", "--disable-sourcekit"],
            &[("--reporter", "json")],
        );
        assert_eq!(
            argv_strings(&invocation).contains(&"--config".to_owned()),
            bound.is_some()
        );
    }
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part10() {
    let swift = Path::new("/scratch/sample.swift");
    let swift_config = Some(Path::new("/scratch/.swift-format"));
    assert_argv(
        &swift_lint(Path::new(BIN), &[swift], swift_config),
        &["lint", "--strict"],
        &[("--configuration", "/scratch/.swift-format")],
    );
    let erl = Path::new("/scratch/sample.erl");
    assert_argv(&erlfmt_check(Path::new(BIN), &[erl]), &["--check"], &[]);
    assert_argv(&erlfmt_fix(Path::new(BIN), &[erl]), &["--write"], &[]);
    assert_argv(
        &elvis_check(
            Path::new(BIN),
            &[Path::new("src/sample.erl")],
            Path::new("/scratch/elvis.config"),
        ),
        &["rock"],
        &[
            ("--config", "/scratch/elvis.config"),
            ("--output-format", "parsable"),
        ],
    );
    let ex = Path::new("/scratch/sample.ex");
    assert_argv(
        &mix_format_check(Path::new(BIN), &[ex], Some(Path::new("/scratch/f.exs"))),
        &["--check-formatted"],
        &[("--dot-formatter", "/scratch/f.exs")],
    );
    assert_argv(
        &mix_format_fix(Path::new(BIN), &[ex], None),
        &["/scratch/sample.ex"],
        &[],
    );
    let nix = Path::new("/scratch/sample.nix");
    let other = Path::new("/scratch/other.nix");
    assert_argv(
        &nixfmt_check(Path::new(BIN), &[nix, other]),
        &["--check"],
        &[],
    );
    assert_argv(
        &nixfmt_fix(Path::new(BIN), &[nix, other]),
        &["/scratch/sample.nix"],
        &[],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part11() {
    let hs = Path::new("/scratch/Sample.hs");
    assert_argv(
        &ormolu_check(Path::new(BIN), &[hs]),
        &["--no-cabal", "--no-dot-ormolu"],
        &[("--mode", "check")],
    );
    assert_argv(
        &ormolu_fix(Path::new(BIN), &[hs]),
        &["--no-cabal", "--no-dot-ormolu"],
        &[("--mode", "inplace")],
    );
    let pkl = Path::new("/scratch/Sample.pkl");
    assert_argv(
        &pkl_check(Path::new(BIN), &[pkl]),
        &["format", "--diff-name-only"],
        &[],
    );
    assert_argv(&pkl_fix(Path::new(BIN), &[pkl]), &["format", "-w"], &[]);
    let bicep = Path::new("/scratch/main.bicep");
    assert_argv(
        &bicep_format_check(Path::new(BIN), bicep),
        &["format", "--stdout"],
        &[("--newline-kind", "LF")],
    );
    assert_argv(
        &bicep_format_fix(Path::new(BIN), bicep),
        &["format"],
        &[("--newline-kind", "LF")],
    );
    assert_argv(
        &bicep_lint_check(Path::new(BIN), bicep),
        &["lint", "--no-restore"],
        &[("--diagnostics-format", "sarif")],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part12() {
    let rego = Path::new("/scratch/policy/a.rego");
    assert_argv(&opa_fmt_check(Path::new(BIN), &[], rego), &["fmt"], &[]);
    assert_argv(&opa_fmt_fix(Path::new(BIN), &[], rego), &["fmt", "-w"], &[]);
    assert_argv(
        &regal_lint(
            Path::new(BIN),
            &[],
            &[Path::new("policy/a.rego")],
            Path::new("/scratch/.regal/config.yaml"),
        ),
        &["lint", "--"],
        &[
            ("--format", "json"),
            ("--fail-level", "warning"),
            ("--config-file", "/scratch/.regal/config.yaml"),
        ],
    );
    assert_argv(
        &opa_check(Path::new(BIN), &[], &[rego]),
        &["check", "--strict", "--max-errors=-1"],
        &[("--format", "json")],
    );
    let v0 = ["--v0-compatible".to_owned()];
    assert_argv(
        &opa_fmt_check(Path::new(BIN), &v0, rego),
        &["fmt", "--v0-compatible"],
        &[],
    );
    assert_argv(
        &opa_check(Path::new(BIN), &v0, &[rego]),
        &["check", "--strict", "--max-errors=-1", "--v0-compatible"],
        &[("--format", "json")],
    );
    let html = Path::new("/scratch/templates/a.html");
    let djlint_conf = Path::new("/scratch/djlint.toml");
    assert_argv(
        &djlint_check(Path::new(BIN), &[html], None),
        &["--lint", "--quiet"],
        &[(
            "--linter-output-format",
            "{filename}:{line}: {code} {message}",
        )],
    );
    assert_argv(
        &djlint_check(Path::new(BIN), &[html], Some(djlint_conf)),
        &["--lint", "--prefer-configuration"],
        &[("--configuration", "/scratch/djlint.toml")],
    );
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part13() {
    let html = Path::new("/scratch/templates/a.html");
    let djlint_conf = Path::new("/scratch/djlint.toml");
    assert_argv(
        &djlint_format_check(Path::new(BIN), &[html], Some(djlint_conf)),
        &["--check", "--prefer-configuration"],
        &[("--configuration", "/scratch/djlint.toml")],
    );
    assert_argv(
        &djlint_format_fix(Path::new(BIN), &[html], None),
        &["--reformat", "--quiet"],
        &[],
    );
    let yaml = Path::new("/scratch/Sample.yaml");
    assert_argv(
        &yamlfmt_check(
            Path::new(BIN),
            &[yaml],
            None,
            YamlfmtDefaults {
                line_ending: true,
                document_start: false,
            },
        ),
        &["-lint", "-q"],
        &[
            ("-formatter", "scan_folded_as_literal=true"),
            ("-formatter", "line_ending=lf"),
        ],
    );
    assert_argv(
        &yamlfmt_fix(
            Path::new(BIN),
            &[yaml],
            None,
            YamlfmtDefaults {
                line_ending: true,
                document_start: false,
            },
        ),
        &[],
        &[
            ("-formatter", "scan_folded_as_literal=true"),
            ("-formatter", "line_ending=lf"),
        ],
    );
    let conf = Path::new("/scratch/conf.yaml");
    assert_argv(
        &yamlfmt_check(
            Path::new(BIN),
            &[yaml],
            Some(conf),
            YamlfmtDefaults {
                line_ending: false,
                document_start: false,
            },
        ),
        &["-lint", "-q"],
        &[
            ("-conf", "/scratch/conf.yaml"),
            ("-formatter", "scan_folded_as_literal=true"),
        ],
    );
    assert_argv(
        &yamlfmt_fix(
            Path::new(BIN),
            &[yaml],
            Some(conf),
            YamlfmtDefaults {
                line_ending: false,
                document_start: false,
            },
        ),
        &[],
        &[
            ("-conf", "/scratch/conf.yaml"),
            ("-formatter", "scan_folded_as_literal=true"),
        ],
    );
    assert_argv(
        &yamlfmt_check(
            Path::new(BIN),
            &[yaml],
            None,
            YamlfmtDefaults {
                line_ending: true,
                document_start: true,
            },
        ),
        &["-lint", "-q"],
        &[
            ("-formatter", "scan_folded_as_literal=true"),
            ("-formatter", "line_ending=lf"),
            ("-formatter", "include_document_start=true"),
        ],
    );
    assert_argv(
        &yamlfmt_fix(
            Path::new(BIN),
            &[yaml],
            Some(conf),
            YamlfmtDefaults {
                line_ending: false,
                document_start: true,
            },
        ),
        &[],
        &[
            ("-conf", "/scratch/conf.yaml"),
            ("-formatter", "scan_folded_as_literal=true"),
            ("-formatter", "include_document_start=true"),
        ],
    );
    assert_argv(
        &yamllint_check(Path::new(BIN), &[yaml], Some(conf)),
        &[],
        &[("-f", "parsable"), ("-c", "/scratch/conf.yaml")],
    );
}

#[test]
fn yaml_tools_take_a_file_name_that_starts_with_a_dash() {
    let file = Path::new("-a.yaml");
    let conf = Path::new("conf.yaml");
    for config in [None, Some(conf)] {
        assert_order(
            &yamllint_check(Path::new(BIN), &[file], config),
            &["--", "-a.yaml"],
        );
        for document_start in [false, true] {
            for build in [yamlfmt_check, yamlfmt_fix] {
                let defaults = YamlfmtDefaults {
                    line_ending: config.is_none(),
                    document_start,
                };
                let made = build(Path::new(BIN), &[file], config, defaults);
                assert_order(&made, &["--", "-a.yaml"]);
            }
        }
    }
}

#[test]
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part14() {
    let yaml = Path::new("/scratch/Sample.yaml");
    assert_argv(
        &yamllint_check(Path::new(BIN), &[yaml], None),
        &[],
        &[("-f", "parsable"), ("-d", "default")],
    );
}
