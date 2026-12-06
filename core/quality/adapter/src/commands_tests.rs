use super::*;
use std::path::PathBuf;

const BIN: &str = "/scratch/bin/tool";
const FILE: &str = "/scratch/src/main.rs";

const KUBECONFORM_CONFIG: &str = r#"{"kubernetes_version":"1.31.0","skip_kinds":["CustomThing","Other"],"core_dir":"k.kubeconform/core","crd_dir":"k.kubeconform/crd"}"#;

fn argv_strings(invocation: &Invocation) -> Vec<String> {
    invocation
        .argv
        .iter()
        .map(|arg| arg.to_string_lossy().replace('\\', "/"))
        .collect()
}

fn assert_argv(invocation: &Invocation, flags: &[&str], pairs: &[(&str, &str)]) {
    let argv = argv_strings(invocation);
    for flag in flags {
        assert!(argv.iter().any(|arg| arg == flag), "{flag} in {argv:?}");
    }
    for entry in pairs {
        let flag = &entry.0;
        let value = &entry.1;
        assert!(
            argv.windows(2)
                .any(|pair| pair[0] == *flag && pair[1] == *value),
            "{flag} {value} in {argv:?}"
        );
    }
}

fn assert_order(invocation: &Invocation, items: &[&str]) {
    let argv = argv_strings(invocation);
    let mut previous = None;
    for item in items {
        let at = argv
            .iter()
            .position(|arg| arg == item)
            .unwrap_or_else(|| panic!("{item} in {argv:?}"));
        assert!(previous < Some(at), "{item} out of order in {argv:?}");
        previous = Some(at);
    }
}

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
        &[("LICENSE", Path::new("/scratch/LICENSE"))],
        &["heading-hierarchy"],
    );
    assert_argv(
        &invocation,
        &[],
        &[
            ("--kind", "heading-hierarchy"),
            ("--sibling", "LICENSE=/scratch/LICENSE"),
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
    let joined = std::env::join_paths(jars).expect("join");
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
    let check = ktfmt_check(Path::new(BIN), &[kt]);
    assert_argv(
        &check,
        &["--kotlinlang-style", "--dry-run", "--set-exit-if-changed"],
        &[],
    );
    assert_eq!(check.cwd_rel, "");
    let fix = ktfmt_fix(Path::new(BIN), &[kt]);
    assert_argv(&fix, &["--kotlinlang-style"], &[]);
    assert_eq!(fix.cwd_rel, "");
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
    let spot = spotbugs_check(Path::new(BIN), &[java], &[], &[], "default", None).expect("spot");
    assert_argv(&spot, &["-textui", "-effort:default", "-sarif"], &[]);
    let strict = spotbugs_check(
        Path::new(BIN),
        &[java],
        &[],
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
        &[],
        "default",
        None,
    )
    .expect("with_aux");
    let joined_aux = std::env::join_paths(["/scratch/a.jar", "/scratch/b.jar"]).expect("join");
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
        &[],
        None,
    )
    .expect("detekt");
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
fn scalafmt_dialect_config_appends_the_dialect_after_the_bound_config() {
    assert_eq!(
        scalafmt_dialect_config(b"version = 3.11.5\nrunner.dialect = scala213", "scala3"),
        b"version = 3.11.5\nrunner.dialect = scala213\nrunner.dialect = scala3\n"
    );
    assert_eq!(
        scalafmt_dialect_config(b"", "scala3"),
        b"runner.dialect = scala3\n"
    );
}

#[test]
fn detekt_check_enables_type_resolution_with_classpath_and_jvm_target() {
    let report = Path::new("/scratch/.dx-detekt/report.xml");
    let config = Path::new("/scratch/detekt.yml");
    let file = Path::new("/scratch/A.kt");
    let resolved = detekt_check(
        Path::new(BIN),
        &[file],
        config,
        report,
        &[Path::new("/scratch/a.jar"), Path::new("/scratch/b.jar")],
        Some("21"),
    )
    .expect("resolved");
    let joined = std::env::join_paths(["/scratch/a.jar", "/scratch/b.jar"]).expect("join");
    let joined = joined.to_str().expect("utf8").to_owned();
    assert_argv(
        &resolved,
        &[],
        &[("--classpath", joined.as_str()), ("--jvm-target", "21")],
    );
    let plain = detekt_check(Path::new(BIN), &[file], config, report, &[], None).expect("plain");
    assert!(!plain.argv.iter().any(|arg| arg == "--classpath" || arg == "--jvm-target"));
    let bad = if cfg!(windows) {
        "/scratch/a\".jar"
    } else {
        "/scratch/a:b.jar"
    };
    assert!(detekt_check(Path::new(BIN), &[file], config, report, &[Path::new(bad)], None).is_err());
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
fn clang_tidy_check_carries_config_and_compile_commands() {
    let file = Path::new("/scratch/Sample.c");
    let bare = clang_tidy_check(Path::new(BIN), &[file], None, None);
    assert_argv(&bare, &["--quiet"], &[]);
    let wired = clang_tidy_check(
        Path::new(BIN),
        &[file],
        Some(Path::new("/scratch/.clang-tidy")),
        Some(Path::new("/scratch/compile-commands")),
    );
    let argv = argv_strings(&wired);
    assert!(argv.contains(&"--config-file".to_owned()));
    assert!(argv.contains(&"-p".to_owned()));
    assert!(!argv.iter().any(|arg| arg.contains("--fix")));
    assert!(!argv.iter().any(|arg| arg.contains("--export-fixes")));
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
    let breaking = buf_breaking_check(Path::new(BIN), Path::new("/tmp/base.binpb"), root, None);
    assert_argv(
        &breaking,
        &["breaking", "--error-format=json"],
        &[("--against", "/tmp/base.binpb")],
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
    let fix = qmlformat_fix(Path::new(BIN), &[qml], None);
    assert_argv(&fix, &["-i"], &[]);
    let config = Path::new("/scratch/qml/.qmlformat.ini");
    let check = qmlformat_check(Path::new(BIN), &[qml], Some(config));
    assert_argv(&check, &[], &[("-s", "/scratch/qml/.qmlformat.ini")]);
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
    let full = pkl_eval(Path::new(BIN), module, root, false);
    assert_eq!(full.cwd_rel, "");
    assert_argv(
        &full,
        &["eval", "--no-cache", "--no-project"],
        &[
            ("--allowed-modules", "pkl:,file:"),
            ("--allowed-resources", "prop:,env:,file:"),
            ("--root-dir", "/scratch"),
        ],
    );
    let load = pkl_eval(Path::new(BIN), module, root, true);
    assert_argv(
        &load,
        &["eval", "--no-cache", "--no-project"],
        &[
            ("--allowed-modules", "pkl:,file:,repl:"),
            ("--allowed-resources", "prop:,env:,file:"),
            ("--root-dir", "/scratch"),
            ("-x", "1"),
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
    assert_argv(&shfmt_check(Path::new(BIN), &[sh]), &["-s", "-d"], &[]);
    assert_argv(&shfmt_fix(Path::new(BIN), &[sh]), &["-s", "-w"], &[]);
    let rb = Path::new("/scratch/Sample.rb");
    assert_argv(
        &rubocop_format_check(Path::new(BIN), &[rb], None),
        &["--display-only-correctable"],
        &[
            ("--format", "json"),
            ("--cache", "false"),
            ("--only", "Layout"),
        ],
    );
    assert_argv(
        &rubocop_format_fix(Path::new(BIN), &[rb], None),
        &["--fix-layout"],
        &[("--cache", "false")],
    );
    let safe = argv_strings(&rubocop_lint_fix(Path::new(BIN), &[rb], None, false));
    assert!(safe.contains(&"--autocorrect".to_owned()), "{safe:?}");
    let all = argv_strings(&rubocop_lint_fix(Path::new(BIN), &[rb], None, true));
    assert!(all.contains(&"--autocorrect-all".to_owned()), "{all:?}");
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
        ),
        &["check", "--isolated", "--no-respect-gitignore"],
        &[("--output-format", "json")],
    );
    assert_argv(
        &fortitude_check(
            Path::new(BIN),
            &[Path::new("/scratch/a.f90")],
            Some(Path::new("/scratch/cfg/fortitude.toml")),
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
    let classpath = if cfg!(windows) {
        "/pins/pkl-lsp.jar;/pins/natives.jar"
    } else {
        "/pins/pkl-lsp.jar:/pins/natives.jar"
    };
    assert_argv(
        &pkl_lsp_check(
            Path::new(BIN),
            Path::new("/jdk/bin/java"),
            Path::new("/pins/pkl-lsp.jar"),
            Path::new("/pins/natives.jar"),
            Path::new("/scratch/home"),
            &[Path::new("/scratch/a.pkl")],
        ),
        &[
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
        &["-I0"],
        &[("-f", CHKTEX_FORMAT)],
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
    let zig = Path::new("/scratch/sample.zig");
    assert_argv(&zig_ast_check(Path::new(BIN), zig), &["ast-check"], &[]);
    assert_argv(
        &zig_fmt_check(Path::new(BIN), &[zig]),
        &["fmt", "--check"],
        &[],
    );
    assert_argv(&zig_fmt_fix(Path::new(BIN), &[zig]), &["fmt"], &[]);
    let perl = Path::new("/scratch/sample.pl");
    let perl_format = PERLCRITIC_FORMAT.replace('\\', "/");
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
    assert_argv(&opa_fmt_check(Path::new(BIN), rego), &["fmt"], &[]);
    assert_argv(&opa_fmt_fix(Path::new(BIN), rego), &["fmt", "-w"], &[]);
    assert_argv(
        &regal_lint(
            Path::new(BIN),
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
        &opa_check(Path::new(BIN), &[rego]),
        &["check", "--max-errors=-1"],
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
        &yamlfmt_check(Path::new(BIN), &[yaml], None, false),
        &["-lint", "-q"],
        &[("-formatter", "line_ending=lf")],
    );
    assert_argv(
        &yamlfmt_fix(Path::new(BIN), &[yaml], None, false),
        &[],
        &[("-formatter", "line_ending=lf")],
    );
    let conf = Path::new("/scratch/conf.yaml");
    assert_argv(
        &yamlfmt_check(Path::new(BIN), &[yaml], Some(conf), false),
        &["-lint", "-q"],
        &[("-conf", "/scratch/conf.yaml")],
    );
    assert_argv(
        &yamlfmt_fix(Path::new(BIN), &[yaml], Some(conf), false),
        &[],
        &[("-conf", "/scratch/conf.yaml")],
    );
    assert_argv(
        &yamlfmt_check(Path::new(BIN), &[yaml], None, true),
        &["-lint", "-q"],
        &[
            ("-formatter", "line_ending=lf"),
            ("-formatter", "include_document_start=true"),
        ],
    );
    assert_argv(
        &yamlfmt_fix(Path::new(BIN), &[yaml], Some(conf), true),
        &[],
        &[
            ("-conf", "/scratch/conf.yaml"),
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
fn file_family_format_checks_and_fixes_use_each_tool_own_flags_part14() {
    let yaml = Path::new("/scratch/Sample.yaml");
    assert_argv(
        &yamllint_check(Path::new(BIN), &[yaml], None),
        &[],
        &[("-f", "parsable"), ("-d", "default")],
    );
}

#[test]
fn ansible_lint_check_offline_sarif_with_project_dir_and_optional_config() {
    let file = Path::new("/scratch/site.yml");
    let root = Path::new("/scratch");
    let context = AnsibleLintContext {
        config: Some(Path::new("/scratch/.ansible-lint")),
        collections: &[],
        project_dir: root,
    };
    let with = ansible_lint_check(Path::new(BIN), &[file], &context);
    assert_argv(
        &with,
        &["--offline"],
        &[
            ("-f", "sarif"),
            ("--project-dir", "/scratch"),
            ("-c", "/scratch/.ansible-lint"),
        ],
    );
    let context = AnsibleLintContext {
        config: None,
        collections: &[],
        project_dir: root,
    };
    let without = ansible_lint_check(Path::new(BIN), &[file], &context);
    assert_argv(
        &without,
        &["--offline"],
        &[("-f", "sarif"), ("--project-dir", "/scratch")],
    );
    assert!(!argv_strings(&without).contains(&"-c".to_owned()));
}

#[test]
fn ansible_lint_check_puts_collection_roots_first() {
    let file = Path::new("/scratch/site.yml");
    let roots = [Path::new("/scratch/a"), Path::new("/scratch/b")];
    let context = AnsibleLintContext {
        config: None,
        collections: &roots,
        project_dir: Path::new("/scratch"),
    };
    let joined = std::env::join_paths(roots)
        .expect("joined")
        .into_string()
        .expect("utf8");
    let invocation = ansible_lint_check(Path::new(BIN), &[file], &context);
    assert_argv(
        &invocation,
        &["--offline"],
        &[("--dx-collections-path", joined.as_str())],
    );
    assert_order(&invocation, &["--dx-collections-path", "--project-dir"]);
}

#[test]
fn cmakelint_check_always_passes_the_config_and_ends_flags() {
    let cmake_lists = Path::new("a/CMakeLists.txt");
    let cmake_module = Path::new("b.cmake");
    let invocation = cmakelint_check(
        Path::new(BIN),
        &[cmake_lists, cmake_module],
        Path::new("/scratch/.cmakelintrc"),
    );
    assert_argv(&invocation, &["--config=/scratch/.cmakelintrc", "--"], &[]);
    assert_order(&invocation, &["--", "a/CMakeLists.txt", "b.cmake"]);
    let argv = argv_strings(&invocation);
    for banned in ["--spaces", "--linelength", "--filter", "--quiet"] {
        assert!(!argv.iter().any(|arg| arg.starts_with(banned)), "{banned}");
    }
}

#[test]
fn cfn_lint_check_always_passes_the_config_and_no_spec_or_region_flags() {
    let yaml = Path::new("/scratch/a.yaml");
    let template = Path::new("/scratch/b.template");
    let invocation = cfn_lint_check(
        Path::new(BIN),
        &[yaml, template],
        Path::new("/scratch/.cfn-lint.yaml"),
    );
    assert_argv(
        &invocation,
        &["--"],
        &[
            ("--format", "json"),
            ("--non-zero-exit-code", "informational"),
            ("--config-file", "/scratch/.cfn-lint.yaml"),
        ],
    );
    let argv = argv_strings(&invocation);
    for banned in [
        "--update-specs",
        "--regions",
        "--append-rules",
        "--override-spec",
        "--templates",
    ] {
        assert!(!argv.iter().any(|arg| arg == banned), "{banned}");
    }
}

#[test]
fn sqlfluff_check_always_passes_the_config_and_ignores_ambient_config() {
    let first = Path::new("/scratch/a.sql");
    let second = Path::new("/scratch/b.sql");
    let invocation = sqlfluff_check(
        Path::new(BIN),
        &[first, second],
        Path::new("/scratch/.sqlfluff"),
        "postgres",
    );
    assert_argv(
        &invocation,
        &[
            "lint",
            "--ignore-local-config",
            "--disregard-sqlfluffignores",
            "--",
        ],
        &[
            ("--format", "json"),
            ("--config", "/scratch/.sqlfluff"),
            ("--dialect", "postgres"),
            ("--processes", "1"),
        ],
    );
    let argv = argv_strings(&invocation);
    for banned in ["fix", "format", "--templater"] {
        assert!(!argv.iter().any(|arg| arg == banned), "{banned}");
    }
}

#[test]
fn sqlfluff_format_invocations_share_the_bound_config_and_flags() {
    let first = Path::new("/scratch/a.sql");
    let config = Path::new("/scratch/.sqlfluff");
    let shared_flags = ["--ignore-local-config", "--disregard-sqlfluffignores", "--"];
    let shared_pairs = [
        ("--config", "/scratch/.sqlfluff"),
        ("--dialect", "tsql"),
        ("--processes", "1"),
    ];
    let check = sqlfluff_format_check(Path::new(BIN), &[first], config, "tsql");
    assert_argv(&check, &shared_flags, &shared_pairs);
    assert_argv(
        &check,
        &["lint"],
        &[("--format", "json"), ("--rules", SQLFLUFF_FORMAT_RULES)],
    );
    let fix = sqlfluff_format_fix(Path::new(BIN), &[first], config, "tsql");
    assert_argv(&fix, &["format"], &[]);
    assert_argv(&fix, &shared_flags, &shared_pairs);
}

#[test]
fn graphql_typecheck_flags_the_validation_mode() {
    let query = Path::new("/scratch/api/query.graphql");
    let launch = ResolvedTool::direct("graphql_eslint", Path::new(BIN));
    let check = graphql_typecheck(
        &launch,
        &[query],
        Path::new("/scratch/api/graphql.json"),
        Path::new("/scratch"),
    )
    .expect("resolves");
    assert_argv(
        &check,
        &["--typecheck", "--"],
        &[
            ("--config", "/scratch/api/graphql.json"),
            ("--root", "/scratch"),
        ],
    );
}

#[test]
fn graphql_eslint_check_passes_config_root_and_files_after_a_separator() {
    let query = Path::new("/scratch/api/query.graphql");
    let launch = ResolvedTool::direct("graphql_eslint", Path::new(BIN));
    let check = graphql_eslint_check(
        &launch,
        &[query],
        Path::new("/scratch/api/graphql.json"),
        Path::new("/scratch"),
    )
    .expect("resolves");
    assert_argv(
        &check,
        &[],
        &[
            ("--config", "/scratch/api/graphql.json"),
            ("--root", "/scratch"),
        ],
    );
    assert_order(&check, &["--", "/scratch/api/query.graphql"]);
    let blank = ResolvedTool::direct("graphql_eslint", Path::new(""));
    assert_eq!(
        graphql_eslint_check(
            &blank,
            &[query],
            Path::new("/scratch/api/graphql.json"),
            Path::new("/scratch"),
        ),
        Err(LaunchError::MissingProgram {
            tool: "graphql_eslint".to_owned()
        })
    );
}

#[test]
fn redocly_check_lints_one_root_with_a_json_report_and_strict_config() {
    let root = Path::new("/scratch/api/openapi.yaml");
    let launch = ResolvedTool::direct("redocly", Path::new(BIN));
    let check = redocly_check(&launch, root, Path::new("/scratch/redocly.yaml")).expect("resolves");
    assert_argv(
        &check,
        &[
            "lint",
            "--format=json",
            "--max-problems=1000000",
            "--lint-config=error",
        ],
        &[("--config", "/scratch/redocly.yaml")],
    );
    let blank = ResolvedTool::direct("redocly", Path::new(""));
    assert_eq!(
        redocly_check(&blank, root, Path::new("/scratch/redocly.yaml")),
        Err(LaunchError::MissingProgram {
            tool: "redocly".to_owned()
        })
    );
}

#[test]
fn file_family_lint_checks_are_check_only() {
    let css = Path::new("/scratch/style.css");
    let launch = ResolvedTool::direct("stylelint", Path::new(BIN));
    let check =
        stylelint_check(&launch, &[css], Path::new("/scratch/stylelint.json")).expect("resolves");
    assert_argv(
        &check,
        &[],
        &[
            ("--formatter", "json"),
            ("--config", "/scratch/stylelint.json"),
        ],
    );
    let blank = ResolvedTool::direct("stylelint", Path::new(""));
    assert_eq!(
        stylelint_check(&blank, &[css], Path::new("/scratch/stylelint.json")),
        Err(LaunchError::MissingProgram {
            tool: "stylelint".to_owned()
        })
    );
    let feature = Path::new("/scratch/a.feature");
    let launch = ResolvedTool::direct("gplint", Path::new(BIN));
    let check =
        gplint_check(&launch, &[feature], Path::new("/scratch/.gplintrc")).expect("resolves");
    assert_argv(
        &check,
        &[],
        &[
            ("-f", "json"),
            ("-i", "dx-gplint-no-ignore"),
            ("-c", "/scratch/.gplintrc"),
        ],
    );
    let rb = Path::new("/scratch/Sample.rb");
    assert_argv(
        &rubocop_check(Path::new(BIN), &[rb], None),
        &[],
        &[("--format", "json"), ("--cache", "false")],
    );
    assert_argv(
        &rubocop_check(
            Path::new(BIN),
            &[rb],
            Some(Path::new("/scratch/rubocop.yml")),
        ),
        &[],
        &[
            ("--format", "json"),
            ("--cache", "false"),
            ("--config", "/scratch/rubocop.yml"),
        ],
    );
}

#[test]
fn file_family_lint_checks_are_check_only_part2() {
    let ps = Path::new("/scratch/Sample.ps1");
    assert_argv(
        &psscriptanalyzer_check(Path::new(BIN), &[ps], None),
        &["/scratch/Sample.ps1"],
        &[],
    );
    assert_argv(
        &psscriptanalyzer_check(
            Path::new(BIN),
            &[ps],
            Some(Path::new("/scratch/PSScriptAnalyzerSettings.psd1")),
        ),
        &[],
        &[("--settings", "/scratch/PSScriptAnalyzerSettings.psd1")],
    );
    assert_argv(
        &psscriptanalyzer_format_check(Path::new(BIN), &[ps], None),
        &["--format-check"],
        &[],
    );
    assert_argv(
        &psscriptanalyzer_format_fix(
            Path::new(BIN),
            &[ps],
            Some(Path::new("/scratch/PSScriptAnalyzerSettings.psd1")),
        ),
        &["--format-write"],
        &[("--settings", "/scratch/PSScriptAnalyzerSettings.psd1")],
    );
    let sh = Path::new("/scratch/run.sh");
    assert_argv(
        &shellcheck_check(Path::new(BIN), &[sh], None),
        &["--format=gcc", "--norc"],
        &[],
    );
    assert_argv(
        &shellcheck_check(
            Path::new(BIN),
            &[sh],
            Some(Path::new("/scratch/.shellcheckrc")),
        ),
        &["--format=gcc", "--rcfile=/scratch/.shellcheckrc"],
        &[],
    );
    assert_argv(
        &hlint_check(
            Path::new(BIN),
            &[Path::new("/s/A.hs")],
            Path::new("/scratch/dx-hlint-default/hlint.yaml"),
        ),
        &[
            "--json",
            "--hint=/scratch/dx-hlint-default/hlint.yaml",
            "--",
        ],
        &[],
    );
}

#[test]
fn file_family_lint_checks_are_check_only_part3() {
    let workflow = Path::new("/scratch/.github/workflows/ci.yml");
    assert_argv(
        &actionlint_check(Path::new(BIN), &[workflow]),
        &["--"],
        &[("-format", "{{json .}}")],
    );
    assert_argv(
        &zizmor_check(Path::new(BIN), &[workflow], "regular"),
        &["--offline", "--no-config", "--"],
        &[("--format", "json"), ("--persona", "regular")],
    );
    let dockerfile = Path::new("/scratch/Dockerfile");
    assert_argv(
        &hadolint_check(
            Path::new(BIN),
            &[dockerfile],
            Path::new("/scratch/.hadolint.yaml"),
        ),
        &["--"],
        &[("--config", "/scratch/.hadolint.yaml"), ("-f", "json")],
    );
    let makefile = Path::new("/scratch/Makefile");
    assert_argv(
        &checkmake_check(
            Path::new(BIN),
            &[makefile],
            Path::new("/scratch/checkmake.ini"),
        ),
        &["--debug", "--"],
        &[("--output", "json"), ("--config", "/scratch/checkmake.ini")],
    );
}

#[test]
fn file_family_lint_checks_are_check_only_part4() {
    assert_argv(
        &tflint_check(
            Path::new(BIN),
            "infra/a",
            &[Path::new("main.tf"), Path::new("vars.tf")],
            Path::new("/scratch/.tflint.hcl"),
        ),
        &[
            "--chdir=infra/a",
            "--format=json",
            "--call-module-type=none",
            "--filter=main.tf",
            "--filter=vars.tf",
        ],
        &[("--config", "/scratch/.tflint.hcl")],
    );
    assert_argv(
        &credo_check(
            Path::new(BIN),
            &[Path::new("/scratch/lib/a.ex")],
            Path::new("/scratch/.credo.exs"),
        ),
        &[],
        &[("--config-file", "/scratch/.credo.exs")],
    );
    let txt = Path::new("/scratch/notes.txt");
    assert_argv(
        &keep_sorted_check(Path::new(BIN), &[txt]),
        &[],
        &[("--mode", "lint")],
    );
    assert_argv(
        &keep_sorted_fix(Path::new(BIN), &[txt]),
        &[],
        &[("--mode", "fix")],
    );
    assert_argv(
        &typos_check(Path::new(BIN), &[txt], None),
        &["--isolated", "--"],
        &[("--format", "json")],
    );
    let config = Some(Path::new("/scratch/typos.toml"));
    assert_argv(
        &typos_check(Path::new(BIN), &[txt], config),
        &["--isolated", "--"],
        &[("--config", "/scratch/typos.toml"), ("--format", "json")],
    );
}

#[test]
fn file_family_lint_checks_are_check_only_part5() {
    let txt = Path::new("/scratch/notes.txt");
    let config = Some(Path::new("/scratch/typos.toml"));
    assert_argv(
        &typos_fix(Path::new(BIN), &[txt], config),
        &[
            "--isolated",
            "--write-changes",
            "--no-check-filenames",
            "--",
        ],
        &[("--config", "/scratch/typos.toml"), ("--format", "silent")],
    );
}

#[test]
fn nix_tools_pin_their_flags() {
    let nix = Path::new("/scratch/-a.nix");
    assert_argv(
        &deadnix_check(Path::new(BIN), &[nix], false, false),
        &[
            "--fail",
            "--no-lambda-arg",
            "--no-lambda-pattern-names",
            "--",
        ],
        &[("-o", "json")],
    );
    assert_argv(
        &deadnix_check(Path::new(BIN), &[nix], true, true),
        &["--fail", "--"],
        &[("-o", "json")],
    );
    let fix = deadnix_fix(Path::new(BIN), &[nix]);
    assert_argv(&fix, &["--edit"], &[]);
    assert_order(&fix, &["--", "/scratch/-a.nix"]);
}

#[test]
fn hadolint_never_overrides_the_user_policy() {
    let invocation = hadolint_check(
        Path::new(BIN),
        &[Path::new("-t")],
        Path::new("/scratch/.hadolint.yaml"),
    );
    let argv = argv_strings(&invocation);
    let flags = &argv[..argv.len() - 1];
    for banned in [
        "-t",
        "--failure-threshold",
        "--no-fail",
        "--ignore",
        "--disable-ignore-pragma",
    ] {
        assert!(!flags.contains(&banned.to_owned()), "{banned} in {argv:?}");
    }
    assert_eq!(argv[argv.len() - 2], "--");
    assert_eq!(invocation.cwd_rel, "");
}

#[test]
fn fixed_args_match_recorded_invocations() {
    let file = Path::new(FILE);
    let cases: &[(&[&str], Invocation)] = &[
        (
            GOOGLE_JAVA_FORMAT_CHECK_ARGS,
            google_java_format_check(Path::new(BIN), &[file]),
        ),
        (RUBOCOP_ARGS, rubocop_check(Path::new(BIN), &[file], None)),
        (
            KEEP_SORTED_CHECK_ARGS,
            keep_sorted_check(Path::new(BIN), &[file]),
        ),
        (
            KEEP_SORTED_FIX_ARGS,
            keep_sorted_fix(Path::new(BIN), &[file]),
        ),
        (
            NOTEBOOK_OUTPUTS_CHECK_ARGS,
            notebook_outputs_check(Path::new(BIN), &[file]),
        ),
        (
            NOTEBOOK_OUTPUTS_FIX_ARGS,
            notebook_outputs_fix(Path::new(BIN), &[file]),
        ),
    ];
    for entry in cases {
        let args = &entry.0;
        let invocation = &entry.1;
        assert_argv(invocation, args, &[]);
        assert_eq!(invocation.cwd_rel, "");
    }
}

#[test]
fn batch_argv_counts_bytes_and_utf16_units() {
    assert_eq!(argv_sizes(OsStr::new("")), (0, 0));
    assert_eq!(argv_sizes(OsStr::new("abc")), (3, 3));
    assert_eq!(argv_sizes(OsStr::new("--mode")), (6, 6));
    assert_eq!(argv_sizes(OsStr::new("\u{e9}")), (2, 1));
    assert_eq!(argv_sizes(OsStr::new("\u{5b57}")), (3, 1));
    assert_eq!(argv_sizes(OsStr::new("\u{1f980}")), (4, 2));
}

fn batch_cost(head: &[OsString], batch: &[&Path]) -> (usize, usize) {
    let mut bytes = 0usize;
    let mut units = 0usize;
    for arg in head
        .iter()
        .map(OsString::as_os_str)
        .chain(batch.iter().map(|file| file.as_os_str()))
    {
        let (argument_bytes, argument_units) = argv_sizes(arg);
        bytes += argument_bytes + 1;
        units += argument_units + 1;
    }
    (bytes, units)
}

#[test]
fn batches_keep_input_order_under_a_small_budget() {
    let head = vec![
        OsString::from("/bin/tool"),
        OsString::from("--mode"),
        OsString::from("lint"),
    ];
    let owned: Vec<PathBuf> = (0..8)
        .map(|index| PathBuf::from(format!("/s/notes-{index}.txt")))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let batches = plan_batches_with_budget(&head, &refs, 80);
    assert!(batches.len() > 1, "small budget forces batches");
    let roundtrip: Vec<&Path> = batches.iter().flatten().copied().collect();
    assert_eq!(roundtrip, refs);
    for batch in &batches {
        assert!(!batch.is_empty(), "{batch:?}");
        let (bytes, units) = batch_cost(&head, batch);
        assert!(bytes <= 80, "bytes {bytes} fit");
        assert!(units <= 80, "units {units} fit");
    }
}

#[test]
fn a_small_selection_stays_on_one_spawn() {
    let head = vec![OsString::from("/bin/tool")];
    let owned: Vec<PathBuf> = (0..3)
        .map(|index| PathBuf::from(format!("/s/notes-{index}.txt")))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    assert_eq!(plan_batches(&head, &refs), vec![refs]);
}

#[test]
fn an_empty_selection_keeps_one_spawn() {
    let head = vec![OsString::from("/bin/tool")];
    let batches: Vec<Vec<&Path>> = plan_batches(&head, &[]);
    assert_eq!(batches.len(), 1);
    let actual = &batches[0];
    assert!(actual.is_empty(), "{actual:?}");
}

#[test]
fn an_oversized_file_travels_alone() {
    let head = vec![OsString::from("/bin/tool")];
    let big = PathBuf::from(format!("/s/{}.txt", "x".repeat(300)));
    let small = PathBuf::from("/s/a.txt");
    let refs = vec![big.as_path(), small.as_path()];
    let batches = plan_batches_with_budget(&head, &refs, 100);
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0], vec![big.as_path()]);
    assert_eq!(batches[1], vec![small.as_path()]);
}

#[test]
fn argv_budget_shrinks_behind_batch_launchers() {
    assert_eq!(
        argv_budget(OsStr::new("/bin/tool.bat")),
        LAUNCHER_BATCH_BUDGET
    );
    assert_eq!(
        argv_budget(OsStr::new("C:\\bin\\TOOL.CMD")),
        LAUNCHER_BATCH_BUDGET
    );
    assert_eq!(
        argv_budget(OsStr::new("C:\\bin\\tool.exe")),
        ARGV_BATCH_BUDGET
    );
    assert_eq!(argv_budget(OsStr::new("/bin/tool")), ARGV_BATCH_BUDGET);
    assert!(!is_batch_launcher(OsStr::new("/bin/bat")));
}

#[test]
fn windows_limit_is_tighter_for_launchers() {
    assert_eq!(
        windows_argv_limit(OsStr::new("tool.bat")),
        Some(LAUNCHER_COMMAND_LINE_LIMIT)
    );
    assert_eq!(
        windows_argv_limit(OsStr::new("tool.exe")),
        Some(WINDOWS_COMMAND_LINE_LIMIT)
    );
    const {
        assert!(ARGV_BATCH_BUDGET < WINDOWS_COMMAND_LINE_LIMIT);
        assert!(LAUNCHER_BATCH_BUDGET < LAUNCHER_COMMAND_LINE_LIMIT);
        assert!(LAUNCHER_COMMAND_LINE_LIMIT < WINDOWS_COMMAND_LINE_LIMIT);
    }
    assert_eq!(
        native_argv_limit(OsStr::new("tool")).is_some(),
        cfg!(windows)
    );
}

#[test]
fn plan_batches_honours_launcher_budget() {
    let head = vec![OsString::from("/bin/tool.bat"), OsString::from("--check")];
    let owned: Vec<PathBuf> = (0..200)
        .map(|index| PathBuf::from(format!("/s/{index:04}-{}.txt", "p".repeat(60))))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let batches = plan_batches(&head, &refs);
    assert!(batches.len() > 2, "launcher budget forces batches");
    let roundtrip: Vec<&Path> = batches.iter().flatten().copied().collect();
    assert_eq!(roundtrip, refs);
    for batch in &batches {
        let (bytes, units) = batch_cost(&head, batch);
        assert!(bytes <= LAUNCHER_BATCH_BUDGET, "bytes {bytes} fit");
        assert!(units <= LAUNCHER_BATCH_BUDGET, "units {units} fit");
    }
}

#[test]
fn file_independent_tools_batch() {
    for tool in [
        "actionlint",
        "keep_sorted",
        "typos",
        "lychee",
        "notebook_outputs",
        "ruff",
        "pydoclint",
        "buildifier",
        "deadnix",
        "xml_check",
        "selene",
    ] {
        assert_eq!(transport_for(tool), ArgTransport::Batched, "{tool}");
    }
    for tool in [
        "ty",
        "scalafix",
        "spotbugs",
        "fsharplint",
        "rustfmt",
        "clang_tidy",
        "staticcheck",
        "biome",
        "eslint",
    ] {
        assert_eq!(transport_for(tool), ArgTransport::Single, "{tool}");
    }
}

#[test]
fn batched_probe_spawns_deliver_every_byte() {
    let probe = dx_testing::process_probe();
    let session = tempfile::TempDir::new().expect("scratch");
    let ambient: Vec<(OsString, OsString)> = Vec::new();
    let env = crate::exec::hermetic_env(session.path(), &[], &ambient);
    let head = vec![probe.into_os_string(), OsString::from("--print-argv")];
    let owned: Vec<OsString> = (0..400)
        .map(|index| {
            OsString::from(format!(
                "--stderr-text=padded-{index:04}-{}",
                "n".repeat(100)
            ))
        })
        .collect();
    let file_refs: Vec<&Path> = owned.iter().map(Path::new).collect();
    let batches = plan_batches(&head, &file_refs);
    assert!(batches.len() > 1, "oversized selection splits");
    let mut delivered: Vec<String> = Vec::new();
    for batch in &batches {
        let mut argv = head.clone();
        argv.extend(batch.iter().map(|file| file.as_os_str().to_owned()));
        let mut bytes = 0usize;
        let mut units = 0usize;
        for arg in &argv {
            let (argument_bytes, argument_units) = argv_sizes(arg.as_os_str());
            bytes += argument_bytes + 1;
            units += argument_units + 1;
        }
        assert!(bytes <= ARGV_BATCH_BUDGET, "bytes {bytes} fit");
        assert!(units <= ARGV_BATCH_BUDGET, "units {units} fit");
        let out = crate::exec::spawn(&argv, session.path(), &env).expect("probe runs");
        assert_eq!(out.code, Some(0));
        let mut lines: Vec<String> = String::from_utf8(out.stdout)
            .expect("probe prints text")
            .split('\n')
            .map(str::to_owned)
            .collect();
        lines.pop();
        delivered.extend(lines);
    }
    let mut expected: Vec<String> = Vec::new();
    for batch in &batches {
        expected.push("--print-argv".to_owned());
        expected.extend(batch.iter().map(|file| file.to_string_lossy().into_owned()));
    }
    assert_eq!(delivered, expected);
}

#[test]
fn probe_spawn_preserves_shell_metacharacters() {
    let probe = dx_testing::process_probe();
    let session = tempfile::TempDir::new().expect("scratch");
    let ambient: Vec<(OsString, OsString)> = Vec::new();
    let env = crate::exec::hermetic_env(session.path(), &[], &ambient);
    let tricky = vec![
        OsString::from("--stderr-text=with space"),
        OsString::from("--stderr-text=quote\"back\\slash'tick`dollar$"),
        OsString::from("--stderr-text=uni\u{e7}\u{f8}d\u{e9}-\u{5b57}-\u{1f980}"),
        OsString::from("--stderr-text="),
        OsString::from("--stderr-text=--mode"),
    ];
    let mut argv = vec![probe.into_os_string(), OsString::from("--print-argv")];
    argv.extend(tricky.clone());
    let out = crate::exec::spawn(&argv, session.path(), &env).expect("probe runs");
    assert_eq!(out.code, Some(0));
    assert_eq!(out.stderr, b"--mode");
    let mut lines: Vec<String> = String::from_utf8(out.stdout)
        .expect("probe prints text")
        .split('\n')
        .map(str::to_owned)
        .collect();
    lines.pop();
    let expected: Vec<String> = core::iter::once("--print-argv".to_owned())
        .chain(tricky.iter().map(|arg| arg.to_string_lossy().into_owned()))
        .collect();
    assert_eq!(lines, expected);
}

#[test]
fn spotbugs_check_loads_security_plugin_by_plugin_list() {
    let java = Path::new("/scratch/src/Hello.java");
    let plugin = Path::new("/scratch/findsecbugs-plugin.jar");
    let invocation =
        spotbugs_check(Path::new(BIN), &[java], &[], &[plugin], "max", None).expect("plugin");
    assert_argv(
        &invocation,
        &["-textui", "-sarif"],
        &[("-pluginList", "/scratch/findsecbugs-plugin.jar")],
    );
}

#[test]
fn spotbugs_check_rejects_aux_jar_that_cannot_be_joined() {
    let bad = if cfg!(windows) {
        "/scratch/a\".jar"
    } else {
        "/scratch/a:b.jar"
    };
    let java = Path::new("/scratch/src/Hello.java");
    assert!(spotbugs_check(Path::new(BIN), &[java], &[Path::new(bad)], &[], "default", None).is_err());
    let colon_target = Path::new("/scratch/src/He:llo.java");
    assert!(spotbugs_check(Path::new(BIN), &[colon_target], &[], &[], "default", None).is_ok());
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature must match the fallible callback it is passed as"
)]
fn infallible(invocation: Invocation) -> Result<Invocation, core::convert::Infallible> {
    Ok(invocation)
}

#[test]
fn invocation_batches_count_per_file_flags() {
    let root = PathBuf::from("/scratch/root");
    let owned: Vec<PathBuf> = (0..400)
        .map(|index| {
            PathBuf::from(format!(
                "/scratch/root/p/{index:04}-{}.proto",
                "q".repeat(60)
            ))
        })
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let build = |files: &[&Path]| infallible(buf_format_fix(Path::new(BIN), files, &root));
    let batches = plan_invocation_batches(&refs, build).expect("planned");
    assert!(batches.len() > 1, "per-file flags force more batches");
    let roundtrip: Vec<&Path> = batches.iter().flatten().copied().collect();
    assert_eq!(roundtrip, refs);
    for batch in &batches {
        let (bytes, units) = argv_cost(&buf_format_fix(Path::new(BIN), batch, &root).argv);
        assert!(bytes <= ARGV_BATCH_BUDGET, "bytes {bytes} fit");
        assert!(units <= ARGV_BATCH_BUDGET, "units {units} fit");
    }
}

#[test]
fn invocation_batches_keep_order_and_isolate_oversized() {
    let huge = PathBuf::from(format!("/s/{}", "h".repeat(500)));
    let small: Vec<PathBuf> = (0..6)
        .map(|index| PathBuf::from(format!("/s/{index}.txt")))
        .collect();
    let refs: Vec<&Path> = vec![
        small[0].as_path(),
        small[1].as_path(),
        huge.as_path(),
        small[2].as_path(),
        small[3].as_path(),
        small[4].as_path(),
        small[5].as_path(),
    ];
    let build = |files: &[&Path]| infallible(keep_sorted_fix(Path::new(BIN), files));
    let batches = plan_invocation_batches_with_budget(&refs, build, 200).expect("planned");
    let roundtrip: Vec<&Path> = batches.iter().flatten().copied().collect();
    assert_eq!(roundtrip, refs);
    assert!(batches.contains(&vec![huge.as_path()]), "{batches:?}");
    let empty = plan_invocation_batches(&[], build).expect("planned");
    assert_eq!(empty, vec![Vec::<&Path>::new()]);
    let failing = plan_invocation_batches(&refs, |_: &[&Path]| Err::<Invocation, _>("no build"));
    assert_eq!(failing, Err("no build"));
}

#[test]
fn invocation_batches_respect_launcher_budget() {
    let owned: Vec<PathBuf> = (0..200)
        .map(|index| PathBuf::from(format!("/s/{index:04}-{}.txt", "p".repeat(60))))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let build = |files: &[&Path]| infallible(keep_sorted_fix(Path::new("/bin/tool.cmd"), files));
    let batches = plan_invocation_batches(&refs, build).expect("planned");
    assert!(batches.len() > 2, "launcher budget forces batches");
    for batch in &batches {
        let (bytes, units) = argv_cost(&keep_sorted_fix(Path::new("/bin/tool.cmd"), batch).argv);
        assert!(bytes <= LAUNCHER_BATCH_BUDGET, "bytes {bytes} fit");
        assert!(units <= LAUNCHER_BATCH_BUDGET, "units {units} fit");
    }
}

#[test]
fn kubeconform_pins_local_schema_locations() {
    let config_path = Path::new("/scratch/cfg/k.kubeconform.json");
    let config =
        kubeconform_config(config_path, KUBECONFORM_CONFIG.as_bytes()).expect("config parses");
    assert_eq!(
        config.core_dir,
        Path::new("/scratch/cfg").join("k.kubeconform").join("core")
    );
    let doc = Path::new("/scratch/dx-kubeconform/docs/0.yaml");
    let invocation = kubeconform_check(Path::new(BIN), &config, &[doc]).expect("argv");
    let core = format!(
        "{}/{{{{.ResourceKind}}}}{{{{.KindSuffix}}}}.json",
        config.core_dir.display()
    )
    .replace('\\', "/");
    let crd = format!(
        "{}/{{{{.Group}}}}/{{{{.ResourceKind}}}}_{{{{.ResourceAPIVersion}}}}.json",
        config.crd_dir.display()
    )
    .replace('\\', "/");
    assert_argv(
        &invocation,
        &["-strict"],
        &[
            ("-output", "json"),
            ("-kubernetes-version", "1.31.0"),
            ("-skip", "CustomThing,Other"),
            ("-schema-location", core.as_str()),
            ("-schema-location", crd.as_str()),
        ],
    );
    assert!(
        !argv_strings(&invocation)
            .iter()
            .any(|arg| arg.contains("ignore-missing-schemas"))
    );
    let loose = r#"{"kubernetes_version":"1.31.0","core_dir":"c","crd_dir":"d"}"#;
    let config = kubeconform_config(config_path, loose.as_bytes()).expect("defaults");
    let argv = argv_strings(&kubeconform_check(Path::new(BIN), &config, &[doc]).expect("argv"));
    assert!(!argv.contains(&"-skip".to_owned()));
    assert!(argv.contains(&"-schema-location".to_owned()));
}

#[test]
fn kubeconform_config_refuses_remote_or_escaping_locations() {
    let config_path = Path::new("/scratch/cfg/k.kubeconform.json");
    for (core, wanted) in [
        ("default", "local directory"),
        ("https://example.com/schemas", "local directory"),
        ("../up", "relative forward-slash"),
        ("/abs", "relative forward-slash"),
        ("a\\\\b", "relative forward-slash"),
        ("", "relative forward-slash"),
    ] {
        let text =
            format!(r#"{{"kubernetes_version":"1.31.0","core_dir":"{core}","crd_dir":"d"}}"#);
        let err = kubeconform_config(config_path, text.as_bytes()).expect_err(core);
        assert!(err.contains(wanted), "{core}: {err}");
    }
    let bad = [
        r#"{"kubernetes_version":"1.31.0","core_dir":"c","crd_dir":"d","extra":1}"#,
        r#"{"kubernetes_version":"","core_dir":"c","crd_dir":"d"}"#,
        r#"{"kubernetes_version":"1.31.0","skip_kinds":["a,b"],"core_dir":"c","crd_dir":"d"}"#,
        r#"{"kubernetes_version":"1.31.0","core_dir":"c"}"#,
    ];
    for text in bad {
        assert!(
            kubeconform_config(config_path, text.as_bytes()).is_err(),
            "{text}"
        );
    }
    let ok = r#"{"kubernetes_version":"1.31.0","core_dir":"c","crd_dir":"d"}"#;
    assert!(kubeconform_config(Path::new("/scratch/cfg/k.json"), ok.as_bytes()).is_err());
    let remote = KubeconformConfig {
        kubernetes_version: "1.31.0".to_owned(),
        skip_kinds: Vec::new(),
        core_dir: PathBuf::from("https://example.com"),
        crd_dir: PathBuf::from("/d"),
    };
    assert!(kubeconform_check(Path::new(BIN), &remote, &[]).is_err());
}

#[test]
fn flatc_check_parses_one_schema_and_writes_nothing() {
    let invocation = flatc_check(
        Path::new(BIN),
        Path::new("/scratch/a/x.fbs"),
        Path::new("/scratch"),
        Path::new("/scratch/out"),
    );
    assert_argv(
        &invocation,
        &["-M", "--cpp", "--warnings-as-errors"],
        &[("-o", "/scratch/out"), ("-I", "/scratch")],
    );
    assert_eq!(invocation.cwd_rel, "");
}

#[test]
fn helm_argv_keeps_value_order_and_never_fetches() {
    let values = [Path::new("/c/a.yaml"), Path::new("/c/b.yaml")];
    let lint = helm_lint(Path::new(BIN), Path::new("/c"), &values, "1.31.0");
    assert_argv(
        &lint,
        &["lint", "--quiet"],
        &[
            ("--kube-version", "1.31.0"),
            ("-f", "/c/a.yaml"),
            ("-f", "/c/b.yaml"),
        ],
    );
    let template = helm_template(
        Path::new(BIN),
        "dx",
        "default",
        Path::new("/c"),
        &values,
        "1.31.0",
    );
    assert_argv(
        &template,
        &["template", "dx"],
        &[
            ("--namespace", "default"),
            ("--kube-version", "1.31.0"),
            ("-f", "/c/a.yaml"),
            ("-f", "/c/b.yaml"),
        ],
    );
    for invocation in [&lint, &template] {
        assert_order(invocation, &["/c/a.yaml", "/c/b.yaml"]);
        let argv = argv_strings(invocation);
        for forbidden in [
            "dependency",
            "repo",
            "pull",
            "--repo",
            "--dependency-update",
        ] {
            assert!(!argv.iter().any(|arg| arg == forbidden), "{forbidden}");
        }
    }
}

#[test]
fn helm_is_a_single_transport_tool() {
    assert_eq!(transport_for("helm"), ArgTransport::Single);
}

#[test]
fn dialyzer_check_orders_plts_before_options_and_reads_beams_from_the_input_list() {
    let invocation = dialyzer_check(
        Path::new(BIN),
        &[Path::new("/s/pa")],
        &[Path::new("/s/core.plt"), Path::new("/s/ext.plt")],
        Path::new("/s/beams.txt"),
    );
    assert_argv(
        &invocation,
        &[
            "--no_check_plt",
            "--no_indentation",
            "--fullpath",
            "-Wunmatched_returns",
            "-Wmissing_return",
            "-Wextra_return",
            "-Werror_handling",
            "-Wunderspecs",
        ],
        &[
            ("-pa", "/s/pa"),
            ("--plts", "/s/core.plt"),
            ("--error_location", "column"),
            ("--input_list_file", "/s/beams.txt"),
        ],
    );
    assert_order(&invocation, &["--plts", "--no_check_plt"]);
    let bare = dialyzer_check(Path::new(BIN), &[], &[], Path::new("/s/beams.txt"));
    assert!(!argv_strings(&bare).contains(&"--plts".to_owned()));
    assert!(!argv_strings(&bare).contains(&"-pa".to_owned()));
    assert!(!argv_strings(&bare).contains(&"--".to_owned()));
}

#[test]
fn dialyzer_input_list_puts_one_beam_per_line_in_order() {
    assert_eq!(
        dialyzer_input_list(&[Path::new("/s/b.beam"), Path::new("/s/a.beam")]),
        "/s/b.beam\n/s/a.beam\n"
    );
    assert_eq!(dialyzer_input_list(&[]), "");
}

#[test]
fn phpcs_check_always_names_the_standard_and_puts_paths_after_the_separator() {
    let paths = [Path::new("/s/a.php"), Path::new("/s/b.php")];
    let consumer = phpcs_check(Path::new(BIN), OsStr::new("/s/phpcs.xml"), &paths);
    assert_argv(
        &consumer,
        &["--report=json", "--no-cache", "--standard=/s/phpcs.xml"],
        &[],
    );
    assert_order(&consumer, &["--", "/s/a.php", "/s/b.php"]);
    let bare = phpcs_check(Path::new(BIN), OsStr::new("PSR12"), &paths);
    assert_argv(&bare, &["--standard=PSR12"], &[]);
    assert_order(&bare, &["--", "/s/a.php"]);
}

#[test]
fn phpstan_check_passes_the_config_and_puts_paths_after_the_separator() {
    let invocation = phpstan_check(
        Path::new(BIN),
        Path::new("/s/phpstan.neon"),
        Some(Path::new("/s/ext/autoload.php")),
        &[Path::new("/s/a.php"), Path::new("/s/b.php")],
    );
    assert_argv(
        &invocation,
        &["analyse", "--no-interaction", "--error-format=json", "--"],
        &[("-c", "/s/phpstan.neon"), ("-a", "/s/ext/autoload.php")],
    );
    assert_order(&invocation, &["--", "/s/a.php", "/s/b.php"]);
}

#[test]
fn phpstan_neon_includes_the_consumer_config_and_pins_our_values() {
    let neon = phpstan_neon(
        Some(Path::new("/s/phpstan.neon")),
        5,
        Path::new("/s/.tmp"),
        &[Path::new("/s/scan"), Path::new("/s/pkg")],
        Some(Path::new("/s/ext")),
    );
    for fragment in [
        "includes:\n    - '/s/phpstan.neon'\n",
        "tmpDir: '/s/.tmp'",
        "- '/s/scan'\n        - '/s/pkg'",
        "maximumNumberOfProcesses: 1",
    ] {
        assert!(neon.contains(fragment), "{fragment} in {neon}");
    }
    let bare = phpstan_neon(None, 5, Path::new("/s/.tmp"), &[], None);
    assert!(
        bare.contains("level: 5")
            && !bare.contains("includes")
            && !bare.contains("scanDirectories")
    );
    let odd = phpstan_neon(None, 5, Path::new("/s/a'b"), &[], None);
    assert!(odd.contains("'/s/a''b'"), "{odd}");
    let windows = phpstan_neon(None, 5, Path::new("C:\\s\\tmp"), &[], None);
    assert!(windows.contains("tmpDir: 'C:\\s\\tmp'"), "{windows}");
}

#[test]
fn phpstan_neon_adds_unused_public_only_without_a_consumer_config() {
    let neon = phpstan_neon(
        None,
        5,
        Path::new("/s/.tmp"),
        &[],
        Some(Path::new("/s/ext")),
    )
    .replace("\\\\", "/")
    .replace('\\', "/");
    assert!(
        neon.starts_with("includes:\n    - '/s/ext/unused-public/config/extension.neon'\n"),
        "{neon}"
    );
    assert!(!neon.contains("bootstrapFiles"), "{neon}");
    assert!(
        neon.contains("unused_public:\n        methods: true"),
        "{neon}"
    );
    let consumer = phpstan_neon(
        Some(Path::new("/s/phpstan.neon")),
        5,
        Path::new("/s/.tmp"),
        &[],
        Some(Path::new("/s/ext")),
    );
    assert!(!consumer.contains("unused"), "{consumer}");
}

#[test]
fn ansible_lint_fix_rewrites_in_place_offline() {
    let file = Path::new("/scratch/site.yml");
    let context = AnsibleLintContext {
        config: Some(Path::new("/scratch/.ansible-lint")),
        collections: &[],
        project_dir: Path::new("/scratch"),
    };
    assert_argv(
        &ansible_lint_fix(Path::new(BIN), &[file], &context, false),
        &["--offline", "--fix=yaml,key-order,jinja"],
        &[
            ("--project-dir", "/scratch"),
            ("-c", "/scratch/.ansible-lint"),
        ],
    );
}

#[test]
fn ansible_lint_unsafe_fix_runs_every_transform() {
    let file = Path::new("/scratch/site.yml");
    let context = AnsibleLintContext {
        config: None,
        collections: &[],
        project_dir: Path::new("/scratch"),
    };
    let safe = argv_strings(&ansible_lint_fix(Path::new(BIN), &[file], &context, false));
    let all = argv_strings(&ansible_lint_fix(Path::new(BIN), &[file], &context, true));
    assert!(!safe.contains(&"--fix=all".to_owned()));
    assert!(all.contains(&"--fix=all".to_owned()));
}

#[test]
fn check_jsonschema_argv_is_offline_and_verbose() {
    let first = Path::new("/scratch/a.yaml");
    let second = Path::new("/scratch/b.yaml");
    assert_argv(
        &check_jsonschema_check(
            Path::new(BIN),
            Path::new("/scratch/refs.json"),
            Path::new("/cfg/s.json"),
            "yaml",
            &[first, second],
        ),
        &["--no-cache", "--verbose", "--verbose", "--"],
        &[
            ("--dx-ref-map", "/scratch/refs.json"),
            ("--schemafile", "/cfg/s.json"),
            ("--output-format", "json"),
            ("--force-filetype", "yaml"),
        ],
    );
    assert_eq!(transport_for("check_jsonschema"), ArgTransport::Batched);
}

#[test]
fn luals_check_keeps_every_write_below_the_work_directory() {
    let invocation = luals_check(
        Path::new(BIN),
        Path::new("/s"),
        Path::new("/s/.dx-luals"),
        Path::new("/s/.dx-luals/check.json"),
        Path::new("/s/.dx-luals/luarc.json"),
    );
    assert_argv(
        &invocation,
        &[
            "--check=/s",
            "--checklevel=Warning",
            "--check_format=json",
            "--check_out_path=/s/.dx-luals/check.json",
            "--logpath=/s/.dx-luals/log",
            "--metapath=/s/.dx-luals/meta",
            "--configpath=/s/.dx-luals/luarc.json",
        ],
        &[],
    );
}

#[test]
fn luals_luarc_lets_our_keys_win_over_the_consumer_config() {
    let consumer: serde_json::Value = serde_json::from_str(
        r#"{"$schema":"x","runtime.version":"LuaJIT","workspace.library":["/elsewhere"],"diagnostics.globals":["vim"]}"#,
    )
    .unwrap();
    let text = luals_luarc(&consumer, Some(Path::new("/s/dx-luals/mod")), &["dx-luals"]);
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["runtime.version"], "Lua 5.4");
    assert_eq!(
        parsed["workspace.library"],
        serde_json::json!(["/s/dx-luals/mod"])
    );
    assert_eq!(parsed["diagnostics.globals"], serde_json::json!(["vim"]));
    assert_eq!(parsed["diagnostics.libraryFiles"], "Disable");
    assert_eq!(parsed["workspace.checkThirdParty"], false);
    assert_eq!(
        parsed["workspace.ignoreDir"],
        serde_json::json!(["dx-luals"])
    );
    assert!(parsed.get("$schema").is_none());
    let bare: serde_json::Value =
        serde_json::from_str(&luals_luarc(&serde_json::json!({}), None, &[])).unwrap();
    assert_eq!(bare["workspace.library"], serde_json::json!([]));
}

#[test]
fn capnp_check_compiles_to_stdout_inside_one_import_root() {
    let invocation = capnp_check(
        Path::new(BIN),
        Path::new("pkg/x.capnp"),
        Path::new("/scratch"),
    );
    assert_argv(
        &invocation,
        &["compile", "--no-standard-import", "-o-"],
        &[("-I", "/scratch"), ("--src-prefix", "/scratch")],
    );
    assert_eq!(invocation.cwd_rel, "");
}

#[test]
fn sorbet_check_ignores_the_source_tree_config_and_takes_every_path_after_a_separator() {
    let invocation = sorbet_check(
        Path::new(BIN),
        &[Path::new("/s/a.rb"), Path::new("/s/dx-sorbet/dep/b.rb")],
    );
    assert_argv(&invocation, &["--no-config", "--"], &[]);
    assert!(
        !argv_strings(&invocation)
            .iter()
            .any(|arg| arg.contains("cache-dir"))
    );
}

#[test]
fn jet_check_writes_only_the_report() {
    let invocation = jet_check(
        Path::new(BIN),
        Path::new("/s/dx-jet/config.toml"),
        Path::new("/s"),
        Path::new("/s/.dx-jet/report.json"),
    );
    assert_argv(
        &invocation,
        &[],
        &[
            ("--config", "/s/dx-jet/config.toml"),
            ("--scratch", "/s"),
            ("--report", "/s/.dx-jet/report.json"),
        ],
    );
}

#[test]
fn julialint_check_names_the_files_and_writes_only_the_report() {
    let invocation = julialint_check(
        Path::new(BIN),
        Path::new("/s"),
        Path::new("/s/.dx-julialint/report.json"),
        Path::new("/s/JuliaLint.toml"),
        &[Path::new("/s/a.jl"), Path::new("/s/b.jl")],
    );
    assert_argv(
        &invocation,
        &[],
        &[
            ("--scratch", "/s"),
            ("--report", "/s/.dx-julialint/report.json"),
            ("--config", "/s/JuliaLint.toml"),
        ],
    );
}

#[test]
fn thrift_check_is_strict_verbose_and_writes_only_to_out() {
    let invocation = thrift_check(
        Path::new(BIN),
        Path::new("/scratch/pkg/x.thrift"),
        Path::new("/scratch"),
        Path::new("/scratch/.dx-thrift-out"),
    );
    assert_argv(
        &invocation,
        &["-strict", "-v"],
        &[
            ("-I", "/scratch"),
            ("-out", "/scratch/.dx-thrift-out"),
            ("--gen", "json"),
        ],
    );
    assert_eq!(invocation.cwd_rel, "");
}

#[test]
fn avro_check_runs_idl_alone_and_schemas_after_their_deps() {
    let idl = avro_check(
        Path::new(BIN),
        Path::new("/s/a.avdl"),
        &[Path::new("/s/b.avsc")],
        Path::new("/s/out"),
    );
    assert_argv(&idl, &["idl2schemata", "/s/a.avdl", "/s/out"], &[]);
    assert!(!argv_strings(&idl).contains(&"/s/b.avsc".to_owned()));
    let schema = avro_check(
        Path::new(BIN),
        Path::new("/s/a.avsc"),
        &[Path::new("/s/b.avsc")],
        Path::new("/s/out"),
    );
    assert_argv(&schema, &["compile", "schema"], &[]);
    assert_order(&schema, &["/s/b.avsc", "/s/a.avsc"]);
}

#[test]
fn terraform_init_chdirs_first_and_repeats_plugin_dir_in_order() {
    let invocation = terraform_init(
        Path::new(BIN),
        Path::new("/scratch/infra"),
        &[Path::new("/m/b"), Path::new("/m/a")],
    );
    assert_argv(
        &invocation,
        &["-backend=false", "-input=false", "-json"],
        &[],
    );
    assert_order(
        &invocation,
        &[
            "-chdir=/scratch/infra",
            "init",
            "-plugin-dir=/m/b",
            "-plugin-dir=/m/a",
        ],
    );
}

#[test]
fn terraform_validate_chdirs_before_the_subcommand() {
    let invocation = terraform_validate(Path::new(BIN), Path::new("/scratch/infra"));
    assert_argv(&invocation, &["-json"], &[]);
    assert_order(&invocation, &["-chdir=/scratch/infra", "validate"]);
}

#[test]
fn trivy_config_runs_offline_against_the_cache_dir() {
    let invocation = trivy_config_check(
        Path::new(BIN),
        Path::new("/scratch/Dockerfile"),
        Path::new("/cache/trivy"),
        &["HIGH", "CRITICAL"],
    );
    assert_argv(
        &invocation,
        &["config", "--quiet", "--skip-check-update", "--"],
        &[
            ("--format", "json"),
            ("--exit-code", "0"),
            ("--severity", "HIGH,CRITICAL"),
            ("--cache-dir", "/cache/trivy"),
        ],
    );
}

#[test]
fn trivy_image_config_scans_the_layout_offline() {
    let invocation = trivy_image_config_check(
        Path::new(BIN),
        Path::new("/scratch/image"),
        Path::new("/cache/trivy"),
    );
    assert_argv(
        &invocation,
        &[
            "image",
            "--quiet",
            "--skip-db-update",
            "--skip-check-update",
            "--offline-scan",
        ],
        &[
            ("--format", "json"),
            ("--exit-code", "0"),
            ("--scanners", "secret"),
            ("--image-config-scanners", "misconfig,secret"),
            ("--cache-dir", "/cache/trivy"),
            ("--input", "/scratch/image"),
        ],
    );
}

#[test]
fn container_structure_test_uses_the_tar_driver() {
    let invocation = container_structure_test_check(
        Path::new(BIN),
        Path::new("/scratch/image.tar"),
        &[Path::new("/w/a.yaml"), Path::new("/w/b.yaml")],
    );
    assert_argv(
        &invocation,
        &["test"],
        &[
            ("--driver", "tar"),
            ("--output", "json"),
            ("--image", "/scratch/image.tar"),
            ("--config", "/w/a.yaml"),
            ("--config", "/w/b.yaml"),
        ],
    );
}

#[test]
fn dscanner_check_pins_the_format_and_reads_only_the_bound_config() {
    let invocation = dscanner_check(
        Path::new(BIN),
        &[Path::new("/scratch/a.d"), Path::new("/scratch/b.d")],
        Path::new("/scratch/cfg/dscanner.ini"),
    );
    assert_eq!(invocation.cwd_rel, "");
    assert_argv(
        &invocation,
        &["--styleCheck"],
        &[
            ("--errorFormat", DSCANNER_FORMAT),
            ("--config", "/scratch/cfg/dscanner.ini"),
        ],
    );
}

#[test]
fn taplo_lint_schema_url_keeps_a_drive_root_verbatim_and_parses_to_it() {
    let lint = taplo_lint(Path::new(BIN), &[Path::new(FILE)], None, Path::new(r"C:\s"));
    let schema = lint
        .argv
        .windows(2)
        .find(|pair| pair[0] == "--schema")
        .map(|pair| pair[1].to_string_lossy().into_owned())
        .expect("schema flag");
    assert!(schema.starts_with(r"file:///C:\s"), "{schema}");
    let parsed = url::Url::parse(&schema).expect("url");
    assert_eq!(parsed.path(), "/C:/s/dx-taplo-lint/schema.json");
}
