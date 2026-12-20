use crate::aspects::{
    EXPORTS_BEGIN, EXPORTS_END, LOADS_BEGIN, LOADS_END, SHARDS_BEGIN, SHARDS_END, TABLES_BEGIN,
    TABLES_END, all_languages_bzl, aspect_names, load_lines, parse_loads, splice, table_symbols,
};
use crate::manifests::{core_families, manifests, non_language_platforms};
use crate::platforms::{platform_keys_bzl, platform_table, platforms_bzl, platforms_rs};
use crate::quality::{QualityMember, conformance_quality_bzl, quality_members_bzl, quality_rows};
use crate::registries::{
    ecosystems_languages_json, families_languages_json, langs_bzl, lock_registry_bzl,
    lock_registry_entries, lock_registry_json,
};
use crate::toolchains::toolchains_build;
use crate::{parse, render};
use alloc::collections::{BTreeMap, BTreeSet};
use serde_json::{Map, Value};
use std::ffi::OsString;
use std::path::PathBuf;

fn sample() -> BTreeMap<String, Value> {
    let mut found = BTreeMap::new();
    let _unused = found.insert(
        "py".to_owned(),
        serde_json::json!({
            "$schema": "../core/modules/lang.schema.json",
            "name": "py",
            "depcheck": "python",
            "semver": "pep440",
            "ecosystems": ["pip"],
            "platforms": ["linux_x86_64"],
            "manifests": ["pyproject.toml"],
            "lockfiles": ["uv.lock"],
            "pins": ["pins.json"],
            "quality": {
                "bzl": "py/private/quality:py.bzl",
                "aspects": {"format": ["real_py_format_aspect"], "lint": ["real_py_lint_aspect"]},
            },
            "docs": {"bzl": "py/private/docs:docs.bzl", "aspects": ["real_py_docs_aspect"]},
            "commands": {"python_interpreter": "@rules_dx//py:python"},
            "setup": {"hubs": [
                {"ecosystem": "pip", "manifest": "req.in", "lock": "req.txt", "hub": "pypi", "imports": "provides", "state": null, "sources": ["*.cfg", "*.ini"], "toolchain_inputs": ["@rules_dx//py:interpreter_version"]},
                {"ecosystem": "nolock", "manifest": "x", "lock": null, "hub": "h", "imports": "provides", "state": null},
            ]},
        }),
    );
    let _unused1 = found.insert("bare".to_owned(), serde_json::json!({"name": "bare"}));
    found
}

fn no_core() -> Value {
    serde_json::json!({"attr_aspects": {}, "inert": {"kinds": [], "rule_files": []}, "quality": [], "docs": []})
}

#[test]
fn langs_bzl_drops_the_schema_key() {
    let text = langs_bzl(&sample(), &Map::new(), &no_core()).unwrap();
    assert!(text.contains("\"py\": {"), "{text}");
    assert!(!text.contains("$schema"), "{text}");
    assert!(text.contains("bazel run //core/modules:update_lang_projections"));
}

#[test]
fn langs_bzl_writes_the_core_families() {
    let core = serde_json::json!({"quality": [
        {"bzl": "core/quality:families/core.bzl", "family": "core", "owner": "other",
         "classes": ["github_workflow"], "file_extensions": [".yml"],
         "aspects": {"lint": ["real_lint_aspect"]}},
        {"bzl": "core/quality:families/core.bzl", "family": "toml", "owner": "other",
         "classes": ["toml"], "defaults": {"lint": ["taplo"]}},
    ], "docs": []});
    let families = core_families(&core).unwrap();
    assert_eq!(
        Value::Object(families),
        serde_json::json!({
            "core": {"owner": "other", "classes": ["github_workflow"]},
            "toml": {"owner": "other", "classes": ["toml"], "defaults": {"lint": ["taplo"]}},
        })
    );
    let text = langs_bzl(&sample(), &Map::new(), &core).unwrap();
    assert!(
        text.contains("\nCORE_FAMILIES = json.decode(\"\"\"{\n  \"core\": {"),
        "{text}"
    );
    assert!(!text.contains("file_extensions"), "{text}");
}

#[test]
fn core_families_need_an_owner_and_classes_once() {
    let row = |family: &str, owner: Option<&str>| {
        let mut row = serde_json::json!({"bzl": "core/quality:families/core.bzl", "family": family, "classes": ["x"]});
        if let Some(owner) = owner {
            row["owner"] = Value::from(owner);
        }
        row
    };
    let core = |rows: Vec<Value>| serde_json::json!({"quality": rows, "docs": []});
    assert_eq!(
        core_families(&core(vec![row("x", None)])).unwrap_err(),
        "core_aspects family x needs an owner and classes"
    );
    assert_eq!(
        core_families(&core(vec![
            row("x", Some("other")),
            row("x", Some("other"))
        ]))
        .unwrap_err(),
        "core_aspects family x is listed twice"
    );
    let empty = serde_json::json!({"bzl": "core/quality:families/core.bzl"});
    assert_eq!(
        core_families(&core(vec![empty])).unwrap_err(),
        "core_aspects row \"core/quality:families/core.bzl\" names no family or aspects"
    );
    let unmarked = serde_json::json!({"bzl": "core/quality:families/core.bzl", "aspects": {"lint": ["real_x_lint_aspect"]}});
    assert_eq!(
        core_families(&core(vec![unmarked])).unwrap_err(),
        "core_aspects row \"core/quality:families/core.bzl\" names no family or file marks"
    );
}

#[test]
fn quality_members_name_each_family_with_its_bzl_and_capabilities() {
    let core = serde_json::json!({"quality": [
        {"bzl": "core/quality:families/core.bzl", "family": "core",
         "aspects": {"format": ["real_format_aspect"], "lint": ["real_lint_aspect"]}},
        {"bzl": "core/quality:families/core.bzl", "family": "toml"},
        {"bzl": "core/quality:families/core.bzl",
         "aspects": {"typecheck": ["real_x_typecheck_aspect"]}},
    ], "docs": [], "attr_aspects": {"bundle": ["aspect_hints"], "follows_crate": ["crate"]},
        "inert": {"kinds": ["filegroup"], "rule_files": ["@bazel_lib//lib:transitions.bzl"]}});
    let text = quality_members_bzl(&sample(), &core).unwrap();
    assert!(text.contains("QUALITY_MEMBERS = {\n"), "{text}");
    assert!(
        text.contains("QUALITY_ATTR_ASPECTS = {\n    \"bundle\": [\"aspect_hints\"],\n    \"follows_crate\": [\"crate\"],\n}\n"),
        "{text}"
    );
    assert!(
        text.contains("QUALITY_INERT = {\n    \"kinds\": [\n        \"filegroup\",\n    ],\n    \"rule_files\": [\n        \"@bazel_lib//lib:transitions.bzl\",\n    ],\n}\n"),
        "{text}"
    );
    assert!(
        text.contains("    \"core\": {\"bzl\": \"@rules_dx//core/quality:families/core.bzl\", \"capabilities\": [\"format\", \"lint\", \"typecheck\"]},\n"),
        "{text}"
    );
    assert!(
        text.contains("    \"toml\": {\"bzl\": \"@rules_dx//core/quality:families/core.bzl\", \"capabilities\": [\"format\", \"lint\", \"typecheck\"]},\n"),
        "{text}"
    );
    assert!(
        text.contains("    \"py\": {\"bzl\": \"@rules_dx//py/private/quality:py.bzl\", \"capabilities\": [\"format\", \"lint\"]},\n"),
        "{text}"
    );
    assert!(!text.contains("\"bzl\": \"//"), "{text}");
    assert!(!text.contains("bare"), "{text}");
}

#[test]
fn a_core_tool_row_is_a_member_of_its_own() {
    let core = serde_json::json!({"quality": [
        {"bzl": "core/quality:families/core.bzl", "family": "core",
         "aspects": {"lint": ["real_lint_aspect"]}},
        {"bzl": "core/quality:families/core.bzl", "tools": ["biome"],
         "aspects": {"format": ["real_biome_format_aspect"], "lint": ["real_biome_lint_aspect"]}},
    ], "docs": []});
    let bzl = "@rules_dx//core/quality:families/core.bzl".to_owned();
    let caps = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(
        quality_rows(&BTreeMap::new(), &core).unwrap(),
        [
            QualityMember {
                id: "core".to_owned(),
                bzl: bzl.clone(),
                member: "MEMBER".to_owned(),
                capabilities: caps(&["lint"]),
            },
            QualityMember {
                id: "biome".to_owned(),
                bzl,
                member: "BIOME_MEMBER".to_owned(),
                capabilities: caps(&["format", "lint"]),
            },
        ]
    );
}

#[test]
fn quality_members_list_a_family_override_beside_the_language_name() {
    let mut manifests = BTreeMap::new();
    let _unused = manifests.insert(
        "qt".to_owned(),
        serde_json::json!({"name": "qt", "quality": {
            "bzl": "cc/private/quality:cc.bzl", "family": "qml",
            "aspects": {"lint": ["real_cc_lint_aspect"]}}}),
    );
    let text = quality_members_bzl(&manifests, &no_core()).unwrap();
    assert!(text.contains("    \"qml\": {"), "{text}");
    assert!(text.contains("    \"qt\": {"), "{text}");
}

#[test]
fn quality_members_count_only_shard_aspects_as_capabilities() {
    let mut manifests = BTreeMap::new();
    let _unused = manifests.insert(
        "sdk".to_owned(),
        serde_json::json!({"name": "sdk", "quality": {
            "bzl": "sdk/private/quality:sdk.bzl",
            "aspects": {"lint": ["sdk_aspect", "real_sdk_lint_aspect"], "typecheck": ["sdk_aspect"]}}}),
    );
    let text = quality_members_bzl(&manifests, &no_core()).unwrap();
    assert!(text.contains("\"capabilities\": [\"lint\"]"), "{text}");
}

#[test]
fn quality_members_reject_a_family_in_two_bzl_files() {
    let core = serde_json::json!({"quality": [
        {"bzl": "core/quality:families/a.bzl", "family": "py"},
    ], "docs": []});
    assert_eq!(
        quality_members_bzl(&sample(), &core).unwrap_err(),
        "quality family py names both @rules_dx//py/private/quality:py.bzl and @rules_dx//core/quality:families/a.bzl"
    );
}

#[test]
fn lock_registry_skips_hubs_without_a_lock() {
    let entries = lock_registry_entries(&sample()).unwrap();
    assert_eq!(entries.len(), 1);
    let bzl = lock_registry_bzl(&entries).unwrap();
    assert!(
        bzl.contains("    \"pip\": {\n        \"hub\": \"pypi\","),
        "{bzl}"
    );
    assert!(bzl.contains("\"state\": None,"), "{bzl}");
    assert!(
        bzl.contains("\"sources\": [\"*.cfg\", \"*.ini\"],"),
        "{bzl}"
    );
    assert!(
        bzl.contains("\"toolchain_inputs\": [\"@rules_dx//py:interpreter_version\"],"),
        "{bzl}"
    );
    let json = lock_registry_json(&entries).unwrap();
    assert!(!json.contains("state"), "{json}");
    assert!(!json.contains("sources"), "{json}");
    assert!(!json.contains("toolchain_inputs"), "{json}");
    assert!(!json.contains("nolock"), "{json}");
}

#[test]
fn lock_registry_rejects_an_ecosystem_locked_twice() {
    let mut found = sample();
    let _unused = found.insert("py2".to_owned(), found["py"].clone());
    assert_eq!(
        lock_registry_entries(&found).unwrap_err(),
        "setup.hubs ecosystem pip has two locks"
    );
}

#[test]
fn langs_bzl_rejects_a_name_used_twice() {
    let mut found = sample();
    let _unused = found.insert("py2".to_owned(), found["py"].clone());
    assert_eq!(
        langs_bzl(&found, &Map::new(), &no_core()).unwrap_err(),
        "lang.json name py is used twice"
    );
}

#[test]
fn manifests_skip_non_language_dirs() {
    let found = manifests(&[PathBuf::from("appimage/lang.json")]).unwrap();
    assert!(found.is_empty());
}

#[test]
fn non_language_platforms_skip_language_dirs() {
    let found = non_language_platforms(&[PathBuf::from("py/lang.json")]).unwrap();
    assert!(found.is_empty());
}

#[test]
fn langs_bzl_writes_the_non_language_platforms() {
    let mut others = Map::new();
    let _previous = others.insert(
        "appimage".to_owned(),
        serde_json::json!(["linux_arm64", "linux_x86_64"]),
    );
    let text = langs_bzl(&sample(), &others, &no_core()).unwrap();
    let body = text
        .split_once("NON_LANGUAGE_PLATFORMS = json.decode(\"\"\"")
        .and_then(|(_, rest)| rest.split_once("\"\"\")"))
        .map(|(body, _)| body)
        .unwrap_or_else(|| panic!("no NON_LANGUAGE_PLATFORMS line: {text}"));
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        serde_json::json!({"appimage": ["linux_arm64", "linux_x86_64"]})
    );
}

#[test]
fn languages_tables_keep_only_languages_with_entries() {
    let ecosystems = ecosystems_languages_json(&sample()).unwrap();
    assert!(
        ecosystems.contains("\"depcheck\": \"python\""),
        "{ecosystems}"
    );
    assert!(!ecosystems.contains("bare"), "{ecosystems}");
    let families = families_languages_json(&sample(), &no_core()).unwrap();
    assert!(families.contains("\"quality\": {"), "{families}");
    let table: Value = serde_json::from_str(&families).unwrap();
    assert_eq!(
        table["languages"][0]["platforms"],
        serde_json::json!(["linux_x86_64"])
    );
    assert!(
        families.contains("\"python_interpreter\": \"@rules_dx//py:python\""),
        "{families}"
    );
    for key in ["manifests", "lockfiles", "pins"] {
        assert!(table["languages"][0][key].is_array(), "{key}: {families}");
    }
    assert!(!families.contains("bare"), "{families}");
    assert!(!families.contains("depcheck"), "{families}");
}

#[test]
fn all_languages_bzl_rewrites_only_the_generated_blocks() {
    let current = format!(
        "\"\"\"Hand header.\"\"\"\n\n{LOADS_BEGIN}\
         load(\"//gone/private/quality:gone.bzl\", _GONE_MEMBER = \"MEMBER\", _real_gone_lint_aspect = \"real_gone_lint_aspect\")\n\
         load(\"//py/private/quality:py.bzl\", _PY_RECOGNIZER = \"RECOGNIZER\", _real_py_stale_aspect = \"real_py_stale_aspect\")\n\
         load(\"//core/quality:real_core.bzl\", _real_skip = \"real_skip\", \"real_config\")\n\
         {LOADS_END}\nkeep = 1\n\n{EXPORTS_BEGIN}{EXPORTS_END}\n{TABLES_BEGIN}{TABLES_END}\n{SHARDS_BEGIN}{SHARDS_END}"
    );
    let text = all_languages_bzl(&sample(), &no_core(), &current).unwrap();
    assert!(text.starts_with("\"\"\"Hand header.\"\"\""), "{text}");
    assert!(text.contains("keep = 1"), "{text}");
    assert!(
        text.contains(&format!(
            "{LOADS_BEGIN}\
             load(\"//core/quality:real_core.bzl\", \"real_config\", _real_skip = \"real_skip\")\n\
             load(\"//py/private/docs:docs.bzl\", _real_py_docs_aspect = \"real_py_docs_aspect\")\n\
             load(\"//py/private/quality:py.bzl\", _PY_MEMBER = \"MEMBER\", _PY_RECOGNIZER = \"RECOGNIZER\", _real_py_format_aspect = \"real_py_format_aspect\", _real_py_lint_aspect = \"real_py_lint_aspect\")\n\
             {LOADS_END}"
        )),
        "{text}"
    );
    assert!(
        text.contains("real_py_docs_aspect = _real_py_docs_aspect"),
        "{text}"
    );
    assert!(
        text.contains("    \"real_py_lint\": _real_py_lint_aspect,"),
        "{text}"
    );
}

#[test]
fn helper_aspects_get_no_shard_and_no_conformance_subject() {
    let mut manifests = BTreeMap::new();
    let _unused = manifests.insert(
        "sdk".to_owned(),
        serde_json::json!({
            "name": "sdk",
            "quality": {
                "bzl": "sdk/private/quality:sdk.bzl",
                "file_extensions": [],
                "licenses": ["sdk-eula"],
                "aspects": {"lint": ["sdk_aspect"], "typecheck": ["sdk_aspect"]}
            }
        }),
    );
    let current = format!(
        "{LOADS_BEGIN}{LOADS_END}{EXPORTS_BEGIN}{EXPORTS_END}{TABLES_BEGIN}{TABLES_END}{SHARDS_BEGIN}{SHARDS_END}"
    );
    let text = all_languages_bzl(&manifests, &no_core(), &current).unwrap();
    assert!(text.contains("sdk_aspect = _sdk_aspect"), "{text}");
    assert!(!text.contains("\"sdk\": _sdk_aspect"), "{text}");
    let conformance = conformance_quality_bzl(&manifests).unwrap();
    assert!(!conformance.contains("sdk"), "{conformance}");
}

#[test]
fn aspect_names_read_a_list_or_groups_and_reject_other_shapes() {
    assert_eq!(aspect_names(&Value::Null).unwrap(), Vec::<String>::new());
    assert_eq!(
        aspect_names(&serde_json::json!(["a", "b"])).unwrap(),
        ["a", "b"]
    );
    assert_eq!(
        aspect_names(&serde_json::json!({"format": ["a"], "lint": ["b"]})).unwrap(),
        ["a", "b"]
    );
    assert_eq!(
        aspect_names(&serde_json::json!("real_x_lint")).unwrap_err(),
        "aspects is \"real_x_lint\", not a list of aspect names or an object of lists"
    );
    assert_eq!(
        aspect_names(&serde_json::json!({"lint": "real_x_lint"})).unwrap_err(),
        "aspects.lint is not a list of aspect names"
    );
    assert_eq!(
        aspect_names(&serde_json::json!([1])).unwrap_err(),
        "aspect is not a string"
    );
}

#[test]
fn core_rows_join_the_generated_blocks() {
    let core = serde_json::json!({
        "quality": [
            {"bzl": "core/quality:families/core.bzl", "aspects": {"lint": ["real_lint_aspect"]}},
        ],
        "docs": [{"bzl": "tools/docs:aspect.bzl", "aspects": ["real_docs_aspect"]}],
    });
    let current = format!(
        "{LOADS_BEGIN}{LOADS_END}{EXPORTS_BEGIN}{EXPORTS_END}{TABLES_BEGIN}{TABLES_END}{SHARDS_BEGIN}{SHARDS_END}"
    );
    let text = all_languages_bzl(&sample(), &core, &current).unwrap();
    for expected in [
        "load(\"//core/quality:families/core.bzl\", _CORE_MEMBER = \"MEMBER\", _real_lint_aspect = \"real_lint_aspect\")",
        "_FAMILY_MEMBERS = [_CORE_MEMBER, _PY_MEMBER]\n",
        "load(\"//tools/docs:aspect.bzl\", _real_docs_aspect = \"real_docs_aspect\")",
        "real_docs_aspect = _real_docs_aspect",
        "_SHARD_ASPECTS = {\n",
        "    \"real_lint\": _real_lint_aspect,",
        "    \"real_py_lint\": _real_py_lint_aspect,",
    ] {
        assert!(text.contains(expected), "{expected} not in {text}");
    }
    let families = families_languages_json(&sample(), &core).unwrap();
    let families: Value = serde_json::from_str(&families).unwrap();
    assert_eq!(families["core"], core);
    assert_eq!(families["languages"][0]["name"], "py");
}

#[test]
fn table_files_with_one_stem_fail() {
    let files: BTreeSet<String> = ["a/private/quality:x.bzl", "b/private/quality:x.bzl"]
        .map(str::to_owned)
        .into();
    let error = table_symbols(&files).unwrap_err();
    assert!(error.contains("share the table prefix _X_"), "{error}");
}

#[test]
fn load_lines_sort_by_package_then_file() {
    let loads = parse_loads(
        "load(\"//tools/docs/zig:aspect.bzl\", \"z\")\n\
         load(\"//tools/docs:z/aspect.bzl\", \"y\")\n\
         load(\"//tools/docs:aspect.bzl\", \"x\")\n",
    )
    .unwrap();
    assert_eq!(
        load_lines(&loads),
        "load(\"//tools/docs:aspect.bzl\", \"x\")\n\
         load(\"//tools/docs:z/aspect.bzl\", \"y\")\n\
         load(\"//tools/docs/zig:aspect.bzl\", \"z\")\n"
    );
}

fn row_at(text: &str, name: &str) -> Option<usize> {
    text.find(&format!("_{name}\",\n"))
}

#[test]
fn toolchains_build_loads_platform_constraints_and_puts_most_constrained_first() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "@rules_dx//x:toolchain_type",
        "platforms": ["linux_arm64", "web_wasm32"],
        "target": "@hub//:{cpu}_{gnu}"
    }});
    let mut table = sample_platforms();
    table["os"]["web"] = serde_json::json!(["@platforms//os:none", "@x//:extra"]);
    let text = toolchains_build("x", &manifest, &table).unwrap();
    assert!(text.starts_with(
        "load(\"//core:platform_key.bzl\", \"platform_constraints\")\n\n# gazelle:ignore\n"
    ));
    assert!(row_at(&text, "exec_web_wasm32") < row_at(&text, "exec_linux_arm64"));
    assert!(text.contains("toolchain = \"@hub//:arm64_gnu\""));
    assert!(text.contains("    exec_compatible_with = platform_constraints(\"linux_arm64\"),\n"));
    assert!(!text.contains("@platforms//cpu:aarch64"));
    let boot_manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64", "web_wasm32"],
        "target": "@h//:{triple}",
        "extra": [{"name": "boot", "type": "@l//:b", "target": "@b//:{triple}"}]
    }});
    let boot_text = toolchains_build("x", &boot_manifest, &sample_platforms()).unwrap();
    assert!(boot_text.contains("toolchain = \"@h//:aarch64-mac\""));
    assert!(boot_text.contains("toolchain = \"@h//:arm64-gnu\""));
    assert!(row_at(&boot_text, "exec_boot_linux_arm64").is_some());
    assert!(boot_text.contains("toolchain = \"@b//:aarch64-mac\""));
    assert!(boot_text.contains("toolchain_type = \"@l//:b\""));
    let side_manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64"],
        "target": "@h_{platform}//:toolchain",
        "side": "both"
    }});
    let side_text = toolchains_build("x", &side_manifest, &sample_platforms()).unwrap();
    assert!(side_text.contains("toolchain = \"@h_linux_arm64//:toolchain\""));
    assert!(
        side_text.contains("    exec_compatible_with = platform_constraints(\"linux_arm64\"),")
    );
    assert!(
        side_text.contains("    target_compatible_with = platform_constraints(\"linux_arm64\"),")
    );
    let run_manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64"],
        "target": "@h_{platform}//:toolchain",
        "side": "target",
        "extra": [{"name": "run", "type": "@l//:b", "target": "@h_{platform}//:toolchain", "side": "exec"}]
    }});
    let run_text = toolchains_build("x", &run_manifest, &sample_platforms()).unwrap();
    assert!(row_at(&run_text, "target_linux_arm64").is_some());
    assert!(row_at(&run_text, "exec_run_linux_arm64").is_some());
    assert!(!run_text.contains("target_compatible_with = platform_constraints(\"linux_arm64\"),\n    toolchain = \"@h_linux_arm64//:toolchain\",\n    toolchain_type = \"@l//:b\""));
    let settings_manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "target": "@l//:one",
        "target_settings": ["@l//:on"]
    }});
    let settings_text = toolchains_build("x", &settings_manifest, &sample_platforms()).unwrap();
    assert!(row_at(&settings_text, "x").is_some());
    assert!(!settings_text.contains("_compatible_with"));
    assert!(settings_text.contains("    target_settings = [\n        \"@l//:on\",\n    ],\n"));
    let mut libc_table = sample_platforms();
    libc_table["platforms"]["linux_arm64"]["libc"] =
        serde_json::json!({"musl": {"rust": "r", "c": "c", "constraints": ["@l//:musl"]}});
    let libc_manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64"],
        "target": "@h_{platform}//:t",
        "side": "both",
        "target_settings": ["@l//:on"],
        "libc": ["musl"],
        "extra": [
            {"name": "cc", "type": "@l//:c", "target": "@h_{platform}//:cc", "platforms": ["linux_arm64"], "target_settings": ["@l//:on", "@l//:cc"]},
            {"name": "plain", "type": "@l//:p", "target": "@h_{platform}//:p"}
        ]
    }});
    let libc_text = toolchains_build("x", &libc_manifest, &libc_table).unwrap();
    assert!(row_at(&libc_text, "linux_arm64_musl") < row_at(&libc_text, "both_linux_arm64"));
    assert!(libc_text.contains("toolchain = \"@h_linux_arm64_musl//:t\""));
    assert!(libc_text.contains(" + [\"@l//:musl\"],\n    target_settings"));
    assert!(libc_text.contains("_exec_cc_linux_arm64\",\n    exec_compatible_with"));
    assert!(libc_text.contains("        \"@l//:cc\",\n"));
    assert_eq!(libc_text.matches("        \"@l//:on\",\n").count(), 4);
    let missing =
        serde_json::json!({"toolchains": {"type": "t", "platforms": ["beos"], "target": "t"}});
    let _unused = toolchains_build("x", &missing, &table).unwrap_err();
}

#[test]
fn parse_loads_rejects_other_statements() {
    let error = parse_loads("x = 1\n").unwrap_err();
    assert_eq!(error, "\"x = 1\" is not a one-line load of a //label");
}

#[test]
fn splice_fails_without_markers() {
    let _unused = splice("no markers", LOADS_BEGIN, LOADS_END, "").unwrap_err();
}

#[test]
fn conformance_quality_bzl_lists_format_and_lint_subjects() {
    let text = conformance_quality_bzl(&sample()).unwrap();
    assert!(
        text.contains("bazel run //core/modules:update_lang_projections"),
        "{text}"
    );
    assert!(
        text.contains("py_lint_subject = config_subject_rule([real_py_lint_aspect])"),
        "{text}"
    );
    assert!(
        text.contains(
            "load(\"//core/quality/testdata:config_subject.bzl\", \"config_subject_rule\")"
        ),
        "{text}"
    );
    assert!(text.contains("    \"py\": {\n        \"format\": py_format_subject,\n        \"lint\": py_lint_subject,\n    },"), "{text}");
    assert!(!text.contains("bare"), "{text}");
}

#[test]
fn parse_rejects_unknown_kinds() {
    let args: Vec<OsString> = ["nope=x", "--", "a/lang.json"].map(OsString::from).to_vec();
    let error = parse(&args).unwrap_err();
    assert!(error.ends_with(" or toolchains/<lang>"), "{error}");
    let langs_args: Vec<OsString> = ["langs.bzl=out", "--", "a/lang.json"]
        .map(OsString::from)
        .to_vec();
    let (named, inputs) = parse(&langs_args).unwrap();
    assert_eq!(named.get("langs.bzl"), Some(&PathBuf::from("out")));
    assert_eq!(inputs, vec![PathBuf::from("a/lang.json")]);
}
fn sample_platforms() -> Value {
    serde_json::json!({
        "os": {"linux": ["@platforms//os:linux"], "web": ["@platforms//os:none", "@platforms//cpu:wasm32"]},
        "cpu": {"arm64": "@platforms//cpu:aarch64", "wasm32": "@platforms//cpu:wasm32"},
        "platforms": {
            "linux_arm64": {"os": "linux", "cpu": "arm64", "owner": "core", "host": true, "supported": true, "rust": "aarch64-unknown-linux-gnu", "c": "aarch64-unknown-linux-gnu", "names": {"gnu": "gnu", "triple": "arm64-gnu"}},
            "web_wasm32": {"os": "web", "cpu": "wasm32", "owner": "core", "host": false, "supported": false, "rust": "wasm32-unknown-unknown", "c": "wasm32-unknown-unknown", "names": {"gnu": "mac", "triple": "aarch64-mac"}}
        }
    })
}

#[test]
fn platforms_bzl_resolves_constraints_once_and_lists_hosts() {
    let text = platforms_bzl(&sample_platforms()).unwrap();
    let table = platform_table(&sample_platforms()).unwrap();
    assert_eq!(
        table.platforms["linux_arm64"]["constraints"],
        serde_json::json!(["@platforms//os:linux", "@platforms//cpu:aarch64"])
    );
    assert_eq!(
        table.platforms["web_wasm32"]["constraints"],
        serde_json::json!(["@platforms//os:none", "@platforms//cpu:wasm32"])
    );
    assert!(
        text.contains("HOST_PLATFORMS = [\"linux_arm64\"]\n"),
        "{text}"
    );
    assert!(text.contains("visibility(\"public\")"), "{text}");
    assert_eq!(
        platforms_rs(&sample_platforms()).unwrap(),
        "//! Platforms the rules support and the ones that can host the toolchain.\n\n/// Platforms that can host the toolchain.\npub const HOST_PLATFORMS: [&str; 1] = [\"linux_arm64\"];\n/// Platforms the rules support.\npub const SUPPORTED_PLATFORMS: [&str; 1] = [\"linux_arm64\"];\n/// Rust target triples of every platform and libc variant, sorted.\npub const RUST_TRIPLES: [&str; 2] = [\"aarch64-unknown-linux-gnu\", \"wasm32-unknown-unknown\"];\n"
    );
}

#[test]
fn platform_keys_bzl_keeps_only_the_fields_repository_rules_read() {
    let mut table = sample_platforms();
    table["platforms"]["linux_arm64"]["libc"] =
        serde_json::json!({"musl": {"rust": "aarch64-unknown-linux-musl"}});
    let text = platform_keys_bzl(&table).unwrap();
    let body = text
        .split("PLATFORMS = json.decode(\"\"\"")
        .nth(1)
        .and_then(|rest| rest.split("\"\"\")").next())
        .unwrap();
    let decoded: Value = serde_json::from_str(body).unwrap();
    assert_eq!(
        decoded,
        serde_json::json!({
            "linux_arm64": {"os": "linux", "cpu": "arm64", "constraints": ["@platforms//os:linux", "@platforms//cpu:aarch64"], "names": {"gnu": "gnu", "triple": "arm64-gnu"}},
            "web_wasm32": {"os": "web", "cpu": "wasm32", "constraints": ["@platforms//os:none", "@platforms//cpu:wasm32"], "names": {"gnu": "mac", "triple": "aarch64-mac"}}
        })
    );
    assert!(
        text.ends_with("\nHOST_PLATFORMS = [\"linux_arm64\"]\n"),
        "{text}"
    );
}

#[test]
fn platform_outputs_render_from_the_table_parsed_once_by_run() {
    let named = BTreeMap::new();
    let table = sample_platforms();
    assert_eq!(
        render("platforms.rs", &sample(), &Map::new(), &no_core(), &named, Some(&table)).unwrap(),
        platforms_rs(&table).unwrap()
    );
    assert_eq!(
        render(
            "platform_keys.bzl",
            &sample(),
            &Map::new(),
            &no_core(),
            &named,
            Some(&table)
        )
        .unwrap(),
        platform_keys_bzl(&table).unwrap()
    );
    assert_eq!(
        render("platforms.bzl", &sample(), &Map::new(), &no_core(), &named, None).unwrap_err(),
        "platforms outputs need platforms_json=<platforms.json>"
    );
    assert_eq!(
        render("toolchains/py", &sample(), &Map::new(), &no_core(), &named, None).unwrap_err(),
        "toolchains outputs need platforms_json=<platforms.json>"
    );
}

#[test]
fn rust_triples_include_libc_variants() {
    let text = platforms_rs(&two_platforms()).unwrap();
    assert!(
        text.contains("pub const RUST_TRIPLES: [&str; 3] = [\"aarch64-unknown-linux-gnu\", \"r\", \"wasm32-unknown-unknown\"];\n"),
        "{text}"
    );
}

#[test]
fn platform_table_rejects_unknown_cpus_and_guest_support() {
    let mut table = sample_platforms();
    table["platforms"]["linux_arm64"]["cpu"] = serde_json::json!("riscv64");
    let error = platform_table(&table).err().unwrap();
    assert_eq!(error, "linux_arm64: cpu riscv64 is not in the cpu table");
    let mut guest_table = sample_platforms();
    guest_table["platforms"]["web_wasm32"]["supported"] = serde_json::json!(true);
    let guest_error = platform_table(&guest_table).err().unwrap();
    assert_eq!(guest_error, "web_wasm32 is supported but not a host");
}

#[test]
fn platform_table_checks_names_and_emulators() {
    let mut table = sample_platforms();
    table["platforms"]["linux_arm64"]["emulated_by"] = serde_json::json!("web_wasm32");
    let error = platform_table(&table).err().unwrap();
    assert_eq!(
        error,
        "linux_arm64 is emulated_by web_wasm32, which is not another host platform"
    );
    let mut names_table = sample_platforms();
    names_table["platforms"]["linux_arm64"]["names"]["gnu"] = serde_json::json!(3i32);
    let names_error = platform_table(&names_table).err().unwrap();
    assert_eq!(names_error, "linux_arm64 names gnu is not a string");
    let manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64"],
        "target": "@h//:{missing}"
    }});
    let missing_error = toolchains_build("x", &manifest, &sample_platforms())
        .err()
        .unwrap();
    assert!(missing_error.contains("{missing}"), "{missing_error}");
}

fn two_platforms() -> Value {
    let mut table = sample_platforms();
    table["cpu"]["x86_64"] = serde_json::json!("@platforms//cpu:x86_64");
    let mut second = table["platforms"]["linux_arm64"].clone();
    second["cpu"] = serde_json::json!("x86_64");
    table["platforms"]["linux_x86_64"] = second;
    table["platforms"]["linux_arm64"]["libc"] =
        serde_json::json!({"musl": {"rust": "r", "c": "c", "constraints": ["@l//:musl"]}});
    table
}

fn names_of(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.strip_prefix("    name = \""))
        .filter_map(|rest| rest.strip_suffix("\","))
        .filter(|name| *name != "module_srcs")
        .collect()
}

#[test]
fn zig_shape_is_platforms_by_an_abi_axis_with_zig_target_labels() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "@rules_dx//zig:target_toolchain_type",
        "platforms": ["linux_arm64", "linux_x86_64"],
        "target": "@zig_{abi}_{platform}//:toolchain",
        "side": "target",
        "variants": {"abi": {
            "gnu": {"target_settings": ["@rules_dx//zig:abi_gnu"], "constraints": ["@rules_zig//zig/target:gnu"]},
            "musl": {"target_settings": ["@rules_dx//zig:abi_musl"], "constraints": ["@rules_zig//zig/target:musl"]}
        }},
        "constraints": {"platform": {"linux_arm64": ["@rules_zig//zig/target:arm64_only"]}},
        "extra": [{"name": "run", "type": "@rules_dx//zig:toolchain_type", "target": "@zig_{platform}//:exec"}]
    }});
    let text = toolchains_build("zig", &manifest, &two_platforms()).unwrap();
    assert_eq!(
        names_of(&text),
        [
            "r94_target_linux_arm64_gnu",
            "r94_target_linux_arm64_musl",
            "r95_target_linux_x86_64_gnu",
            "r95_target_linux_x86_64_musl",
            "r97_exec_run_linux_arm64",
            "r97_exec_run_linux_x86_64",
        ]
    );
    assert!(text.contains("toolchain = \"@zig_musl_linux_arm64_musl//:toolchain\""));
    assert!(text.contains("\"@rules_dx//zig:abi_musl\""));
    assert!(text.contains("\"@rules_zig//zig/target:arm64_only\""));
    assert_eq!(text.matches("arm64_only").count(), 2);
}

#[test]
fn an_extra_with_empty_platforms_is_one_platformless_cell_beside_a_platform_main() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64"],
        "target": "@h_{platform}//:toolchain",
        "extra": [{
            "name": "odd",
            "type": "@l//:b",
            "side": "target",
            "platforms": [],
            "target": "@t//:{triple}",
            "variants": {"triple": {"x86_32-linux": {"constraints": ["@platforms//cpu:x86_32"]}}}
        }]
    }});
    let text = toolchains_build("x", &manifest, &two_platforms()).unwrap();
    assert_eq!(
        names_of(&text),
        ["r97_exec_linux_arm64", "r98_target_odd_x86_32-linux"]
    );
    assert!(text.contains("toolchain = \"@t//:x86_32-linux\""));
}

#[test]
fn swift_shape_is_every_exec_by_target_pair_plus_a_libc_axis() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "@rules_dx//swift:toolchain_type",
        "platforms": ["linux_arm64", "linux_x86_64"],
        "target": "@swift_{platform}//:toolchain",
        "side": "both",
        "pairs": "all",
        "libc": ["musl"]
    }});
    let text = toolchains_build("swift", &manifest, &two_platforms()).unwrap();
    assert_eq!(
        names_of(&text),
        [
            "r96_linux_arm64_musl",
            "r97_both_linux_arm64",
            "r97_both_linux_x86_64",
            "r97_linux_arm64_to_linux_x86_64",
            "r97_linux_x86_64_to_linux_arm64",
        ]
    );
    assert!(text.contains("toolchain = \"@swift_linux_x86_64_to_linux_arm64//:toolchain\""));
}

#[test]
fn a_target_names_the_exec_platform_of_a_cross_pair_with_exec_placeholders() {
    let mut table = two_platforms();
    table["platforms"]["linux_arm64"]["names"]["cpu_name"] = serde_json::json!("aarch64");
    table["platforms"]["linux_x86_64"]["names"]["cpu_name"] = serde_json::json!("x86_64");
    let manifest = serde_json::json!({"toolchains": {
        "type": "@rules_dx//swift:toolchain_type",
        "platforms": ["linux_arm64", "linux_x86_64"],
        "target": "@impl//:tc_{exec_cpu_name}_{cpu_name}_{exec_os}",
        "side": "both",
        "pairs": "all"
    }});
    let text = toolchains_build("swift", &manifest, &table).unwrap();
    assert!(text.contains("toolchain = \"@impl//:tc_x86_64_aarch64_linux\""));
    assert!(text.contains("toolchain = \"@impl//:tc_aarch64_aarch64_linux\""));
    let unknown = serde_json::json!({"toolchains": {
        "type": "t", "platforms": ["linux_arm64"], "target": "@h//:{exec_nope}"
    }});
    assert!(
        toolchains_build("x", &unknown, &table)
            .unwrap_err()
            .contains("{exec_nope}")
    );
}

#[test]
fn constraints_apply_to_the_side_of_the_platform_they_name() {
    let table = two_platforms();
    let manifest = serde_json::json!({"toolchains": {
        "type": "t", "target": "@h_{platform}//:t", "side": "both",
        "platforms": ["linux_arm64", "linux_x86_64"],
        "cross": [["linux_arm64", "linux_x86_64"]],
        "constraints": {"platform": {"linux_arm64": ["@l//:abi"]}}
    }});
    let text = toolchains_build("x", &manifest, &table).unwrap();
    let cross = text
        .split("toolchain(")
        .find(|block| block.contains("@h_linux_arm64_to_linux_x86_64//:t"))
        .unwrap();
    assert_eq!(cross.matches("@l//:abi").count(), 1);
    assert!(
        cross
            .split("target_compatible_with")
            .next()
            .unwrap()
            .contains("@l//:abi")
    );
    let same = text
        .split("toolchain(")
        .find(|block| block.contains("@h_linux_arm64//:t"))
        .unwrap();
    assert_eq!(same.matches("@l//:abi").count(), 2);
}

#[test]
fn a_variant_setting_makes_a_row_more_specific() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "t", "target": "@h_{flavor}//:t", "platforms": ["linux_arm64"],
        "variants": {"flavor": {
            "plain": {},
            "gated": {"target_settings": ["@s//:on"]}
        }}
    }});
    let text = toolchains_build("x", &manifest, &sample_platforms()).unwrap();
    assert!(row_at(&text, "exec_linux_arm64_gated") < row_at(&text, "exec_linux_arm64_plain"));
}

#[test]
fn cross_pairs_and_os_constraints_are_checked() {
    let table = two_platforms();
    let build = |toolchains: Value| {
        toolchains_build("x", &serde_json::json!({"toolchains": toolchains}), &table)
    };
    let base = serde_json::json!({"type": "t", "target": "@h_{platform}//:t", "platforms": ["linux_arm64"]});
    let with = |key: &str, value: Value| {
        let mut spec = base.clone();
        spec[key] = value;
        spec
    };
    assert!(
        build(with("pairs", serde_json::json!("all")))
            .unwrap_err()
            .contains("side both")
    );
    assert!(
        build(with("pairs", serde_json::json!("some")))
            .unwrap_err()
            .contains("same or all")
    );
    let mut lone = with("libc", serde_json::json!(["musl"]));
    let _unused = lone.as_object_mut().unwrap().remove("platforms");
    assert!(build(lone).unwrap_err().contains("needs platforms"));
    let text = build(with(
        "constraints",
        serde_json::json!({"os": {"linux": ["@l//:os"]}}),
    ))
    .unwrap();
    assert!(
        text.contains("platform_constraints(\"linux_arm64\") + [\"@l//:os\"],\n    toolchain = ")
    );
    let duplicate = serde_json::json!({
        "type": "t", "target": "@h//:t", "platforms": ["linux_arm64"],
        "extra": [{"name": "x", "type": "u", "target": "@h//:u", "side": "exec"}, {"name": "x", "type": "v", "target": "@h//:v"}]
    });
    assert!(
        build(duplicate)
            .unwrap_err()
            .contains("two toolchains are named")
    );
}
