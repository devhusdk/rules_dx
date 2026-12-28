use super::{BIN, FILE, argv_strings};
use crate::commands::{
    AnsibleLintContext, ArgTransport, DSCANNER_FORMAT, Invocation, KubeconformConfig,
    TRIVY_IMAGE_IGNORE_BODY, ansible_lint_fix, avro_check, capnp_check,
    container_structure_test_check, dialyzer_check, dialyzer_input_list, dscanner_check,
    flatc_check, helm_lint, helm_template, jet_check, julialint_check, kubeconform_check,
    kubeconform_config, luals_check, luals_luarc, phpcs_check, phpstan_check, phpstan_neon,
    sorbet_check, taplo_lint, terraform_init, terraform_validate, thrift_check, transport_for,
    trivy_config_check, trivy_image_config_check,
};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const KUBECONFORM_CONFIG: &str = r#"{"kubernetes_version":"1.31.0","skip_kinds":["CustomThing","Other"],"core_dir":"k.kubeconform/core","crd_dir":"k.kubeconform/crd"}"#;

fn cases() -> Vec<(&'static str, Invocation)> {
    let bin = Path::new(BIN);
    let kubeconform_path = Path::new("/scratch/cfg/k.kubeconform.json");
    let strict =
        kubeconform_config(kubeconform_path, KUBECONFORM_CONFIG.as_bytes()).expect("config parses");
    let loose = kubeconform_config(
        kubeconform_path,
        br#"{"kubernetes_version":"1.31.0","core_dir":"c","crd_dir":"d"}"#,
    )
    .expect("defaults");
    let doc = Path::new("/scratch/dx-kubeconform/docs/0.yaml");
    let values = [Path::new("/c/a.yaml"), Path::new("/c/b.yaml")];
    let php = [Path::new("/s/a.php"), Path::new("/s/b.php")];
    let site = Path::new("/scratch/site.yml");
    let configured = AnsibleLintContext {
        config: Some(Path::new("/scratch/.ansible-lint")),
        collections: &[],
        project_dir: Path::new("/scratch"),
    };
    let unconfigured = AnsibleLintContext {
        config: None,
        collections: &[],
        project_dir: Path::new("/scratch"),
    };
    vec![
        (
            "kubeconform with skipped kinds",
            kubeconform_check(bin, &strict, &[doc]).expect("argv"),
        ),
        (
            "kubeconform without skipped kinds",
            kubeconform_check(bin, &loose, &[doc]).expect("argv"),
        ),
        (
            "flatc lint",
            flatc_check(
                bin,
                Path::new("/scratch/a/x.fbs"),
                Path::new("/scratch"),
                Path::new("/scratch/out"),
                true,
            ),
        ),
        (
            "flatc typecheck",
            flatc_check(
                bin,
                Path::new("/scratch/a/x.fbs"),
                Path::new("/scratch"),
                Path::new("/scratch/out"),
                false,
            ),
        ),
        (
            "helm lint",
            helm_lint(bin, Path::new("/c"), &values, Some("1.31.0")),
        ),
        (
            "helm template",
            helm_template(
                bin,
                "dx",
                "default",
                Path::new("/c"),
                &values,
                Some("1.31.0"),
            ),
        ),
        (
            "helm lint without schemas",
            helm_lint(bin, Path::new("/c"), &values, None),
        ),
        (
            "helm template without schemas",
            helm_template(bin, "dx", "default", Path::new("/c"), &values, None),
        ),
        (
            "dialyzer with plts",
            dialyzer_check(
                bin,
                &[Path::new("/s/pa")],
                &[Path::new("/s/core.plt"), Path::new("/s/ext.plt")],
                Path::new("/s/beams.txt"),
            ),
        ),
        (
            "dialyzer bare",
            dialyzer_check(bin, &[], &[], Path::new("/s/beams.txt")),
        ),
        (
            "phpcs with a consumer standard",
            phpcs_check(bin, OsStr::new("/s/phpcs.xml"), &php),
        ),
        (
            "phpcs with a named standard",
            phpcs_check(bin, OsStr::new("PSR12"), &php),
        ),
        (
            "phpstan",
            phpstan_check(
                bin,
                Path::new("/s/phpstan.neon"),
                Some(Path::new("/s/ext/autoload.php")),
                &php,
            ),
        ),
        (
            "ansible-lint safe fix with a config",
            ansible_lint_fix(bin, &[site], &configured, false),
        ),
        (
            "ansible-lint safe fix",
            ansible_lint_fix(bin, &[site], &unconfigured, false),
        ),
        (
            "ansible-lint unsafe fix",
            ansible_lint_fix(bin, &[site], &unconfigured, true),
        ),
        (
            "lua-language-server",
            luals_check(
                bin,
                Path::new("/s"),
                Path::new("/s/.dx-luals"),
                Path::new("/s/.dx-luals/check.json"),
                Path::new("/s/.dx-luals/luarc.json"),
            ),
        ),
        (
            "capnp",
            capnp_check(bin, Path::new("pkg/x.capnp"), Path::new("/scratch")),
        ),
        (
            "sorbet",
            sorbet_check(
                bin,
                &[Path::new("/s/a.rb"), Path::new("/s/dx-sorbet/dep/b.rb")],
            ),
        ),
        (
            "jet",
            jet_check(
                bin,
                Path::new("/s/dx-jet/config.toml"),
                Path::new("/s"),
                Path::new("/s/.dx-jet/report.json"),
            ),
        ),
        (
            "julialint",
            julialint_check(
                bin,
                Path::new("/s"),
                Path::new("/s/.dx-julialint"),
                Path::new("/s/.dx-julialint/report.json"),
                Path::new("/s/JuliaLint.toml"),
                &[Path::new("/s/a.jl"), Path::new("/s/b.jl")],
            ),
        ),
        (
            "thrift",
            thrift_check(
                bin,
                Path::new("/scratch/pkg/x.thrift"),
                Path::new("/scratch"),
                Path::new("/scratch/.dx-thrift-out"),
            ),
        ),
        (
            "avro idl",
            avro_check(
                bin,
                Path::new("/s/a.avdl"),
                &[Path::new("/s/b.avsc")],
                Path::new("/s/out"),
            ),
        ),
        (
            "avro schema",
            avro_check(
                bin,
                Path::new("/s/a.avsc"),
                &[Path::new("/s/b.avsc")],
                Path::new("/s/out"),
            ),
        ),
        (
            "terraform init",
            terraform_init(
                bin,
                Path::new("/scratch/infra"),
                &[Path::new("/m/b"), Path::new("/m/a")],
            ),
        ),
        (
            "terraform validate",
            terraform_validate(bin, Path::new("/scratch/infra")),
        ),
        (
            "trivy config",
            trivy_config_check(
                bin,
                Path::new("/scratch/Dockerfile"),
                Path::new("/cache/trivy"),
                &["HIGH", "CRITICAL"],
            ),
        ),
        (
            "trivy image config",
            trivy_image_config_check(bin, Path::new("/scratch/image"), Path::new("/cache/trivy")),
        ),
        (
            "container-structure-test",
            container_structure_test_check(
                bin,
                Path::new("/scratch/image.tar"),
                &[Path::new("/w/a.yaml"), Path::new("/w/b.yaml")],
            ),
        ),
        (
            "dscanner",
            dscanner_check(
                bin,
                &[Path::new("/scratch/a.d"), Path::new("/scratch/b.d")],
                Path::new("/scratch/cfg/dscanner.ini"),
            ),
        ),
    ]
}

#[test]
fn each_schema_and_infra_tool_runs_its_exact_argv() {
    let owned: Vec<(&str, Vec<String>, String)> = cases()
        .into_iter()
        .map(|(name, invocation)| (name, argv_strings(&invocation), invocation.cwd_rel))
        .collect();
    let actual: Vec<(&str, Vec<&str>, &str)> = owned
        .iter()
        .map(|(name, argv, cwd)| {
            (
                *name,
                argv.iter().map(String::as_str).collect(),
                cwd.as_str(),
            )
        })
        .collect();
    let expected: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "kubeconform with skipped kinds",
            vec![
                BIN,
                "-output",
                "json",
                "-summary=false",
                "-kubernetes-version",
                "1.31.0",
                "-strict",
                "-skip",
                "CustomThing,Other",
                "-schema-location",
                "/scratch/cfg/k.kubeconform/core/{{.ResourceKind}}{{.KindSuffix}}.json",
                "-schema-location",
                "/scratch/cfg/k.kubeconform/crd/{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json",
                "/scratch/dx-kubeconform/docs/0.yaml",
            ],
            "",
        ),
        (
            "kubeconform without skipped kinds",
            vec![
                BIN,
                "-output",
                "json",
                "-summary=false",
                "-kubernetes-version",
                "1.31.0",
                "-strict",
                "-schema-location",
                "/scratch/cfg/c/{{.ResourceKind}}{{.KindSuffix}}.json",
                "-schema-location",
                "/scratch/cfg/d/{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json",
                "/scratch/dx-kubeconform/docs/0.yaml",
            ],
            "",
        ),
        (
            "flatc lint",
            vec![
                BIN,
                "-M",
                "--cpp",
                "--warnings-as-errors",
                "-o",
                "/scratch/out",
                "-I",
                "/scratch",
                "/scratch/a/x.fbs",
            ],
            "",
        ),
        (
            "flatc typecheck",
            vec![
                BIN,
                "-M",
                "--cpp",
                "-o",
                "/scratch/out",
                "-I",
                "/scratch",
                "/scratch/a/x.fbs",
            ],
            "",
        ),
        (
            "helm lint",
            vec![
                BIN,
                "lint",
                "/c",
                "--quiet",
                "--kube-version",
                "1.31.0",
                "-f",
                "/c/a.yaml",
                "-f",
                "/c/b.yaml",
            ],
            "",
        ),
        (
            "helm template",
            vec![
                BIN,
                "template",
                "dx",
                "/c",
                "--namespace",
                "default",
                "--kube-version",
                "1.31.0",
                "-f",
                "/c/a.yaml",
                "-f",
                "/c/b.yaml",
            ],
            "",
        ),
        (
            "helm lint without schemas",
            vec![
                BIN,
                "lint",
                "/c",
                "--quiet",
                "-f",
                "/c/a.yaml",
                "-f",
                "/c/b.yaml",
            ],
            "",
        ),
        (
            "helm template without schemas",
            vec![
                BIN,
                "template",
                "dx",
                "/c",
                "--namespace",
                "default",
                "-f",
                "/c/a.yaml",
                "-f",
                "/c/b.yaml",
            ],
            "",
        ),
        (
            "dialyzer with plts",
            vec![
                BIN,
                "-pa",
                "/s/pa",
                "--plts",
                "/s/core.plt",
                "/s/ext.plt",
                "--no_check_plt",
                "--no_indentation",
                "--error_location",
                "column",
                "--fullpath",
                "-Wunmatched_returns",
                "-Wextra_return",
                "-Werror_handling",
                "--input_list_file",
                "/s/beams.txt",
            ],
            "",
        ),
        (
            "dialyzer bare",
            vec![
                BIN,
                "--no_check_plt",
                "--no_indentation",
                "--error_location",
                "column",
                "--fullpath",
                "-Wunmatched_returns",
                "-Wextra_return",
                "-Werror_handling",
                "--input_list_file",
                "/s/beams.txt",
            ],
            "",
        ),
        (
            "phpcs with a consumer standard",
            vec![
                BIN,
                "--report=json",
                "-q",
                "--no-colors",
                "--no-cache",
                "--basepath=",
                "--standard=/s/phpcs.xml",
                "--",
                "/s/a.php",
                "/s/b.php",
            ],
            "",
        ),
        (
            "phpcs with a named standard",
            vec![
                BIN,
                "--report=json",
                "-q",
                "--no-colors",
                "--no-cache",
                "--basepath=",
                "--standard=PSR12",
                "--",
                "/s/a.php",
                "/s/b.php",
            ],
            "",
        ),
        (
            "phpstan",
            vec![
                BIN,
                "analyse",
                "--no-progress",
                "--no-interaction",
                "--error-format=json",
                "-c",
                "/s/phpstan.neon",
                "-a",
                "/s/ext/autoload.php",
                "--",
                "/s/a.php",
                "/s/b.php",
            ],
            "",
        ),
        (
            "ansible-lint safe fix with a config",
            vec![
                BIN,
                "--offline",
                "--nocolor",
                "--fix=yaml,key-order,jinja",
                "--project-dir",
                "/scratch",
                "-c",
                "/scratch/.ansible-lint",
                "/scratch/site.yml",
            ],
            "",
        ),
        (
            "ansible-lint safe fix",
            vec![
                BIN,
                "--offline",
                "--nocolor",
                "--fix=yaml,key-order,jinja",
                "--project-dir",
                "/scratch",
                "/scratch/site.yml",
            ],
            "",
        ),
        (
            "ansible-lint unsafe fix",
            vec![
                BIN,
                "--offline",
                "--nocolor",
                "--fix=all",
                "--project-dir",
                "/scratch",
                "/scratch/site.yml",
            ],
            "",
        ),
        (
            "lua-language-server",
            vec![
                BIN,
                "--check=/s",
                "--quiet",
                "--checklevel=Warning",
                "--check_format=json",
                "--check_out_path=/s/.dx-luals/check.json",
                "--logpath=/s/.dx-luals/log",
                "--metapath=/s/.dx-luals/meta",
                "--configpath=/s/.dx-luals/luarc.json",
            ],
            "",
        ),
        (
            "capnp",
            vec![
                BIN,
                "compile",
                "--no-standard-import",
                "-I",
                "/scratch",
                "--src-prefix",
                "/scratch",
                "-o-",
                "pkg/x.capnp",
            ],
            "",
        ),
        (
            "sorbet",
            vec![
                BIN,
                "--no-config",
                "--color=never",
                "--no-error-sections",
                "--silence-dev-message",
                "--max-threads=1",
                "--",
                "/s/a.rb",
                "/s/dx-sorbet/dep/b.rb",
            ],
            "",
        ),
        (
            "jet",
            vec![
                BIN,
                "--config",
                "/s/dx-jet/config.toml",
                "--scratch",
                "/s",
                "--report",
                "/s/.dx-jet/report.json",
            ],
            "",
        ),
        (
            "julialint",
            vec![
                BIN,
                "--root",
                "/s",
                "--scratch",
                "/s/.dx-julialint",
                "--report",
                "/s/.dx-julialint/report.json",
                "--config",
                "/s/JuliaLint.toml",
                "/s/a.jl",
                "/s/b.jl",
            ],
            "",
        ),
        (
            "thrift",
            vec![
                BIN,
                "-strict",
                "-v",
                "-I",
                "/scratch",
                "-out",
                "/scratch/.dx-thrift-out",
                "--gen",
                "json",
                "/scratch/pkg/x.thrift",
            ],
            "",
        ),
        (
            "avro idl",
            vec![BIN, "idl2schemata", "/s/a.avdl", "/s/out"],
            "",
        ),
        (
            "avro schema",
            vec![BIN, "compile", "schema", "/s/b.avsc", "/s/a.avsc", "/s/out"],
            "",
        ),
        (
            "terraform init",
            vec![
                BIN,
                "-chdir=/scratch/infra",
                "init",
                "-backend=false",
                "-input=false",
                "-no-color",
                "-json",
                "-plugin-dir=/m/b",
                "-plugin-dir=/m/a",
            ],
            "",
        ),
        (
            "terraform validate",
            vec![
                BIN,
                "-chdir=/scratch/infra",
                "validate",
                "-json",
                "-no-color",
            ],
            "",
        ),
        (
            "trivy config",
            vec![
                BIN,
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
                "HIGH,CRITICAL",
                "--cache-dir",
                "/cache/trivy",
                "--",
                "/scratch/Dockerfile",
            ],
            "",
        ),
        (
            "trivy image config",
            vec![
                BIN,
                "image",
                "--format",
                "json",
                "--exit-code",
                "0",
                "--quiet",
                "--skip-db-update",
                "--skip-check-update",
                "--offline-scan",
                "--disable-telemetry",
                "--skip-version-check",
                "--scanners",
                "secret",
                "--image-config-scanners",
                "misconfig,secret",
                "--ignorefile",
                "dx-trivy-ignore",
                "--cache-dir",
                "/cache/trivy",
                "--input",
                "/scratch/image",
            ],
            "",
        ),
        (
            "container-structure-test",
            vec![
                BIN,
                "test",
                "--driver",
                "tar",
                "--output",
                "json",
                "--no-color",
                "--image",
                "/scratch/image.tar",
                "--config",
                "/w/a.yaml",
                "--config",
                "/w/b.yaml",
            ],
            "",
        ),
        (
            "dscanner",
            vec![
                BIN,
                "--styleCheck",
                "--errorFormat",
                DSCANNER_FORMAT,
                "--config",
                "/scratch/cfg/dscanner.ini",
                "/scratch/a.d",
                "/scratch/b.d",
            ],
            "",
        ),
    ];
    assert_eq!(actual, expected);
}

#[test]
fn kubeconform_resolves_schema_dirs_beside_its_config() {
    let config = kubeconform_config(
        Path::new("/scratch/cfg/k.kubeconform.json"),
        KUBECONFORM_CONFIG.as_bytes(),
    )
    .expect("config parses");
    assert_eq!(
        [config.core_dir, config.crd_dir],
        [
            Path::new("/scratch/cfg").join("k.kubeconform").join("core"),
            Path::new("/scratch/cfg").join("k.kubeconform").join("crd"),
        ]
    );
}

#[test]
fn kubeconform_config_refuses_remote_or_escaping_locations() {
    let config_path = Path::new("/scratch/cfg/k.kubeconform.json");
    let errors: Vec<String> = [
        "default",
        "https://example.com/schemas",
        "../up",
        "/abs",
        "a\\\\b",
        "",
    ]
    .into_iter()
    .map(|core| {
        let text =
            format!(r#"{{"kubernetes_version":"1.31.0","core_dir":"{core}","crd_dir":"d"}}"#);
        kubeconform_config(config_path, text.as_bytes()).expect_err(core)
    })
    .collect();
    let local = "kubeconform core_dir must be a local directory, got";
    let relative =
        "kubeconform core_dir must be a relative forward-slash path below the config, got";
    assert_eq!(
        errors,
        [
            format!(r#"{local} "default""#),
            format!(r#"{local} "https://example.com/schemas""#),
            format!(r#"{relative} "../up""#),
            format!(r#"{relative} "/abs""#),
            format!(r#"{relative} "a\\b""#),
            format!(r#"{relative} """#),
        ]
    );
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
fn helm_is_a_single_transport_tool() {
    assert_eq!(transport_for("helm"), ArgTransport::Single);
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
fn phpstan_neon_includes_the_consumer_config_and_pins_our_values() {
    let neon = phpstan_neon(
        Some(Path::new("/s/phpstan.neon")),
        5,
        Path::new("/s/.tmp"),
        &[Path::new("/s/scan"), Path::new("/s/pkg")],
        Some(Path::new("/s/ext")),
    );
    let bare = phpstan_neon(None, 5, Path::new("/s/.tmp"), &[], None);
    let odd = phpstan_neon(None, 5, Path::new("/s/a'b"), &[], None);
    let windows = phpstan_neon(None, 5, Path::new("C:\\s\\tmp"), &[], None);
    let pinned = |tmp: &str| {
        format!(
            "parameters:\n    level: 5\n    tmpDir: '{tmp}'\n    parallel:\n        maximumNumberOfProcesses: 1\n"
        )
    };
    assert_eq!(
        [neon, bare, odd, windows],
        [
            "includes:\n    - '/s/phpstan.neon'\nparameters:\n    tmpDir: '/s/.tmp'\n    scanDirectories:\n        - '/s/scan'\n        - '/s/pkg'\n    parallel:\n        maximumNumberOfProcesses: 1\n".to_owned(),
            pinned("/s/.tmp"),
            pinned("/s/a''b"),
            pinned(r"C:\s\tmp"),
        ]
    );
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
    let consumer = phpstan_neon(
        Some(Path::new("/s/phpstan.neon")),
        5,
        Path::new("/s/.tmp"),
        &[],
        Some(Path::new("/s/ext")),
    );
    assert_eq!(
        [neon.as_str(), consumer.as_str()],
        [
            "includes:\n    - '/s/ext/unused-public/config/extension.neon'\nparameters:\n    unused_public:\n        methods: true\n        constants: true\n        properties: true\n    level: 5\n    tmpDir: '/s/.tmp'\n    parallel:\n        maximumNumberOfProcesses: 1\n",
            "includes:\n    - '/s/phpstan.neon'\nparameters:\n    tmpDir: '/s/.tmp'\n    parallel:\n        maximumNumberOfProcesses: 1\n",
        ]
    );
}

fn luarc(consumer: &serde_json::Value) -> Result<serde_json::Value, String> {
    let module = Path::new("/s/dx-luals/mod");
    luals_luarc(consumer.as_object().unwrap(), Some(module), &["dx-luals"])
        .map(|text| serde_json::from_str(&text).unwrap())
}

#[test]
fn luals_luarc_adds_what_a_run_needs_to_the_consumer_config() {
    let user = serde_json::json!({
        "version": "LuaJIT",
        "path": ["src/?.lua", "?.lua"],
    });
    let workspace = serde_json::json!({
        "checkThirdParty": "Ask",
        "ignoreDir": ["gen"],
        "library": ["${3rd}/luv/library", "./types"],
    });
    let want = serde_json::json!({
        "diagnostics.globals": ["vim"],
        "diagnostics.libraryFiles": "Disable",
        "diagnostics.severity": {"undefined-global": "Error"},
        "runtime.path": ["src/?.lua", "?.lua", "?/init.lua"],
        "runtime.version": "LuaJIT",
        "workspace.checkThirdParty": false,
        "workspace.ignoreDir": ["gen", "dx-luals"],
        "workspace.library": ["${3rd}/luv/library", "./types", "/s/dx-luals/mod"],
    });
    let severity = serde_json::json!({"undefined-global": "Error"});
    for consumer in [
        serde_json::json!({
            "$schema": "x",
            "diagnostics": {"globals": ["vim"], "severity": severity},
            "runtime": user,
            "workspace": workspace,
        }),
        serde_json::json!({
            "Lua": {
                "diagnostics": {"globals": ["vim"], "severity": severity},
                "runtime": user,
                "workspace": workspace,
            },
        }),
        serde_json::json!({
            "Lua.diagnostics.globals": ["vim"],
            "Lua.runtime": user,
            "diagnostics.severity": severity,
            "workspace": workspace,
        }),
    ] {
        assert_eq!(luarc(&consumer).unwrap(), want, "{consumer}");
    }
}

#[test]
fn luals_luarc_has_defaults_for_what_the_consumer_config_leaves_out() {
    let want = serde_json::json!({
        "diagnostics.libraryFiles": "Disable",
        "runtime.path": ["?.lua", "?/init.lua"],
        "runtime.version": "Lua 5.4",
        "workspace.checkThirdParty": false,
        "workspace.ignoreDir": [],
        "workspace.library": [],
    });
    let text = luals_luarc(&serde_json::Map::new(), None, &[]).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        want
    );
}

#[test]
fn luals_luarc_fails_on_a_setting_that_a_run_cannot_honour() {
    for (key, value, words) in [
        ("runtime.plugin", serde_json::json!("plug.lua"), "plugins"),
        ("runtime.plugin", serde_json::json!(["plug.lua"]), "plugins"),
        (
            "runtime.path",
            serde_json::json!("?.lua"),
            "`runtime.path` must be a list of strings",
        ),
        (
            "workspace.library",
            serde_json::json!({"/lib": true}),
            "must be a list of strings",
        ),
        ("workspace.library", serde_json::json!(["/lib"]), "/lib"),
        ("workspace.library", serde_json::json!(["../lib"]), "../lib"),
        ("workspace.library", serde_json::json!(["~/lib"]), "~/lib"),
        (
            "workspace.library",
            serde_json::json!(["C:\\lib"]),
            "C:\\lib",
        ),
        (
            "workspace.library",
            serde_json::json!(["$VIMRUNTIME"]),
            "$VIMRUNTIME",
        ),
        (
            "workspace.library",
            serde_json::json!(["${addons}/x"]),
            "${addons}/x",
        ),
    ] {
        let mut consumer = serde_json::Map::new();
        let _absent = consumer.insert(key.to_owned(), value);
        let err = luarc(&consumer.into()).unwrap_err();
        assert!(err.contains(words), "{err}");
    }
}

#[test]
fn trivy_image_config_ignores_only_the_healthcheck_check() {
    let ids: Vec<&str> = TRIVY_IMAGE_IGNORE_BODY.lines().collect();
    assert_eq!(ids, ["DS-0026"]);
}

#[test]
fn taplo_lint_schema_url_escapes_a_drive_root_and_parses_to_it() {
    let lint = taplo_lint(
        Path::new(BIN),
        &[Path::new(FILE)],
        None,
        Path::new(r"C:\s#1"),
    );
    let schema = lint
        .argv
        .windows(2)
        .find(|pair| pair[0] == "--schema")
        .map(|pair| pair[1].to_string_lossy().into_owned())
        .expect("schema flag");
    assert_eq!(schema, "file:///C:/s%231/dx-taplo-lint/schema.json");
    let parsed = url::Url::parse(&schema).expect("url");
    assert_eq!(parsed.path(), "/C:/s%231/dx-taplo-lint/schema.json");
}
