use super::{BIN, argv_strings, assert_argv, assert_order};
use crate::commands::{
    AnsibleLintContext, SQLFLUFF_FORMAT_RULES, actionlint_check, ansible_lint_check,
    cfn_lint_check, checkmake_check, cmakelint_check, credo_check, deadnix_check, deadnix_fix,
    gplint_check, graphql_eslint_check, graphql_typecheck, hadolint_check, hlint_check,
    keep_sorted_check, keep_sorted_fix, psscriptanalyzer_check, psscriptanalyzer_format_check,
    psscriptanalyzer_format_fix, redocly_check, rubocop_check, shellcheck_check, sqlfluff_check,
    sqlfluff_format_check, sqlfluff_format_fix, stylelint_check, tflint_check, typos_check,
    typos_fix, zizmor_check,
};
use crate::launch::{LaunchError, ResolvedTool};
use std::path::Path;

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
    let unconfigured = AnsibleLintContext {
        config: None,
        collections: &[],
        project_dir: root,
    };
    let without = ansible_lint_check(Path::new(BIN), &[file], &unconfigured);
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
    let joined = dx_testing::path_value(roots).into_string().expect("utf8");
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
    let gplint_launch = ResolvedTool::direct("gplint", Path::new(BIN));
    let gplint_invocation =
        gplint_check(&gplint_launch, &[feature], Path::new("/scratch/.gplintrc"))
            .expect("resolves");
    assert_argv(
        &gplint_invocation,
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
        &["--force-exclusion"],
        &[
            ("--format", "json"),
            ("--cache", "false"),
            ("--except", "Layout,Lint/ScriptPermission"),
        ],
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
        &actionlint_check(Path::new(BIN), &[workflow], None),
        &["--"],
        &[("-format", "{{json .}}")],
    );
    let config = Path::new("/scratch/.github/actionlint.yaml");
    assert_argv(
        &actionlint_check(Path::new(BIN), &[workflow], Some(config)),
        &["--"],
        &[
            ("-config-file", "/scratch/.github/actionlint.yaml"),
            ("-format", "{{json .}}"),
        ],
    );
    assert_argv(
        &zizmor_check(
            Path::new(BIN),
            &[workflow],
            Path::new("/scratch/dx-zizmor/zizmor.yml"),
            "regular",
        ),
        &["--offline", "--strict-collection", "--"],
        &[
            ("--config", "/scratch/dx-zizmor/zizmor.yml"),
            ("--format", "json"),
            ("--persona", "regular"),
        ],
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
        &["--isolated", "--force-exclude", "--"],
        &[("--format", "json")],
    );
    let config = Some(Path::new("/scratch/typos.toml"));
    assert_argv(
        &typos_check(Path::new(BIN), &[txt], config),
        &["--isolated", "--force-exclude", "--"],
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
            "--force-exclude",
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
