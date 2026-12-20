use crate::tools_gen;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use dx_config::config;
use dx_testing::CommandExt as _;
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::{GenerateError, Inputs, RootBuild, render};
use dx_module_bazel::{ModuleFile, Value};

fn inputs(toml: Option<&str>, families: &[&str], root_files: &[&str]) -> Inputs {
    Inputs {
        config: toml.map(|text| config::parse(text).expect("valid dx.toml")),
        repo: "rules_dx".to_owned(),
        root_files: root_files.iter().map(|file| (*file).to_owned()).collect(),
        root_build: Some(RootBuild {
            name: "BUILD.bazel".to_owned(),
            text: "exports_files([\"README.md\"])\n".to_owned(),
        }),
        root_texts: BTreeMap::new(),
        files: BTreeSet::new(),
        families: families.iter().map(|family| (*family).to_owned()).collect(),
    }
}

fn text(out: &BTreeMap<String, Vec<u8>>, path: &str) -> String {
    String::from_utf8(out[path].clone()).expect("utf-8")
}

fn summary_without_rc(out: &BTreeMap<String, Vec<u8>>) -> String {
    let mut lines = String::new();
    for (path, bytes) in out {
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        writeln!(lines, "== {path}").unwrap_or_default();
        if let Some(base) = path.strip_prefix(".dx/config/") {
            let dir = base.split('/').next().expect("tool dir");
            if dir != "gitleaks" {
                let config = tools_gen::TOOL_CONFIGS
                    .iter()
                    .find(|config| crate::config_dir(config) == dir)
                    .expect("a base belongs to a tool");
                assert_eq!(text, config.shipped, "{path} is the shipped config");
            }
            lines.push_str("<shipped config>\n");
        } else if path == dx_preset::PRESET_FILE {
            lines.push_str("<parsed by generated_rc>\n");
        } else {
            lines.push_str(&text);
        }
    }
    lines
}

const OFF_TOOL: &str = "@rules_dx//config:off_tool";

fn rc_pairs(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let mut words = line.split_whitespace();
        let config = words.next().unwrap_or_default();
        pairs.extend(words.map(|flag| (config.to_owned(), flag.to_owned())));
    }
    pairs
}

fn generated_rc(out: &BTreeMap<String, Vec<u8>>) -> Vec<(String, String)> {
    let rc = text(out, dx_preset::PRESET_FILE);
    let preset = dx_preset::render_with("rules_dx", Some(true));
    rc_pairs(
        rc.strip_prefix(preset.as_str())
            .expect("the rc starts with its preset"),
    )
}

fn setting(flag: &str) -> Option<(&str, &str)> {
    flag.strip_prefix("--@rules_dx//config:")?.split_once('=')
}

fn settings(out: &BTreeMap<String, Vec<u8>>) -> Vec<(String, String)> {
    generated_rc(out)
        .iter()
        .filter_map(|pair| setting(&pair.1))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

fn starlark(out: &BTreeMap<String, Vec<u8>>, path: &str) -> ModuleFile {
    ModuleFile::parse_build(&text(out, path))
        .unwrap_or_else(|error| panic!("{path} parses: {error}"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_list()
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str_literal)
        .map(|literal| literal.value.clone())
        .collect()
}

fn dict(value: &Value) -> impl Iterator<Item = (String, &Value)> {
    value
        .as_dict()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| Some((entry.0.as_str_literal()?.value.clone(), &entry.1)))
}

#[derive(Debug, PartialEq, Eq)]
struct ToolConfigTarget {
    src: String,
    data: Vec<String>,
    tool: String,
}

fn tool_config_targets(out: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, ToolConfigTarget> {
    starlark(out, ".dx/BUILD.bazel")
        .calls_named("dx_tool_config")
        .map(|call| {
            let field = |key: &str| call.str(key).unwrap_or_default().to_owned();
            (
                field("name"),
                ToolConfigTarget {
                    src: field("src"),
                    data: call.arg("data").map(strings).unwrap_or_default(),
                    tool: field("tool"),
                },
            )
        })
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
struct Policy {
    disabled: Vec<String>,
    families: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

fn generated_policy(out: &BTreeMap<String, Vec<u8>>) -> Policy {
    let build = starlark(out, ".dx/BUILD.bazel");
    let call = build
        .calls_named("dx_generated_policy")
        .find(|call| call.str("name") == Some("policy"))
        .expect("the policy target");
    Policy {
        disabled: call.arg("disabled").map(strings).unwrap_or_default(),
        families: call
            .arg("families")
            .into_iter()
            .flat_map(dict)
            .map(|(family, fields)| {
                let fields = dict(fields)
                    .map(|(key, tools)| (key, strings(tools)))
                    .collect();
                (family, fields)
            })
            .collect(),
    }
}

fn exported_to_dx(out: &BTreeMap<String, Vec<u8>>) -> BTreeSet<String> {
    if !out.contains_key("BUILD.bazel") {
        return BTreeSet::new();
    }
    starlark(out, "BUILD.bazel")
        .calls_named("exports_files")
        .filter(|call| call.str_list("visibility") == ["//.dx:__pkg__"])
        .flat_map(|call| call.positional.first().map(strings).unwrap_or_default())
        .collect()
}

fn rendered(inputs: &Inputs) -> BTreeMap<String, Vec<u8>> {
    let once = render(inputs).expect("renders");
    assert_eq!(
        render(inputs).expect("renders"),
        once,
        "rendering is stable"
    );
    once
}

fn case(name: &str) -> Inputs {
    match name {
        "python" => inputs(Some(""), &["python"], &["ruff.toml"]),
        "no_dx_toml" => inputs(None, &["python", "core", "rust"], &[]),
        "existing_exports" => Inputs {
            root_build: Some(RootBuild {
                name: "BUILD".to_owned(),
                text: "exports_files([\"ruff.toml\"])\n".to_owned(),
            }),
            ..inputs(None, &["python", "core"], &["ruff.toml", ".yamlfmt"])
        },
        "no_root_build" => Inputs {
            root_build: None,
            ..inputs(None, &["python"], &["ruff.toml"])
        },
        "rust" => inputs(Some(""), &["rust"], &[]),
        _ => panic!("no case {name}"),
    }
}

#[test]
fn renders_python() {
    insta::assert_snapshot!(summary_without_rc(&rendered(&case("python"))), @r#"
    == .dx/BUILD.bazel
    # gazelle:ignore
    # Generated by dx from dx.toml; dx generate rewrites this file.

    load("@rules_dx//core:defs.bzl", "dx_generated_policy", "dx_tool_config")

    package(default_visibility = ["//visibility:public"])

    exports_files(["bazelrc"])

    dx_tool_config(
        name = "ruff",
        src = "//:ruff.toml",
        data = ["config/ruff/base.toml"],
        tool = "ruff",
    )

    dx_generated_policy(
        name = "policy",
        families = {
            "python": {
                "disabled": ["audit"],
                "format": ["ruff"],
                "lint": [
                    "ruff",
                    "typos",
                ],
                "typecheck": ["ty"],
            },
        },
    )
    == .dx/bazelrc
    <parsed by generated_rc>
    == .dx/config/gitleaks/base.toml
    <shipped config>
    == .dx/config/ruff/base.toml
    <shipped config>
    == .dx/config/typos/base.toml
    <shipped config>
    == BUILD.bazel
    exports_files(["README.md"])

    # dx:begin exports
    exports_files(
        ["ruff.toml"],
        visibility = ["//.dx:__pkg__"],
    )
    # dx:end exports
    "#);
}

#[test]
fn renders_no_dx_toml() {
    insta::assert_snapshot!(summary_without_rc(&rendered(&case("no_dx_toml"))), @r#"
    == .dx/BUILD.bazel
    # gazelle:ignore
    # Generated by dx from dx.toml; dx generate rewrites this file.

    load("@rules_dx//core:defs.bzl", "dx_generated_policy")

    package(default_visibility = ["//visibility:public"])

    exports_files(["bazelrc"])

    dx_generated_policy(
        name = "policy",
        families = {
            "core": {
                "disabled": [
                    "audit",
                    "typecheck",
                ],
                "format": ["yamlfmt"],
                "lint": [
                    "actionlint",
                    "zizmor",
                ],
            },
            "python": {
                "disabled": ["audit"],
                "format": ["ruff"],
                "lint": [
                    "ruff",
                    "typos",
                ],
                "typecheck": ["ty"],
            },
            "rust": {
                "disabled": ["audit"],
                "format": ["rustfmt"],
                "lint": [
                    "clippy",
                    "typos",
                ],
                "typecheck": ["rustc"],
            },
        },
    )
    == .dx/bazelrc
    <parsed by generated_rc>
    == .dx/config/gitleaks/base.toml
    <shipped config>
    == .dx/config/ruff/base.toml
    <shipped config>
    == .dx/config/typos/base.toml
    <shipped config>
    == .dx/config/yamlfmt/base.yaml
    <shipped config>
    "#);
}

#[test]
fn renders_existing_exports() {
    insta::assert_snapshot!(summary_without_rc(&rendered(&case("existing_exports"))), @r#"
    == .dx/BUILD.bazel
    # gazelle:ignore
    # Generated by dx from dx.toml; dx generate rewrites this file.

    load("@rules_dx//core:defs.bzl", "dx_generated_policy", "dx_tool_config")

    package(default_visibility = ["//visibility:public"])

    exports_files(["bazelrc"])

    dx_tool_config(
        name = "ruff",
        src = "//:ruff.toml",
        data = ["config/ruff/base.toml"],
        tool = "ruff",
    )

    dx_tool_config(
        name = "yamlfmt",
        src = "//:.yamlfmt",
        data = ["config/yamlfmt/base.yaml"],
        tool = "yamlfmt",
    )

    dx_generated_policy(
        name = "policy",
        families = {
            "core": {
                "disabled": [
                    "audit",
                    "typecheck",
                ],
                "format": ["yamlfmt"],
                "lint": [
                    "actionlint",
                    "zizmor",
                ],
            },
            "python": {
                "disabled": ["audit"],
                "format": ["ruff"],
                "lint": [
                    "ruff",
                    "typos",
                ],
                "typecheck": ["ty"],
            },
        },
    )
    == .dx/bazelrc
    <parsed by generated_rc>
    == .dx/config/gitleaks/base.toml
    <shipped config>
    == .dx/config/ruff/base.toml
    <shipped config>
    == .dx/config/typos/base.toml
    <shipped config>
    == .dx/config/yamlfmt/base.yaml
    <shipped config>
    == BUILD
    exports_files(["ruff.toml"])

    # dx:begin exports
    exports_files(
        [".yamlfmt"],
        visibility = ["//.dx:__pkg__"],
    )
    # dx:end exports
    "#);
}

#[test]
fn renders_no_root_build() {
    insta::assert_snapshot!(summary_without_rc(&rendered(&case("no_root_build"))), @r#"
    == .dx/BUILD.bazel
    # gazelle:ignore
    # Generated by dx from dx.toml; dx generate rewrites this file.

    load("@rules_dx//core:defs.bzl", "dx_generated_policy", "dx_tool_config")

    package(default_visibility = ["//visibility:public"])

    exports_files(["bazelrc"])

    dx_tool_config(
        name = "ruff",
        src = "//:ruff.toml",
        data = ["config/ruff/base.toml"],
        tool = "ruff",
    )

    dx_generated_policy(
        name = "policy",
        families = {
            "python": {
                "disabled": ["audit"],
                "format": ["ruff"],
                "lint": [
                    "ruff",
                    "typos",
                ],
                "typecheck": ["ty"],
            },
        },
    )
    == .dx/bazelrc
    <parsed by generated_rc>
    == .dx/config/gitleaks/base.toml
    <shipped config>
    == .dx/config/ruff/base.toml
    <shipped config>
    == .dx/config/typos/base.toml
    <shipped config>
    == BUILD.bazel
    # dx:begin exports
    exports_files(
        ["ruff.toml"],
        visibility = ["//.dx:__pkg__"],
    )
    # dx:end exports
    "#);
}

#[test]
fn renders_rust() {
    insta::assert_snapshot!(summary_without_rc(&rendered(&case("rust"))), @r#"
    == .dx/BUILD.bazel
    # gazelle:ignore
    # Generated by dx from dx.toml; dx generate rewrites this file.

    load("@rules_dx//core:defs.bzl", "dx_generated_policy")

    package(default_visibility = ["//visibility:public"])

    exports_files(["bazelrc"])

    dx_generated_policy(
        name = "policy",
        families = {
            "rust": {
                "disabled": ["audit"],
                "format": ["rustfmt"],
                "lint": [
                    "clippy",
                    "typos",
                ],
                "typecheck": ["rustc"],
            },
        },
    )
    == .dx/bazelrc
    <parsed by generated_rc>
    == .dx/config/gitleaks/base.toml
    <shipped config>
    == .dx/config/typos/base.toml
    <shipped config>
    "#);
}

#[test]
fn rendered_bazel_files_pass_buildifier() {
    let Ok(buildifier) = env::var("DX_BUILDIFIER") else {
        panic!("DX_BUILDIFIER names the pinned buildifier");
    };
    let mut cases = [
        inputs(
            None,
            &["python", "rust", "js"],
            &["ruff.toml", "typos.toml"],
        ),
        inputs(
            Some("[families.python]\n"),
            &["python", "core"],
            &["ruff.toml", ".yamlfmt"],
        ),
    ];
    cases[1].root_build = None;
    let scratch = dx_test_scratch::tempdir("dx_generate_");
    let dir = scratch.path();
    for (index, case) in cases.iter().enumerate() {
        for (path, bytes) in rendered(case) {
            if !Path::new(&path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bazel"))
            {
                continue;
            }
            let file = dir.join(index.to_string()).join(&path);
            fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
            fs::write(&file, bytes).expect("write");
            let output = Command::new(&buildifier)
                .args([
                    "--mode=check",
                    "--lint=warn",
                    "--config=off",
                    "--warnings=-bzl-visibility",
                ])
                .arg(&file)
                .run_output()
                .expect("buildifier runs");
            assert!(
                output.status.success(),
                "{path}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}

#[test]
fn a_narrower_export_is_an_error() {
    let mut case = inputs(None, &["python"], &["ruff.toml"]);
    case.root_build = Some(RootBuild {
        name: "BUILD".to_owned(),
        text: "exports_files([\"ruff.toml\"], visibility = [\"//tools:__pkg__\"])\n".to_owned(),
    });
    let error = render(&case).expect_err("narrow visibility");
    assert_eq!(
        error,
        GenerateError::NarrowExport {
            build: "BUILD".to_owned(),
            file: "ruff.toml".to_owned(),
            visibility: "//tools:__pkg__".to_owned(),
        }
    );
    assert_eq!(
        error.to_string(),
        "BUILD exports `ruff.toml` with visibility [//tools:__pkg__], which //.dx cannot see; \
         add \"//.dx:__pkg__\" to that visibility"
    );
}

#[test]
fn a_glob_export_is_an_error() {
    let mut case = inputs(None, &["python"], &["ruff.toml"]);
    case.root_build = Some(RootBuild {
        name: "BUILD.bazel".to_owned(),
        text: "exports_files(glob([\"*.toml\"]))\n".to_owned(),
    });
    let error = render(&case).expect_err("glob export");
    assert_eq!(
        error,
        GenerateError::NonLiteralExport {
            build: "BUILD.bazel".to_owned(),
            argument: "glob".to_owned(),
        }
    );
}

#[test]
fn the_root_block_is_a_fixpoint() {
    let mut case = inputs(None, &["python"], &["ruff.toml", "typos.toml"]);
    let out = rendered(&case);
    case.root_build = Some(RootBuild {
        name: "BUILD.bazel".to_owned(),
        text: text(&out, "BUILD.bazel"),
    });
    assert_eq!(rendered(&case), out);
}

#[test]
fn gazelle_leaves_generated_files_alone() {
    for (name, env, root) in [
        ("python", "DX_FIXPOINT_OUTPUT", "BUILD.bazel"),
        ("existing_exports", "DX_FIXPOINT_EXISTING_EXPORTS", "BUILD"),
    ] {
        let workspace = env::var(env).unwrap_or_else(|_| panic!("{env} names the fixture"));
        let fixture = Path::new(&workspace).parent().expect("fixture dir");
        let read = |path: &str| fs::read_to_string(fixture.join(path)).expect("fixture file");
        let mut case = case(name);
        let out = rendered(&case);
        for (rendered_path, fixture_path) in [(root, "BUILD"), (".dx/BUILD.bazel", ".dx/BUILD")] {
            let before = read(&format!("{fixture_path}.in"));
            assert_eq!(
                text(&out, rendered_path),
                before,
                "{name}: {fixture_path}.in"
            );
            assert_eq!(
                read(&format!("{fixture_path}.out")),
                before,
                "{name}: gazelle changed {fixture_path}"
            );
        }
        case.root_build = Some(RootBuild {
            name: root.to_owned(),
            text: read("BUILD.out"),
        });
        assert_eq!(rendered(&case), out, "{name}: generate after gazelle");
    }
}

#[test]
fn unused_families_are_left_out() {
    let out = rendered(&inputs(None, &[], &["ruff.toml"]));
    let paths: BTreeSet<&str> = out.keys().map(String::as_str).collect();
    assert!(
        paths
            .iter()
            .filter(|path| path.starts_with(".dx/config/"))
            .eq([&".dx/config/gitleaks/base.toml"]),
        "{paths:?}"
    );
    assert!(!paths.contains("BUILD.bazel"), "{paths:?}");
}

#[test]
fn an_opt_in_family_reaches_the_policy_with_or_without_detected_files() {
    for detected in [&["lua"][..], &[]] {
        let policy = generated_policy(&rendered(&inputs(
            Some("[families.lua]\nformat = [\"stylua\"]\n"),
            detected,
            &[],
        )));
        assert_eq!(
            policy.families.get("lua").and_then(|lua| lua.get("format")),
            Some(&vec!["stylua".to_owned()]),
            "{detected:?}: {policy:?}"
        );
    }
}

#[test]
fn a_disabled_family_is_dropped() {
    let out = rendered(&inputs(
        Some("[families.python]\ndisabled = true\n"),
        &["python", "core"],
        &["ruff.toml"],
    ));
    let policy = generated_policy(&out);
    assert_eq!(policy.disabled, ["python"], "{policy:?}");
    assert!(!policy.families.contains_key("python"), "{policy:?}");
    assert!(
        !out.keys().any(|path| path.starts_with(".dx/config/ruff/")),
        "{:?}",
        out.keys()
    );
}

#[test]
fn the_generated_policy_fixture_is_the_rendered_policy() {
    let Ok(fixture) = env::var("DX_GENERATED_POLICY") else {
        panic!("DX_GENERATED_POLICY names the analysed generated policy");
    };
    let fixture = fs::read_to_string(fixture).expect("fixture");
    let rendered = text(&rendered(&case("no_dx_toml")), ".dx/BUILD.bazel");
    assert_eq!(fixture, rendered);
}

#[test]
fn a_glob_export_needs_nothing() {
    for build in [
        "exports_files(glob([\"*.toml\"]))\n",
        "exports_files([\"README.md\"], visibility = VIS)\n",
    ] {
        let mut case = inputs(None, &["python"], &[]);
        case.root_build = Some(RootBuild {
            name: "BUILD.bazel".to_owned(),
            text: build.to_owned(),
        });
        let out = render(&case).expect("nothing to export");
        assert!(!out.contains_key("BUILD.bazel"), "{build}");
    }
}

#[test]
fn a_dropped_block_restores_the_build() {
    let mut case = inputs(None, &["python"], &["ruff.toml"]);
    let original = case.root_build.as_ref().expect("root build").text.clone();
    let out = rendered(&case);
    case.root_build = Some(RootBuild {
        name: "BUILD.bazel".to_owned(),
        text: text(&out, "BUILD.bazel"),
    });
    case.root_files.clear();
    assert_eq!(text(&rendered(&case), "BUILD.bazel"), original);
}

#[test]
fn a_positional_visibility_is_read_as_visibility() {
    let mut case = inputs(None, &["python"], &["ruff.toml"]);
    case.root_build = Some(RootBuild {
        name: "BUILD".to_owned(),
        text: "exports_files([\"ruff.toml\"], [\"//tools:__pkg__\"])\n".to_owned(),
    });
    assert_eq!(
        render(&case).expect_err("narrow visibility"),
        GenerateError::NarrowExport {
            build: "BUILD".to_owned(),
            file: "ruff.toml".to_owned(),
            visibility: "//tools:__pkg__".to_owned(),
        }
    );
}

fn with_files(mut case: Inputs, texts: &[(&str, &str)], files: &[&str]) -> Inputs {
    case.root_texts = texts
        .iter()
        .map(|entry| {
            let (name, text) = (&entry.0, &entry.1);
            ((*name).to_owned(), (*text).to_owned())
        })
        .collect();
    case.files = files.iter().map(|file| (*file).to_owned()).collect();
    case
}

#[test]
fn a_vale_styles_path_is_bound() {
    let case = with_files(
        inputs(
            Some("[families.markdown]\nlint = [\"vale\"]\n"),
            &["markdown"],
            &[".vale.ini"],
        ),
        &[(
            ".vale.ini",
            "StylesPath = core/quality/corpus_styles\nMinAlertLevel = suggestion\n",
        )],
        &[
            ".vale.ini",
            "core/quality/BUILD.bazel",
            "core/quality/corpus_styles/Dx/Launcher.yml",
            "core/quality/corpus_styles/Dx/Markers.yml",
        ],
    );
    assert_eq!(
        tool_config_targets(&rendered(&case)).get("vale"),
        Some(&ToolConfigTarget {
            src: "//:.vale.ini".to_owned(),
            data: vec![
                "//core/quality:corpus_styles/Dx/Launcher.yml".to_owned(),
                "//core/quality:corpus_styles/Dx/Markers.yml".to_owned(),
            ],
            tool: "vale".to_owned(),
        })
    );
}

#[test]
fn a_ruff_extend_in_the_root_package_is_bound_and_exported() {
    let case = with_files(
        inputs(None, &["python"], &["ruff.toml"]),
        &[(
            "ruff.toml",
            "extend = \"configs/base.toml\"\n[lint]\nselect = [\"E\"]\n",
        )],
        &["ruff.toml", "configs/base.toml"],
    );
    let out = rendered(&case);
    let ruff = &tool_config_targets(&out)["ruff"];
    assert_eq!(
        ruff.data.last().map(String::as_str),
        Some("//:configs/base.toml"),
        "{ruff:?}"
    );
    assert_eq!(
        exported_to_dx(&out),
        BTreeSet::from(["configs/base.toml".to_owned(), "ruff.toml".to_owned()])
    );
}

#[test]
fn a_reference_that_cannot_be_bound_is_an_error() {
    for (path, problem) in [
        ("../base.toml", "it points outside the repo"),
        ("missing.toml", "no such file or directory in the workspace"),
    ] {
        let config = format!("extend = \"{path}\"\n");
        let case = with_files(
            inputs(None, &["python"], &["ruff.toml"]),
            &[("ruff.toml", config.as_str())],
            &["ruff.toml"],
        );
        assert_eq!(
            render(&case).expect_err("unbindable reference"),
            GenerateError::Reference {
                tool: "ruff".to_owned(),
                file: "ruff.toml".to_owned(),
                path: path.to_owned(),
                problem: problem.to_owned(),
            }
        );
    }
}

#[test]
fn a_root_native_file_is_bound_for_every_formatter_and_linter() {
    for (family, id, file) in [
        ("rust", "rustfmt", "rustfmt.toml"),
        ("rust", "rustfmt", ".rustfmt.toml"),
        ("scala", "scalafmt", ".scalafmt.conf"),
        ("javascript", "biome", "biome.json"),
        ("cc", "clang_format", ".clang-format"),
        ("shell", "shellcheck", ".shellcheckrc"),
    ] {
        let targets = tool_config_targets(&rendered(&inputs(None, &[family], &[file])));
        let target = targets
            .get(id)
            .map(|target| (target.src.as_str(), target.tool.as_str()));
        assert_eq!(
            target,
            Some((format!("//:{file}").as_str(), id)),
            "{targets:?}"
        );
    }
}

#[test]
fn policy_families_reads_back_the_rendered_selection() {
    for name in [
        "python",
        "no_dx_toml",
        "existing_exports",
        "no_root_build",
        "rust",
    ] {
        let case = case(name);
        let selection = dx_config::effective(case.config.as_ref()).expect("selection");
        let expected: BTreeMap<String, BTreeMap<String, Vec<String>>> = selection
            .families
            .iter()
            .filter(|entry| {
                let id = &entry.0;
                case.families.contains(*id)
            })
            .map(|(id, family)| {
                let capabilities = [
                    ("audit", &family.audit),
                    ("format", &family.format),
                    ("lint", &family.lint),
                    ("typecheck", &family.typecheck),
                ]
                .into_iter()
                .filter(|entry| {
                    let tools = &entry.1;
                    !tools.is_empty()
                })
                .map(|(key, tools)| (key.to_owned(), tools.clone()))
                .collect();
                (id.clone(), capabilities)
            })
            .collect();
        assert!(!expected.is_empty(), "{name}");
        let build = text(&rendered(&case), ".dx/BUILD.bazel");
        assert_eq!(crate::policy_families(&build), expected, "{name}");
    }
}

#[test]
fn policy_families_survives_odd_input() {
    assert!(crate::policy_families("").is_empty());
    assert!(crate::policy_families("dx_generated_policy(\n    name = \"policy\",\n)\n").is_empty());
    assert!(crate::policy_families("    families = {},\n").is_empty());
    assert!(crate::policy_families("    families = {\"python\": [\n").is_empty());
    let one_line = "families = {\"javascript\": {\"lint\": [\"eslint\", \"typos\"], \"disabled\": [\"typecheck\"]}},";
    assert_eq!(
        crate::policy_families(one_line),
        BTreeMap::from([(
            "javascript".to_owned(),
            BTreeMap::from([(
                "lint".to_owned(),
                vec!["eslint".to_owned(), "typos".to_owned()]
            )])
        )])
    );
}

#[test]
fn a_root_clippy_toml_is_bound_and_exported_for_rust() {
    let bound = |families: &[&str], roots: &[&str]| {
        let out = rendered(&inputs(None, families, roots));
        let values: Vec<String> = settings(&out)
            .into_iter()
            .filter(|entry| entry.0 == "clippy_toml")
            .map(|entry| entry.1)
            .collect();
        (values, exported_to_dx(&out))
    };
    let one = |item: &str| BTreeSet::from([item.to_owned()]);
    assert_eq!(
        bound(&["rust"], &["clippy.toml"]),
        (vec!["//:clippy.toml".to_owned()], one("clippy.toml"))
    );
    assert_eq!(
        bound(&["rust"], &["clippy.toml", ".clippy.toml"]),
        (vec!["//:.clippy.toml".to_owned()], one(".clippy.toml"))
    );
    assert_eq!(
        bound(&["python"], &["clippy.toml"]),
        (Vec::new(), BTreeSet::new())
    );
}

#[test]
fn each_bound_config_sets_its_own_config_flag() {
    for name in ["python", "existing_exports", "no_root_build"] {
        let out = rendered(&case(name));
        let bound: BTreeSet<(String, String)> = tool_config_targets(&out)
            .into_keys()
            .map(|id| (format!("config_{id}"), format!("//.dx:{id}")))
            .collect();
        assert!(!bound.is_empty(), "{name} binds a root config");
        let flags: BTreeSet<(String, String)> = settings(&out)
            .into_iter()
            .filter(|entry| entry.0.starts_with("config_"))
            .collect();
        assert_eq!(flags, bound, "{name}");
    }
}

struct RcCase {
    toml: Option<&'static str>,
    families: &'static [&'static str],
    cc_off: bool,
    rust_off: bool,
    clippy: bool,
}

const fn rc_case(
    families: &'static [&'static str],
    cc_off: bool,
    rust_off: bool,
    clippy: bool,
) -> RcCase {
    RcCase {
        toml: None,
        families,
        cc_off,
        rust_off,
        clippy,
    }
}

#[test]
fn the_rc_holds_the_policy_and_the_flags_of_the_detected_families() {
    let clippy = tools_gen::TOOL_CONFIGS
        .iter()
        .find(|config| config.kind == "flags")
        .expect("clippy is the flags tool");
    let cases = [
        rc_case(&["python"], true, true, false),
        rc_case(&["java", "python", "core"], true, true, false),
        rc_case(&["go"], true, true, false),
        rc_case(&["go", "yaml"], true, true, false),
        rc_case(&["cc"], false, true, false),
        rc_case(&["go", "haskell"], false, true, false),
        rc_case(&["python", "core", "cc"], false, true, false),
        rc_case(&["rust"], false, false, true),
        rc_case(&["cc", "rust"], false, false, true),
        rc_case(&["python", "core", "rust"], false, false, true),
        rc_case(&[], false, false, false),
        rc_case(&["core", "json", "markdown"], false, false, false),
        RcCase {
            toml: Some("[families.cc]\n"),
            ..rc_case(&["python"], false, true, false)
        },
    ];
    for case in cases {
        let named = case
            .toml
            .map(|text| config::parse(text).expect("valid dx.toml"));
        let detected: BTreeSet<&str> = case
            .families
            .iter()
            .copied()
            .chain(
                named
                    .iter()
                    .flat_map(|named| named.families.keys().map(String::as_str)),
            )
            .collect();
        let mut expected: BTreeSet<(String, String)> = BTreeSet::from([(
            "common".to_owned(),
            format!("--@rules_dx//config:workspace={}", crate::POLICY_LABEL),
        )]);
        for (_, flags) in dx_families::setup_flags(detected.iter().copied()) {
            expected.extend(rc_pairs(&flags.join("\n")));
        }
        if case.rust_off {
            expected.extend(rc_pairs(&dx_preset::render_rust_off()));
        }
        if case.cc_off {
            expected.extend(rc_pairs(&dx_preset::render_cc_off("rules_dx")));
        }
        if case.clippy {
            expected.extend(
                clippy
                    .shipped
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .chain(["-Dwarnings"])
                    .map(|line| {
                        (
                            "common".to_owned(),
                            format!("--@rules_dx//config:clippy_flag={line}"),
                        )
                    }),
            );
        }
        let found = generated_rc(&rendered(&inputs(case.toml, case.families, &[])));
        let clippy_flags: Vec<&str> = found
            .iter()
            .filter_map(|pair| setting(&pair.1))
            .filter(|entry| entry.0 == "clippy_flag")
            .map(|entry| entry.1)
            .collect();
        assert_eq!(
            clippy_flags.last().copied(),
            case.clippy.then_some("-Dwarnings"),
            "{detected:?}"
        );
        let found: BTreeSet<(String, String)> = found
            .into_iter()
            .filter(|pair| setting(&pair.1).is_none_or(|entry| entry.1 != OFF_TOOL))
            .collect();
        assert_eq!(found, expected, "{detected:?}");
    }
}

fn off_tools(toml: Option<&str>, families: &[&str]) -> BTreeSet<String> {
    settings(&rendered(&inputs(toml, families, &[])))
        .into_iter()
        .filter(|entry| entry.1 == OFF_TOOL)
        .filter_map(|entry| entry.0.strip_prefix("tool_").map(str::to_owned))
        .collect()
}

#[test]
fn a_flagged_tool_is_off_exactly_when_no_detected_family_runs_it() {
    let selection = dx_config::effective(None).expect("default selection");
    let workspaces = selection
        .families
        .keys()
        .map(|id| vec![id.as_str()])
        .chain([vec![], vec!["python", "rust", "go"]]);
    for detected in workspaces {
        let runs: BTreeSet<&str> = detected
            .iter()
            .flat_map(|id| {
                let family = &selection.families[*id];
                family
                    .lint
                    .iter()
                    .chain(&family.format)
                    .chain(&family.typecheck)
                    .chain(&family.audit)
                    .map(String::as_str)
            })
            .collect();
        let expected: BTreeSet<String> = crate::FLAGGED_TOOLS
            .iter()
            .filter(|entry| {
                let (tool, runners) = (&entry.0, &entry.1);
                !runs.contains(tool) && !runners.iter().any(|runner| runs.contains(runner))
            })
            .map(|entry| entry.0.to_owned())
            .collect();
        assert_eq!(off_tools(None, &detected), expected, "{detected:?}");
    }
}

struct OffCase {
    toml: Option<&'static str>,
    families: &'static [&'static str],
    on: &'static [&'static str],
    off: &'static [&'static str],
}

#[test]
fn dx_toml_tool_choices_decide_which_tools_are_off() {
    let cases = [
        OffCase {
            toml: None,
            families: &["helm"],
            on: &["kubeconform"],
            off: &[],
        },
        OffCase {
            toml: Some("[families.lua]\nformat = [\"stylua\"]\n"),
            families: &[],
            on: &["stylua", "selene", "luals"],
            off: &[],
        },
        OffCase {
            toml: Some("[families.lua]\nformat = [\"stylua\"]\nlint = []\ntypecheck = []\n"),
            families: &[],
            on: &["stylua"],
            off: &["selene", "luals"],
        },
        OffCase {
            toml: Some("[families.python]\nlint = [\"pydoclint\", \"ruff\"]\ntypecheck = []\n"),
            families: &["python"],
            on: &["pydoclint", "ruff"],
            off: &["ty"],
        },
    ];
    for case in cases {
        let found = off_tools(case.toml, case.families);
        for tool in case.on {
            assert!(!found.contains(*tool), "{tool} stays on: {found:?}");
        }
        for tool in case.off {
            assert!(found.contains(*tool), "{tool} is off: {found:?}");
        }
    }
}
