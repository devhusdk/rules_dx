use super::{BIN, FILE, argv_strings, assert_argv};
use crate::commands::{
    FsharplintContext, ScalafixContext, biome_format_check, biome_format_fix, biome_lint_check,
    biome_lint_fix, buildifier_check, buildifier_fix, clang_format_check, clang_format_fix,
    csharpier_check, csharpier_fix, detekt_check, eslint_check, eslint_fix, fantomas_check,
    fantomas_fix, fsharplint_check, gofumpt_check, gofumpt_fix, google_java_format_check,
    google_java_format_fix, ktfmt_check, ktfmt_fix, lychee_check, markdown_check, perltidy_check,
    perltidy_fix, pmd_check, prettier_check, prettier_fix, pydoclint_check, remark_check,
    remark_fix, ruff_check, ruff_fix, ruff_format_check, ruff_format_fix, rustfmt, scalafix_check,
    scalafix_fix, scalafmt_check, scalafmt_fix, spotbugs_check, staticcheck_check, taplo_format,
    taplo_lint, taplo_typecheck, tombi_fix, tombi_format_check, tombi_lint, ty_check, vale_check,
    weeder_check,
};
use crate::launch::{LaunchError, ResolvedTool};
use std::path::Path;

#[test]
fn buildifier_check_encodes_config_discovery() {
    let file = Path::new(FILE);
    let hinted = buildifier_check(Path::new(BIN), &[file], Some("tools/build"));
    assert_argv(
        &hinted,
        &["--mode=check", "--format=json", "--lint=warn"],
        &[],
    );
    assert_eq!(hinted.cwd_rel, "tools/build");
    let bare = buildifier_check(Path::new(BIN), &[file], None);
    assert_argv(
        &bare,
        &[
            "--mode=check",
            "--format=json",
            "--lint=warn",
            "--config=off",
        ],
        &[],
    );
    assert_eq!(bare.cwd_rel, "");
}

#[test]
fn buildifier_fix_mirrors_the_check_rule() {
    let file = Path::new(FILE);
    let hinted = buildifier_fix(Path::new(BIN), &[file], Some(""));
    assert_argv(&hinted, &["--mode=fix", "--lint=fix"], &[]);
    let bare = buildifier_fix(Path::new(BIN), &[file], None);
    assert!(argv_strings(&bare).contains(&"--config=off".to_owned()));
}

#[test]
fn rustfmt_passes_caller_edition_and_config() {
    let file = Path::new(FILE);
    let check = rustfmt(
        Path::new(BIN),
        &[file],
        Path::new("/scratch/r.toml"),
        "2021",
        true,
    );
    assert_argv(
        &check,
        &["--check"],
        &[
            ("--edition", "2021"),
            ("--config", "skip_children=true"),
            ("--config-path", "/scratch/r.toml"),
        ],
    );
    let older = rustfmt(
        Path::new(BIN),
        &[file],
        Path::new("/scratch/r.toml"),
        "2018",
        true,
    );
    assert_argv(&older, &[], &[("--edition", "2018")]);
    let fix = rustfmt(
        Path::new(BIN),
        &[file],
        Path::new("/scratch/r.toml"),
        "2021",
        false,
    );
    assert!(!argv_strings(&fix).contains(&"--check".to_owned()));
}

#[test]
fn taplo_lint_and_format_encode_schema_policy() {
    let file = Path::new(FILE);
    let lint = taplo_lint(Path::new(BIN), &[file], None, Path::new("/s"));
    assert_argv(
        &lint,
        &["lint", "--no-auto-config"],
        &[("--schema", "file:///s/dx-taplo-lint/schema.json")],
    );
    assert!(!argv_strings(&lint).contains(&"--no-schema".to_owned()));
    let lint_configured = taplo_lint(
        Path::new(BIN),
        &[file],
        Some(Path::new("/s/t.toml")),
        Path::new("/s"),
    );
    assert_argv(
        &lint_configured,
        &["lint", "--no-auto-config"],
        &[
            ("-c", "/s/t.toml"),
            ("--schema", "file:///s/dx-taplo-lint/schema.json"),
        ],
    );
    let typecheck = taplo_typecheck(Path::new(BIN), &[file], Some(Path::new("/s/t.toml")), None);
    assert_argv(
        &typecheck,
        &["lint", "--no-auto-config"],
        &[("-c", "/s/t.toml")],
    );
    let pinned = taplo_typecheck(Path::new(BIN), &[file], None, Some("file:///s/schema.json"));
    assert_argv(
        &pinned,
        &["lint", "--no-auto-config"],
        &[("--schema", "file:///s/schema.json")],
    );
    let check = taplo_format(Path::new(BIN), &[file], None, true);
    assert!(argv_strings(&check).contains(&"--check".to_owned()));
    assert!(!argv_strings(&check).contains(&"--diff".to_owned()));
    let fix = taplo_format(Path::new(BIN), &[file], None, false);
    assert!(!argv_strings(&fix).contains(&"--check".to_owned()));
    let configured = taplo_format(Path::new(BIN), &[file], Some(Path::new("/s/t.toml")), true);
    assert_argv(
        &configured,
        &["format", "--no-auto-config", "--check"],
        &[("-c", "/s/t.toml")],
    );
}

#[test]
fn tombi_runs_offline_from_the_config_dir_and_reports_json() {
    let file = Path::new(FILE);
    let report = Path::new("/s/dx-tombi/report.json");
    let lint = tombi_lint(Path::new(BIN), &[file], report, "cfg");
    assert_eq!(lint.cwd_rel, "cfg");
    assert_argv(
        &lint,
        &["lint", "--offline"],
        &[
            ("--diagnostics-format", "json"),
            ("--diagnostics-file", "/s/dx-tombi/report.json"),
        ],
    );
    let check = tombi_format_check(Path::new(BIN), &[file], report, "cfg");
    assert_eq!(check.cwd_rel, "cfg");
    assert_argv(
        &check,
        &["format", "--check", "--offline"],
        &[
            ("--diagnostics-format", "json"),
            ("--diagnostics-file", "/s/dx-tombi/report.json"),
        ],
    );
    let fix = tombi_fix(Path::new(BIN), &[file], "cfg");
    assert_eq!(fix.cwd_rel, "cfg");
    assert_argv(&fix, &["format", "--offline"], &[]);
}

#[test]
fn markdown_check_maps_workspace_to_absolute() {
    let invocation = markdown_check(
        Path::new(BIN),
        &[
            ("doc/guide.md", Path::new("/scratch/doc/guide.md")),
            ("README.md", Path::new("/scratch/README.md")),
        ],
        &["heading-hierarchy"],
    );
    assert_argv(
        &invocation,
        &[],
        &[
            ("--kind", "heading-hierarchy"),
            ("--source", "doc/guide.md=/scratch/doc/guide.md"),
            ("--source", "README.md=/scratch/README.md"),
        ],
    );
    assert_eq!(invocation.cwd_rel, "");
}

#[test]
fn vale_check_never_passes_no_exit() {
    let file = Path::new(FILE);
    let invocation = vale_check(
        Path::new(BIN),
        Path::new("/scratch/v/.vale.ini"),
        &[file],
        "v",
    );
    assert_argv(
        &invocation,
        &["--output=JSON", "--no-global", "--no-wrap"],
        &[("--config", "/scratch/v/.vale.ini")],
    );
    assert_eq!(invocation.cwd_rel, "v");
}

#[test]
fn lychee_check_reads_only_its_bound_config() {
    let invocation = lychee_check(
        Path::new(BIN),
        &[Path::new(FILE)],
        Path::new("/scratch"),
        false,
        Some(Path::new("/scratch/lychee.toml")),
    );
    assert_argv(&invocation, &[], &[("--config", "/scratch/lychee.toml")]);
}

#[test]
fn perltidy_reads_only_its_bound_profile() {
    let pm = Path::new("/scratch/sample.pm");
    let profile = Some(Path::new("/scratch/.perltidyrc"));
    let check = argv_strings(&perltidy_check(Path::new(BIN), pm, profile));
    assert!(check.contains(&"--profile=/scratch/.perltidyrc".to_owned()));
    assert!(!check.iter().any(|arg| arg == "--noprofile"));
    let fix = argv_strings(&perltidy_fix(Path::new(BIN), &[pm], profile));
    assert!(fix.contains(&"--profile=/scratch/.perltidyrc".to_owned()));
    assert!(!fix.iter().any(|arg| arg == "--noprofile"));
}

#[test]
fn lychee_check_online_drops_the_offline_flag_and_keeps_external_schemes() {
    let invocation = lychee_check(
        Path::new(BIN),
        &[Path::new(FILE)],
        Path::new("/scratch"),
        true,
        None,
    );
    let argv = argv_strings(&invocation);
    assert!(!argv.iter().any(|arg| arg == "--offline"));
    assert!(argv.iter().any(|arg| arg == "--include-fragments"));
    let schemes: Vec<&str> = argv
        .windows(2)
        .filter(|pair| pair[0] == "--scheme")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(schemes, ["http", "https"]);
}

#[test]
fn lychee_check_is_offline_and_rooted_in_the_scratch() {
    let invocation = lychee_check(
        Path::new(BIN),
        &[Path::new(FILE)],
        Path::new("/scratch"),
        false,
        None,
    );
    assert_argv(
        &invocation,
        &["--offline", "--include-fragments", "--no-ignore"],
        &[("--format", "json"), ("--root-dir", "/scratch")],
    );
    assert_eq!(invocation.cwd_rel, "");
}

#[test]
fn ruff_src_takes_a_given_dir_list_over_the_batch() {
    let file = Path::new("/scratch/a/x.py");
    let given = ruff_check(Path::new(BIN), &[file], None, Some("${dirs}"), "");
    assert_argv(&given, &["--isolated"], &[("--config", "src = [${dirs}]")]);
    let configured = ruff_format_fix(
        Path::new(BIN),
        &[file],
        Some(Path::new("/s/r.toml")),
        Some("${dirs}"),
        "",
    );
    assert!(
        !argv_strings(&configured)
            .iter()
            .any(|arg| arg.contains("${dirs}"))
    );
}

#[test]
fn ruff_check_is_hermetic_and_config_explicit() {
    let file = Path::new("/scratch/a.py");
    let bare = ruff_check(Path::new(BIN), &[file], None, None, "");
    assert_argv(
        &bare,
        &[
            "check",
            "--isolated",
            "--no-cache",
            "--no-respect-gitignore",
        ],
        &[
            ("--config", "src = ['/scratch']"),
            ("--output-format", "json"),
        ],
    );
    assert_eq!(bare.cwd_rel, "");
    let hinted = ruff_check(
        Path::new(BIN),
        &[file],
        Some(Path::new("/scratch/r.toml")),
        None,
        "services/api",
    );
    assert_eq!(hinted.cwd_rel, "services/api");
    assert_argv(
        &hinted,
        &["check", "--no-cache", "--no-respect-gitignore"],
        &[("--config", "/scratch/r.toml"), ("--output-format", "json")],
    );
    assert!(!argv_strings(&hinted).contains(&"--isolated".to_owned()));
}

#[test]
fn ruff_fix_and_format_shapes() {
    let file = Path::new("/scratch/a.py");
    let fix = ruff_fix(Path::new(BIN), &[file], None, None, "a", false);
    assert_eq!(fix.cwd_rel, "a");
    assert!(argv_strings(&fix).contains(&"--fix".to_owned()));
    assert!(!argv_strings(&fix).contains(&"--output-format".to_owned()));
    assert!(!argv_strings(&fix).contains(&"--unsafe-fixes".to_owned()));
    let unsafe_fix = ruff_fix(Path::new(BIN), &[file], None, None, "a", true);
    assert!(argv_strings(&unsafe_fix).contains(&"--fix".to_owned()));
    assert!(argv_strings(&unsafe_fix).contains(&"--unsafe-fixes".to_owned()));
    let check = ruff_format_check(Path::new(BIN), &[file], None, None, "b");
    assert_eq!(check.cwd_rel, "b");
    assert_argv(
        &check,
        &[
            "format",
            "--isolated",
            "--no-cache",
            "--no-respect-gitignore",
            "--check",
        ],
        &[
            ("--config", "src = ['/scratch']"),
            ("--output-format", "json"),
        ],
    );
    let fix_fmt = ruff_format_fix(
        Path::new(BIN),
        &[file],
        Some(Path::new("/s/r.toml")),
        None,
        "c",
    );
    assert_eq!(fix_fmt.cwd_rel, "c");
    assert!(argv_strings(&fix_fmt).contains(&"format".to_owned()));
    assert!(!argv_strings(&fix_fmt).contains(&"--check".to_owned()));
    assert!(argv_strings(&fix_fmt).contains(&"/s/r.toml".to_owned()));
}

#[test]
fn ty_check_is_concise_and_hermetic() {
    let file = Path::new("/scratch/a.py");
    let invocation = ty_check(Path::new(BIN), &[file], &[], None);
    assert_argv(
        &invocation,
        &["check", "--no-respect-ignore-files"],
        &[("--output-format", "concise")],
    );
    assert_eq!(invocation.cwd_rel, "");
    assert!(!argv_strings(&invocation).contains(&"--fix".to_owned()));
    assert!(!argv_strings(&invocation).contains(&"--add-ignore".to_owned()));
    let search = Path::new("/scratch/pkg");
    let with_search = ty_check(Path::new(BIN), &[file], &[search], None);
    let argv = argv_strings(&with_search);
    assert!(argv.contains(&"--extra-search-path".to_owned()));
    assert!(argv.contains(&"/scratch/pkg".to_owned()));
}

#[test]
fn ty_check_passes_a_bound_config() {
    let file = Path::new("/scratch/a.py");
    let config = Path::new("/s/ty.toml");
    let invocation = ty_check(Path::new(BIN), &[file], &[], Some(config));
    assert_argv(&invocation, &[], &[("--config-file", "/s/ty.toml")]);
}

#[test]
fn pydoclint_check_is_quiet() {
    let file = Path::new("/scratch/a.py");
    let invocation = pydoclint_check(Path::new(BIN), &[file], None);
    assert_argv(&invocation, &["--quiet"], &[]);
    assert_eq!(invocation.cwd_rel, "");
    let bound = pydoclint_check(Path::new(BIN), &[file], Some(Path::new("/scratch/p.toml")));
    assert_argv(&bound, &["--quiet"], &[("--config", "/scratch/p.toml")]);
}

#[test]
fn weeder_check_names_its_config_and_hie_directory() {
    let invocation = weeder_check(
        Path::new(BIN),
        Path::new("/scratch/weeder.toml"),
        Path::new("/scratch/hie"),
    );
    assert_argv(
        &invocation,
        &[],
        &[
            ("--config", "/scratch/weeder.toml"),
            ("--hie-directory", "/scratch/hie"),
        ],
    );
    assert_eq!(invocation.cwd_rel, "");
}

#[test]
fn biome_lint_check_is_json_hermetic() {
    let file = Path::new("/scratch/src/a.js");
    let config = Path::new("/scratch/cfg");
    let invocation = biome_lint_check(Path::new(BIN), &[file], config);
    assert_argv(
        &invocation,
        &[
            "lint",
            "--reporter=json",
            "--error-on-warnings",
            "--vcs-enabled=false",
        ],
        &[("--config-path", "/scratch/cfg")],
    );
    assert_eq!(invocation.cwd_rel, "");
}

#[test]
fn biome_format_check_and_fix_share_config() {
    let file = Path::new("/scratch/src/a.js");
    let config = Path::new("/scratch/cfg");
    let check = biome_format_check(Path::new(BIN), &[file], config);
    assert_argv(
        &check,
        &["format", "--reporter=json"],
        &[("--config-path", "/scratch/cfg")],
    );
    assert_eq!(check.cwd_rel, "");
    let fix = biome_format_fix(Path::new(BIN), &[file], config);
    assert_argv(
        &fix,
        &["format", "--reporter=json", "--write"],
        &[("--config-path", "/scratch/cfg")],
    );
    assert_eq!(fix.cwd_rel, "");
    let lint_fix = argv_strings(&biome_lint_fix(Path::new(BIN), &[file], config, false));
    assert!(lint_fix.contains(&"--write".to_owned()), "{lint_fix:?}");
    assert!(!lint_fix.contains(&"--unsafe".to_owned()), "{lint_fix:?}");
    let unsafe_fix = argv_strings(&biome_lint_fix(Path::new(BIN), &[file], config, true));
    assert!(
        unsafe_fix.contains(&"--unsafe".to_owned()),
        "{unsafe_fix:?}"
    );
}

#[test]
fn eslint_check_and_fix_share_config() {
    let launch = ResolvedTool::direct("eslint", Path::new(BIN));
    let file = Path::new("/scratch/src/a.js");
    let config = Path::new("/scratch/cfg/eslint.config.js");
    let check = eslint_check(&launch, &[file], config).expect("resolves");
    assert_argv(
        &check,
        &[],
        &[("-c", "/scratch/cfg/eslint.config.js"), ("-f", "json")],
    );
    assert_eq!(check.cwd_rel, "");
    let fix = eslint_fix(&launch, &[file], config).expect("resolves");
    assert_argv(
        &fix,
        &["--fix"],
        &[("-c", "/scratch/cfg/eslint.config.js"), ("-f", "json")],
    );
    assert_eq!(fix.cwd_rel, "");
}

#[test]
fn eslint_without_a_program_fails_before_any_spawn() {
    let launch = ResolvedTool::direct("eslint", Path::new(""));
    let error = eslint_check(&launch, &[], Path::new("/scratch/cfg/eslint.config.js"))
        .expect_err("no program");
    assert_eq!(
        error,
        LaunchError::MissingProgram {
            tool: "eslint".to_owned()
        }
    );
}

#[test]
fn prettier_check_and_fix_are_hermetic() {
    let launch = ResolvedTool::direct("prettier", Path::new(BIN));
    let file = Path::new("/scratch/src/a.js");
    let check = prettier_check(&launch, &[file], None).expect("resolves");
    assert_argv(&check, &["--no-editorconfig", "--check"], &[]);
    assert_eq!(check.cwd_rel, "");
    let fix = prettier_fix(&launch, &[file], None).expect("resolves");
    assert_argv(&fix, &["--no-editorconfig", "--write"], &[]);
    assert_eq!(fix.cwd_rel, "");
}

#[test]
fn prettier_bound_config_is_one_dx_private_flag() {
    let launch = ResolvedTool::direct("prettier", Path::new(BIN));
    let file = Path::new("/scratch/src/a.js");
    let cfg = Path::new("/scratch/cfg/.prettierrc.json");
    let check = prettier_check(&launch, &[file], Some(cfg)).expect("resolves");
    let fix = prettier_fix(&launch, &[file], Some(cfg)).expect("resolves");
    for (invocation, mode) in [(&check, "--check"), (&fix, "--write")] {
        let argv = argv_strings(invocation);
        assert_argv(
            invocation,
            &[
                "--dx-config=/scratch/cfg/.prettierrc.json",
                "--no-editorconfig",
                mode,
            ],
            &[],
        );
        assert_eq!(
            argv.iter()
                .filter(|arg| arg.starts_with("--dx-config="))
                .count(),
            1
        );
        for reserved in ["--config", "--no-config", "--ignore-path"] {
            assert!(
                !argv
                    .iter()
                    .any(|arg| arg == reserved || arg.starts_with(&format!("{reserved}="))),
                "{reserved} is owned by the shim"
            );
        }
    }
}

#[test]
fn remark_check_and_fix_pass_settings_only_when_bound() {
    let launch = ResolvedTool::direct("remark", Path::new(BIN));
    let file = Path::new("/scratch/docs/a.mdx");
    let check = remark_check(&launch, &[file], None).expect("resolves");
    assert_argv(&check, &["--check"], &[]);
    assert_eq!(check.cwd_rel, "");
    let settings = Path::new("/scratch/remark.json");
    let fix = remark_fix(&launch, &[file], Some(settings)).expect("resolves");
    assert_argv(
        &fix,
        &["--write"],
        &[("--settings", "/scratch/remark.json")],
    );
    let blank = ResolvedTool::direct("remark", Path::new(""));
    assert_eq!(
        remark_check(&blank, &[file], None),
        Err(LaunchError::MissingProgram {
            tool: "remark".to_owned()
        })
    );
}

#[test]
fn scalafmt_check_and_fix_share_config() {
    let file = Path::new("/scratch/Sample.scala");
    let check = scalafmt_check(Path::new(BIN), &[file], None);
    assert_argv(&check, &["--list"], &[]);
    assert_eq!(check.cwd_rel, "");
    let hinted = scalafmt_check(
        Path::new(BIN),
        &[file],
        Some(Path::new("/scratch/.scalafmt.conf")),
    );
    assert!(argv_strings(&hinted).contains(&"--config".to_owned()));
    let fix = scalafmt_fix(Path::new(BIN), &[file], None);
    assert!(!argv_strings(&fix).contains(&"--check".to_owned()));
}

#[test]
fn scalafix_check_and_fix_carry_the_semantic_context() {
    let file = Path::new("/scratch/Sample.scala");
    let jars = [Path::new("/scratch/own.jar"), Path::new("/scratch/dep.jar")];
    let context = ScalafixContext {
        config: Path::new("/scratch/.scalafix.conf"),
        sourceroot: Path::new("/scratch"),
        classpath: &jars,
    };
    let check = scalafix_check(Path::new(BIN), &[file], &context).expect("check");
    let joined = dx_testing::path_value(jars);
    assert_argv(
        &check,
        &["--check", "--no-stale-semanticdb"],
        &[
            ("--config", "/scratch/.scalafix.conf"),
            ("--sourceroot", "/scratch"),
            ("--classpath", joined.to_str().expect("utf8")),
            ("--scalac-options", "-Wunused"),
        ],
    );
    let fix = scalafix_fix(Path::new(BIN), &[file], &context).expect("fix");
    assert!(!argv_strings(&fix).contains(&"--check".to_owned()));
}

#[test]
fn csharpier_check_and_fix_share_config() {
    let file = Path::new("/scratch/Sample.cs");
    let check = csharpier_check(Path::new(BIN), &[file], None);
    assert_argv(&check, &["check"], &[]);
    let hinted = csharpier_check(
        Path::new(BIN),
        &[file],
        Some(Path::new("/scratch/.csharpierrc")),
    );
    assert!(argv_strings(&hinted).contains(&"--config-path".to_owned()));
    for flag in ["--no-cache", "--use-cache"] {
        assert!(!argv_strings(&check).contains(&flag.to_owned()));
    }
    let fix = csharpier_fix(Path::new(BIN), &[file], None);
    assert_argv(&fix, &["format", "--no-cache"], &[]);
    let fix_hinted = csharpier_fix(
        Path::new(BIN),
        &[file],
        Some(Path::new("/scratch/.csharpierrc")),
    );
    assert_argv(
        &fix_hinted,
        &["format", "--no-cache"],
        &[("--config-path", "/scratch/.csharpierrc")],
    );
}

#[test]
fn fantomas_check_is_json_and_fix_is_bare() {
    let file = Path::new("/scratch/Sample.fs");
    let check = fantomas_check(Path::new(BIN), &[file]);
    assert_argv(&check, &["check", "--json"], &[]);
    let fix = fantomas_fix(Path::new(BIN), &[file]);
    assert_argv(&fix, &["/scratch/Sample.fs"], &[]);
}

#[test]
fn fsharplint_check_carries_compile_context_and_config() {
    let file = Path::new("/scratch/Sample.fs");
    let first = Path::new("/scratch/A.fs");
    let reference = Path::new("/scratch/ref/Core.dll");
    let defines = vec!["DEBUG".to_owned()];
    let context = FsharplintContext {
        compile: &[first, file],
        refs: &[reference],
        defines: &defines,
        langversion: "8.0",
    };
    let check = fsharplint_check(
        Path::new(BIN),
        &[file],
        &context,
        Some(Path::new("/scratch/fsharplint.json")),
    );
    assert_argv(
        &check,
        &[],
        &[
            ("--compile", "/scratch/A.fs"),
            ("--compile", "/scratch/Sample.fs"),
            ("--ref", "/scratch/ref/Core.dll"),
            ("--define", "DEBUG"),
            ("--langversion", "8.0"),
            ("--config", "/scratch/fsharplint.json"),
        ],
    );
}

#[test]
fn jvm_format_checks_list_paths_and_fixes_rewrite() {
    let java = Path::new("/scratch/src/Hello.java");
    let check = google_java_format_check(Path::new(BIN), &[java]);
    assert_argv(&check, &["--dry-run", "--set-exit-if-changed"], &[]);
    assert_eq!(check.cwd_rel, "");
    let fix = google_java_format_fix(Path::new(BIN), &[java]);
    assert_argv(&fix, &["--replace"], &[]);
    assert_eq!(fix.cwd_rel, "");
    let kt = Path::new("/scratch/src/Hello.kt");
    let kt_check = ktfmt_check(Path::new(BIN), &[kt]);
    assert_argv(
        &kt_check,
        &["--kotlinlang-style", "--dry-run", "--set-exit-if-changed"],
        &[],
    );
    assert_eq!(kt_check.cwd_rel, "");
    let kt_fix = ktfmt_fix(Path::new(BIN), &[kt]);
    assert_argv(&kt_fix, &["--kotlinlang-style"], &[]);
    assert_eq!(kt_fix.cwd_rel, "");
}

#[test]
fn jvm_lint_checks_use_sarif_with_explicit_config() {
    let java = Path::new("/scratch/src/Hello.java");
    let pmd_cfg = Path::new("/scratch/pmd.xml");
    let pmd = pmd_check(Path::new(BIN), &[java], pmd_cfg);
    assert_argv(
        &pmd,
        &["check"],
        &[
            ("--dir", "/scratch/src/Hello.java"),
            ("--format", "sarif"),
            ("--rulesets", "/scratch/pmd.xml"),
        ],
    );
    let spot = spotbugs_check(Path::new(BIN), &[java], &[], "default", None).expect("spot");
    assert_argv(&spot, &["-textui", "-effort:default", "-sarif"], &[]);
    let strict = spotbugs_check(
        Path::new(BIN),
        &[java],
        &[],
        "max",
        Some(Path::new("/scratch/filter.xml")),
    )
    .expect("strict");
    assert_argv(
        &strict,
        &["-textui", "-effort:max", "-low", "-sarif"],
        &[("-exclude", "/scratch/filter.xml")],
    );
    let with_aux = spotbugs_check(
        Path::new(BIN),
        &[java],
        &[Path::new("/scratch/a.jar"), Path::new("/scratch/b.jar")],
        "default",
        None,
    )
    .expect("with_aux");
    let joined_aux = dx_testing::path_value(["/scratch/a.jar", "/scratch/b.jar"]);
    let joined_aux = joined_aux.to_str().expect("utf8").to_owned();
    assert_argv(
        &with_aux,
        &["-textui", "-sarif"],
        &[("-auxclasspath", joined_aux.as_str())],
    );
    let detekt = detekt_check(
        Path::new(BIN),
        &[Path::new("/scratch/A.kt"), Path::new("/scratch/B.kt")],
        Path::new("/scratch/dx-detekt-default/detekt.yml"),
        Path::new("/scratch/.dx-detekt/report.xml"),
    );
    assert_argv(
        &detekt,
        &[],
        &[
            ("--config", "/scratch/dx-detekt-default/detekt.yml"),
            ("--report", "xml:/scratch/.dx-detekt/report.xml"),
            ("--input", "/scratch/A.kt,/scratch/B.kt"),
        ],
    );
}

#[test]
fn clang_format_check_and_fix_share_style() {
    let file = Path::new("/scratch/Sample.c");
    let check = clang_format_check(Path::new(BIN), &[file], None);
    assert_argv(&check, &["--dry-run", "--Werror"], &[]);
    assert_eq!(check.cwd_rel, "");
    let hinted = clang_format_check(
        Path::new(BIN),
        &[file],
        Some(Path::new("/scratch/.clang-format")),
    );
    assert!(
        argv_strings(&hinted)
            .iter()
            .any(|arg| arg.starts_with("--style=file:")),
        "hinted config rides --style=file:"
    );
    let fix = clang_format_fix(Path::new(BIN), &[file], None);
    assert_argv(&fix, &["-i"], &[]);
}

#[test]
fn gofumpt_check_is_diff_and_fix_is_write() {
    let file = Path::new("/scratch/Sample.go");
    let check = gofumpt_check(Path::new(BIN), &[file], "go1.26");
    assert_argv(&check, &["-lang=go1.26", "-d"], &[]);
    assert_eq!(check.cwd_rel, "");
    let fix = gofumpt_fix(Path::new(BIN), &[file], "go1.26");
    assert_argv(&fix, &["-lang=go1.26", "-w"], &[]);
}

#[test]
fn staticcheck_check_is_json_with_config_dir_cwd() {
    let file = Path::new("/scratch/Sample.go");
    let bare = staticcheck_check(Path::new(BIN), &[file], None);
    assert_argv(&bare, &[], &[("-f", "json")]);
    assert_eq!(bare.cwd_rel, "");
    let hinted = staticcheck_check(Path::new(BIN), &[file], Some("cfg"));
    assert_argv(&hinted, &[], &[("-f", "json")]);
    assert_eq!(hinted.cwd_rel, "cfg");
}
