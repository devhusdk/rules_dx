use super::{BIN, FILE, argv_strings, assert_argv, assert_order};
use crate::commands::{
    AnsibleLintContext, ArgTransport, DSCANNER_FORMAT, KubeconformConfig, TRIVY_IMAGE_IGNORE_BODY,
    ansible_lint_fix, avro_check, capnp_check, container_structure_test_check, dialyzer_check,
    dialyzer_input_list, dscanner_check, flatc_check, helm_lint, helm_template, jet_check,
    julialint_check, kubeconform_check, kubeconform_config, luals_check, luals_luarc, phpcs_check,
    phpstan_check, phpstan_neon, sorbet_check, taplo_lint, terraform_init, terraform_validate,
    thrift_check, transport_for, trivy_config_check, trivy_image_config_check,
};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const KUBECONFORM_CONFIG: &str = r#"{"kubernetes_version":"1.31.0","skip_kinds":["CustomThing","Other"],"core_dir":"k.kubeconform/core","crd_dir":"k.kubeconform/crd"}"#;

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
        dx_path_core::posix(&config.core_dir)
    );
    let crd = format!(
        "{}/{{{{.Group}}}}/{{{{.ResourceKind}}}}_{{{{.ResourceAPIVersion}}}}.json",
        dx_path_core::posix(&config.crd_dir)
    );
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
    let loose_config = kubeconform_config(config_path, loose.as_bytes()).expect("defaults");
    let argv =
        argv_strings(&kubeconform_check(Path::new(BIN), &loose_config, &[doc]).expect("argv"));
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
        let _unused = kubeconform_config(config_path, text.as_bytes()).expect_err(text);
    }
    let ok = r#"{"kubernetes_version":"1.31.0","core_dir":"c","crd_dir":"d"}"#;
    let _unused = kubeconform_config(Path::new("/scratch/cfg/k.json"), ok.as_bytes())
        .expect_err("config not named k.kubeconform is refused");
    let remote = KubeconformConfig {
        kubernetes_version: "1.31.0".to_owned(),
        skip_kinds: Vec::new(),
        core_dir: PathBuf::from("https://example.com"),
        crd_dir: PathBuf::from("/d"),
    };
    let _unused2 =
        kubeconform_check(Path::new(BIN), &remote, &[]).expect_err("remote core dir is refused");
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
            ("--ignorefile", "dx-trivy-ignore"),
            ("--cache-dir", "/cache/trivy"),
            ("--input", "/scratch/image"),
        ],
    );
}

#[test]
fn trivy_image_config_ignores_only_the_healthcheck_check() {
    let ids: Vec<&str> = TRIVY_IMAGE_IGNORE_BODY.lines().collect();
    assert_eq!(ids, ["DS-0026"]);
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
