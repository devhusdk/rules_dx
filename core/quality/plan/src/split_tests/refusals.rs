use super::explicit_cases::{REDOCLY, SQLFLUFF};
use super::shard::Shard;
use crate::real::BASE_TOOLS;
use dx_tool_configs::TOOL_CONFIGS;
use serde_json::json;
use std::fs;

const LINT: Shard = Shard {
    capability: "lint",
    class: "",
    config: None,
    files: &[],
    id: "",
    tool_files: &[],
};

const CMAKELINT: Shard = Shard {
    class: "cmake",
    files: &[("CMakeLists.txt", "cmake_minimum_required(VERSION 3.20)\n")],
    id: "cmakelint",
    ..LINT
};

const CFN_LINT: Shard = Shard {
    class: "cloudformation",
    files: &[(
        "infra/a.yaml",
        "AWSTemplateFormatVersion: \"2010-09-09\"\nResources: {}\n",
    )],
    id: "cfn_lint",
    ..LINT
};

const KUBECONFORM: Shard = Shard {
    class: "kubernetes",
    files: &[("k8s/pod.yaml", "apiVersion: v1\nkind: Pod\n")],
    id: "kubeconform",
    ..LINT
};

const BICEP: Shard = Shard {
    class: "bicep",
    config: Some(("cfg/bicepconfig.json", "{}")),
    files: &[(
        "infra/a.bicep",
        "param name string\noutput value string = name\n",
    )],
    id: "bicep",
    ..LINT
};

const CONTAINER_STRUCTURE_TEST: Shard = Shard {
    capability: "typecheck",
    class: "starlark",
    files: &[("BUILD.bazel", "# images\n")],
    id: "container_structure_test",
    ..LINT
};

const ANSIBLE_LINT: Shard = Shard {
    class: "ansible",
    files: &[("site.yml", "---\n")],
    id: "ansible_lint",
    ..LINT
};

const RUSTFMT: Shard = Shard {
    capability: "format",
    class: "rust",
    config: Some(("rustfmt.toml", "")),
    files: &[("src/main.rs", "x\n")],
    id: "rustfmt",
    ..LINT
};

#[test]
fn an_input_a_tool_would_misread_has_no_plan() {
    for (shard, wanted) in [
        (
            Shard {
                config: Some(("cmake/.cmakelintrc", "quiet\n")),
                ..CMAKELINT
            },
            "cmakelint config",
        ),
        (
            Shard {
                config: Some(("cmake/.cmakelintrc", "spacs=4\n")),
                ..CMAKELINT
            },
            "cmakelint config",
        ),
        (
            Shard {
                config: Some(("cfn/cfn_lint.yaml", "custom_rules: evil.txt\n")),
                ..CFN_LINT
            },
            "not allowed",
        ),
        (KUBECONFORM, "kubernetes_schemas"),
        (
            Shard {
                config: Some((
                    "k8s/schemas.kubeconform.json",
                    r#"{"kubernetes_version":"1.31.0","core_dir":"default","crd_dir":"c"}"#,
                )),
                ..KUBECONFORM
            },
            "local directory",
        ),
        (CONTAINER_STRUCTURE_TEST, "image layout path"),
        (
            Shard {
                tool_files: &[
                    (
                        "_external/a/ansible_collections/dxtest/tiny/MANIFEST.json",
                        "{}",
                    ),
                    (
                        "_external/b/ansible_collections/dxtest/tiny/MANIFEST.json",
                        "{}",
                    ),
                ],
                ..ANSIBLE_LINT
            },
            "dxtest.tiny",
        ),
    ] {
        let error = shard.refused();
        assert!(error.contains(wanted), "{}: {error}", shard.id);
    }
}

#[test]
fn a_config_that_loads_code_or_files_has_no_plan() {
    let sqlfluff = [
        "[sqlfluff]\ndialect = postgresql\n",
        "[sqlfluff]\ntemplater = dbt\n",
        "[sqlfluff]\n[sqlfluff:templater:jinja]\nload_macros_from_path = m\n",
    ];
    let mut cases = Vec::new();
    for capability in ["format", "lint"] {
        for config in sqlfluff {
            cases.push((
                Shard {
                    capability,
                    config: Some(("sql/.sqlfluff", config)),
                    ..SQLFLUFF.shard
                },
                "sqlfluff config",
            ));
        }
        cases.push((
            Shard {
                capability,
                tool_files: &[("sql/sub/.sqlfluff", "[sqlfluff]\ntemplater = python\n")],
                files: &[("sql/sub/c.sql", "select a from t\n")],
                ..SQLFLUFF.shard
            },
            "sql/sub/.sqlfluff",
        ));
    }
    for capability in ["format", "lint", "typecheck"] {
        cases.push((
            Shard {
                capability,
                class: "protobuf",
                config: Some((
                    "buf.yaml",
                    "version: v2\ndeps:\n  - buf.build/googleapis/googleapis\n",
                )),
                files: &[("a/v1/a.proto", "syntax = \"proto3\";\n")],
                id: "buf",
                ..LINT
            },
            "proto_library deps",
        ));
    }
    for (config, wanted) in [
        ("plugins:\n  - ./evil.js\n", "plugins"),
        ("resolve:\n  http:\n    headers: []\n", "resolve"),
        ("extends:\n  - ./other.yaml\n", "extends"),
    ] {
        cases.push((
            Shard {
                config: Some(("api/redocly.yaml", config)),
                ..REDOCLY.shard
            },
            wanted,
        ));
    }
    for (shard, wanted) in cases {
        let error = shard.refused();
        let bound = shard
            .config
            .map_or_else(String::new, |(path, _)| format!("(config {path})"));
        assert!(
            error.contains(wanted) && error.contains(&bound),
            "{} {}: {error}",
            shard.id,
            shard.capability
        );
    }
}

#[test]
fn sqlfluff_has_no_plan_for_a_dialect_it_does_not_know() {
    let error = SQLFLUFF.shard.refused_with(|_, doc| {
        doc["tools"]["sqlfluff"]["dialect"] = json!("n1ql");
    });
    assert!(error.contains("`n1ql` dialect"), "{error}");
}

#[test]
fn a_config_that_no_file_stages_has_no_plan() {
    let error = CMAKELINT.refused_with(|_, doc| {
        doc["tools"]["cmakelint"]["config"] = json!("cmake/missing");
    });
    assert!(error.contains("cmake/missing"), "{error}");
}

#[test]
fn a_path_outside_the_scratch_tree_has_no_plan() {
    let escape = "../evil";
    for (error, wanted) in [
        (
            RUSTFMT.refused_with(|_, doc| {
                doc["sources"][0]["workspace"] = json!(escape);
                doc["stages"][0]["sources"] = json!([escape]);
            }),
            "source",
        ),
        (
            RUSTFMT.refused_with(|_, doc| {
                doc["tools"]["rustfmt"]["files"][0]["mirror_rel"] = json!(escape);
            }),
            "tool file",
        ),
        (
            RUSTFMT.refused_with(|_, doc| {
                doc["tools"]["rustfmt"]["config"] = json!(escape);
            }),
            "tool config",
        ),
    ] {
        assert!(
            error.contains(wanted) && error.contains(escape),
            "{wanted}: {error}"
        );
    }
}

#[test]
fn a_tool_whose_base_config_is_bound_has_no_plan_without_it() {
    for &id in BASE_TOOLS {
        assert!(
            TOOL_CONFIGS
                .iter()
                .any(|config| config.id == id && config.binds_base),
            "{id} never gets its base config"
        );
        let error = Shard {
            class: "any",
            files: &[("src/a.any", "x\n")],
            id,
            ..LINT
        }
        .refused();
        assert!(error.contains("no bound config"), "{id}: {error}");
    }
}

#[test]
fn a_tool_without_a_delegated_mode_refuses_upstream_diagnostics() {
    for shard in [BICEP, CFN_LINT, CMAKELINT, SQLFLUFF.shard] {
        let planned = shard.planned_with(|root, doc| {
            let upstream = root.join("up.json");
            fs::write(&upstream, "{}").unwrap();
            doc["tools"][shard.id]["upstream"] = json!([upstream.to_str().unwrap()]);
        });
        let error = planned.checked(&[]).unwrap_err();
        assert!(error.contains("no delegated mode"), "{}: {error}", shard.id);
    }
}
