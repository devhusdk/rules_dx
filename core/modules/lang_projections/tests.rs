use crate::aspects::{
    EXPORTS_BEGIN, EXPORTS_END, LOADS_BEGIN, LOADS_END, SHARDS_BEGIN, SHARDS_END, TABLES_BEGIN,
    TABLES_END, all_languages_bzl, aspect_names, load_lines, parse_loads, splice, table_symbols,
};
use crate::manifests::{Manifests, core_families, with_defaults};
use crate::platforms::{
    PLATFORMS_REFRESH, platform_keys_bzl, platform_table, platforms_bzl, platforms_rs,
};
use crate::quality::{QualityMember, conformance_quality_bzl, quality_members_bzl, quality_rows};
use crate::registries::{
    REFRESH, ecosystems_languages_json, families_languages_json, langs_bzl, lock_registry_bzl,
    lock_registry_entries, lock_registry_json,
};
use crate::{parse, render};
use alloc::collections::{BTreeMap, BTreeSet};
use serde_json::Value;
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

fn sample_manifests() -> Manifests {
    Manifests {
        languages: sample(),
        non_languages: BTreeMap::new(),
    }
}

fn no_core() -> Value {
    serde_json::json!({"attr_aspects": {}, "inert": {"kinds": [], "rule_files": []}, "quality": [], "docs": []})
}

fn without(mut value: Value, keys: &[&str]) -> Value {
    if let Some(object) = value.as_object_mut() {
        for key in keys {
            let _removed = object.remove(*key);
        }
    }
    value
}

fn json_decodes(text: &str) -> (String, BTreeMap<String, Value>) {
    let mut skeleton = String::new();
    let mut decoded = BTreeMap::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(" = json.decode(\"\"\"") {
        let name = before.rsplit('\n').next().unwrap_or(before);
        let (body, tail) = after
            .split_once("\"\"\")")
            .unwrap_or_else(|| panic!("{name} has no closing quotes: {text}"));
        let value = serde_json::from_str(body)
            .unwrap_or_else(|error| panic!("{name} is not JSON ({error}): {text}"));
        let _previous = decoded.insert(name.to_owned(), value);
        skeleton.push_str(before);
        skeleton.push_str(" = json.decode(...)");
        rest = tail;
    }
    skeleton.push_str(rest);
    (skeleton, decoded)
}

#[test]
fn a_manifest_without_an_exception_gets_the_defaults() {
    let bare = serde_json::json!({
        "name": "qt",
        "quality": {"family": "qml", "file_extensions": [".qml"], "capabilities": ["lint"]},
        "docs": {},
    });
    assert_eq!(
        with_defaults(bare).unwrap(),
        serde_json::json!({
            "name": "qt",
            "quality": {
                "family": "qml",
                "file_extensions": [".qml"],
                "classes": ["qml"],
                "aspects": {"lint": ["real_qml_lint_aspect"]},
            },
            "docs": {"file_extensions": [".qml"], "aspects": ["real_qt_docs_aspect"]},
        })
    );
}

#[test]
fn a_manifest_keeps_its_exceptions() {
    let full = serde_json::json!({
        "name": "cc",
        "quality": {
            "file_extensions": [".c", ".m"],
            "classes": [],
            "capabilities": ["format", "lint"],
            "aspects": {"lint": ["real_c_lint_aspect"]},
        },
        "docs": {"file_extensions": [".c"], "aspects": []},
    });
    assert_eq!(
        with_defaults(full).unwrap(),
        serde_json::json!({
            "name": "cc",
            "quality": {
                "file_extensions": [".c", ".m"],
                "classes": [],
                "aspects": {
                    "format": ["real_cc_format_aspect"],
                    "lint": ["real_c_lint_aspect"],
                },
            },
            "docs": {"file_extensions": [".c"], "aspects": []},
        })
    );
}

#[test]
fn langs_bzl_keeps_the_keys_starlark_reads() {
    let (skeleton, decoded) = json_decodes(&langs_bzl(&sample_manifests(), &no_core()).unwrap());
    assert_eq!(
        skeleton,
        format!(
            "\"\"\"{REFRESH}\"\"\"\n\n\
             visibility([\"//ansible/...\", \"//core/...\", \"//haskell/...\", \"//julia/...\", \"//ocaml/...\", \"//ruby/...\", \"//tools/...\"])\n\n\
             LANGS = json.decode(...)\n\n\
             CORE_FAMILIES = json.decode(...)\n\n\
             NON_LANGUAGES = json.decode(...)\n"
        )
    );
    let py = &sample()["py"];
    assert_eq!(
        decoded,
        BTreeMap::from([
            ("CORE_FAMILIES".to_owned(), serde_json::json!({})),
            (
                "LANGS".to_owned(),
                serde_json::json!({
                    "bare": {},
                    "py": {
                        "platforms": py["platforms"],
                        "quality": py["quality"],
                        "setup": py["setup"],
                    },
                })
            ),
            ("NON_LANGUAGES".to_owned(), serde_json::json!({})),
        ])
    );
}

#[test]
fn langs_bzl_writes_the_core_families() {
    let core = serde_json::json!({"quality": [
        {"bzl": "core/quality:families/core.bzl", "family": "core",
         "classes": ["github_workflow"], "file_extensions": [".yml"],
         "aspects": {"lint": ["real_lint_aspect"]}},
        {"bzl": "core/quality:families/core.bzl", "family": "toml",
         "classes": ["toml"], "defaults": {"lint": ["taplo"]}},
    ], "docs": []});
    let expected = serde_json::json!({
        "core": {"classes": ["github_workflow"]},
        "toml": {"classes": ["toml"], "defaults": {"lint": ["taplo"]}},
    });
    assert_eq!(Value::Object(core_families(&core).unwrap()), expected);
    let text = langs_bzl(&sample_manifests(), &core).unwrap();
    assert_eq!(json_decodes(&text).1["CORE_FAMILIES"], expected);
}

#[test]
fn core_families_need_classes_once() {
    let row = serde_json::json!({"bzl": "core/quality:families/core.bzl", "family": "x", "classes": ["x"]});
    let core = |rows: Vec<Value>| serde_json::json!({"quality": rows, "docs": []});
    assert_eq!(
        core_families(&core(vec![without(row.clone(), &["classes"])])).unwrap_err(),
        "core_aspects family x needs classes"
    );
    assert_eq!(
        core_families(&core(vec![row.clone(), row])).unwrap_err(),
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
    assert_eq!(
        quality_members_bzl(&sample(), &core).unwrap(),
        format!(
            "\"\"\"{REFRESH}\"\"\"\n\n\
             visibility([\"//core/...\"])\n\n\
             QUALITY_MEMBERS = {{\n    \
             \"core\": {{\"bzl\": \"@rules_dx//core/quality:families/core.bzl\", \"capabilities\": [\"format\", \"lint\", \"typecheck\"]}},\n    \
             \"py\": {{\"bzl\": \"@rules_dx//py/private/quality:py.bzl\", \"capabilities\": [\"format\", \"lint\"]}},\n    \
             \"toml\": {{\"bzl\": \"@rules_dx//core/quality:families/core.bzl\", \"capabilities\": [\"format\", \"lint\", \"typecheck\"]}},\n\
             }}\n\n\
             QUALITY_ATTR_ASPECTS = {{\n    \
             \"bundle\": [\"aspect_hints\"],\n    \
             \"follows_crate\": [\"crate\"],\n\
             }}\n\n\
             QUALITY_INERT = {{\n    \
             \"kinds\": [\n        \
             \"filegroup\",\n    \
             ],\n    \
             \"rule_files\": [\n        \
             \"@bazel_lib//lib:transitions.bzl\",\n    \
             ],\n\
             }}\n"
        )
    );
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
    assert_eq!(
        quality_members_bzl(&manifests, &no_core()).unwrap(),
        format!(
            "\"\"\"{REFRESH}\"\"\"\n\n\
             visibility([\"//core/...\"])\n\n\
             QUALITY_MEMBERS = {{\n    \
             \"qml\": {{\"bzl\": \"@rules_dx//cc/private/quality:cc.bzl\", \"capabilities\": [\"lint\"]}},\n    \
             \"qt\": {{\"bzl\": \"@rules_dx//cc/private/quality:cc.bzl\", \"capabilities\": [\"lint\"]}},\n\
             }}\n\n\
             QUALITY_ATTR_ASPECTS = {{\n}}\n\n\
             QUALITY_INERT = {{\n    \"kinds\": [\n    ],\n    \"rule_files\": [\n    ],\n}}\n"
        )
    );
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
    assert_eq!(
        quality_members_bzl(&manifests, &no_core()).unwrap(),
        format!(
            "\"\"\"{REFRESH}\"\"\"\n\n\
             visibility([\"//core/...\"])\n\n\
             QUALITY_MEMBERS = {{\n    \
             \"sdk\": {{\"bzl\": \"@rules_dx//sdk/private/quality:sdk.bzl\", \"capabilities\": [\"lint\"]}},\n\
             }}\n\n\
             QUALITY_ATTR_ASPECTS = {{\n}}\n\n\
             QUALITY_INERT = {{\n    \"kinds\": [\n    ],\n    \"rule_files\": [\n    ],\n}}\n"
        )
    );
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
    assert_eq!(
        lock_registry_bzl(&entries).unwrap(),
        format!(
            "\"\"\"{REFRESH}\"\"\"\n\n\
             visibility([\"//core/...\", \"//deploy/...\", \"//elixir/...\", \"//julia/...\", \"//python/...\", \"//tools/...\"])\n\n\
             LOCK_REGISTRY = {{\n    \
             \"pip\": {{\n        \
             \"hub\": \"pypi\",\n        \
             \"imports\": \"provides\",\n        \
             \"lock\": \"req.txt\",\n        \
             \"manifest\": \"req.in\",\n        \
             \"sources\": [\"*.cfg\", \"*.ini\"],\n        \
             \"toolchain_inputs\": [\"@rules_dx//py:interpreter_version\"],\n    \
             }},\n\
             }}\n"
        )
    );
    let json: Value = serde_json::from_str(&lock_registry_json(&entries).unwrap()).unwrap();
    assert_eq!(
        json,
        serde_json::json!([{"ecosystem": "pip", "hub": "pypi", "imports": "provides", "lock": "req.txt", "manifest": "req.in"}])
    );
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
    let mut found = sample_manifests();
    let _unused = found
        .languages
        .insert("py2".to_owned(), sample()["py"].clone());
    assert_eq!(
        langs_bzl(&found, &no_core()).unwrap_err(),
        "lang.json name py is used twice"
    );
}

#[test]
fn langs_bzl_keeps_the_non_languages_apart() {
    let image = serde_json::json!({
        "$schema": "../core/modules/lang.schema.json",
        "name": "image",
        "platforms": ["linux_x86_64"],
        "unsupported": {"macos_arm64": "a Linux format"},
    });
    let mut found = sample_manifests();
    let _unused = found
        .non_languages
        .insert("image".to_owned(), image.clone());
    let decoded = json_decodes(&langs_bzl(&found, &no_core()).unwrap()).1;
    assert_eq!(decoded["LANGS"].get("image"), None);
    assert_eq!(
        decoded["NON_LANGUAGES"],
        serde_json::json!({"image": without(image, &["$schema", "name"])})
    );
}

#[test]
fn languages_tables_keep_only_languages_with_entries() {
    let ecosystems: Value =
        serde_json::from_str(&ecosystems_languages_json(&sample()).unwrap()).unwrap();
    assert_eq!(
        ecosystems,
        serde_json::json!({"languages": [
            {"depcheck": "python", "ecosystems": ["pip"], "name": "py", "semver": "pep440"},
        ]})
    );
    let families: Value =
        serde_json::from_str(&families_languages_json(&sample(), &no_core()).unwrap()).unwrap();
    assert_eq!(
        families,
        serde_json::json!({
            "core": no_core(),
            "languages": [without(sample()["py"].clone(), &["$schema", "depcheck", "ecosystems", "semver"])],
        })
    );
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
    assert_eq!(
        all_languages_bzl(&sample(), &no_core(), &current).unwrap(),
        format!(
            "\"\"\"Hand header.\"\"\"\n\n{LOADS_BEGIN}\
             load(\"//core/quality:real_core.bzl\", \"real_config\", _real_skip = \"real_skip\")\n\
             load(\"//py/private/docs:docs.bzl\", _real_py_docs_aspect = \"real_py_docs_aspect\")\n\
             load(\"//py/private/quality:py.bzl\", _PY_MEMBER = \"MEMBER\", _PY_RECOGNIZER = \"RECOGNIZER\", _real_py_format_aspect = \"real_py_format_aspect\", _real_py_lint_aspect = \"real_py_lint_aspect\")\n\
             {LOADS_END}\nkeep = 1\n\n{EXPORTS_BEGIN}\
             real_py_docs_aspect = _real_py_docs_aspect\n\n\
             real_py_format_aspect = _real_py_format_aspect\n\n\
             real_py_lint_aspect = _real_py_lint_aspect\n\
             {EXPORTS_END}\n{TABLES_BEGIN}\
             _FAMILY_MEMBERS = [_PY_MEMBER]\n\
             {TABLES_END}\n{SHARDS_BEGIN}\
             _SHARD_ASPECTS = {{\n    \
             \"real_py_format\": _real_py_format_aspect,\n    \
             \"real_py_lint\": _real_py_lint_aspect,\n\
             }}\n\
             {SHARDS_END}"
        )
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
    assert_eq!(
        all_languages_bzl(&manifests, &no_core(), &current).unwrap(),
        format!(
            "{LOADS_BEGIN}\
             load(\"//sdk/private/quality:sdk.bzl\", _SDK_MEMBER = \"MEMBER\", _sdk_aspect = \"sdk_aspect\")\n\
             {LOADS_END}{EXPORTS_BEGIN}\
             sdk_aspect = _sdk_aspect\n\
             {EXPORTS_END}{TABLES_BEGIN}\
             _FAMILY_MEMBERS = [_SDK_MEMBER]\n\
             {TABLES_END}{SHARDS_BEGIN}\
             _SHARD_ASPECTS = {{\n}}\n\
             {SHARDS_END}"
        )
    );
    assert_eq!(
        conformance_quality_bzl(&manifests).unwrap(),
        format!(
            "\"\"\"{REFRESH}\"\"\"\n\n\
             load(\"//core/quality/testdata:config_subject.bzl\", \"config_subject_rule\")\n\n\
             visibility([\"//...\"])\n\n\
             QUALITY_SUBJECTS = {{\n}}\n"
        )
    );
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
    assert_eq!(
        all_languages_bzl(&sample(), &core, &current).unwrap(),
        format!(
            "{LOADS_BEGIN}\
             load(\"//core/quality:families/core.bzl\", _CORE_MEMBER = \"MEMBER\", _real_lint_aspect = \"real_lint_aspect\")\n\
             load(\"//py/private/docs:docs.bzl\", _real_py_docs_aspect = \"real_py_docs_aspect\")\n\
             load(\"//py/private/quality:py.bzl\", _PY_MEMBER = \"MEMBER\", _real_py_format_aspect = \"real_py_format_aspect\", _real_py_lint_aspect = \"real_py_lint_aspect\")\n\
             load(\"//tools/docs:aspect.bzl\", _real_docs_aspect = \"real_docs_aspect\")\n\
             {LOADS_END}{EXPORTS_BEGIN}\
             real_lint_aspect = _real_lint_aspect\n\n\
             real_py_docs_aspect = _real_py_docs_aspect\n\n\
             real_py_format_aspect = _real_py_format_aspect\n\n\
             real_py_lint_aspect = _real_py_lint_aspect\n\n\
             real_docs_aspect = _real_docs_aspect\n\
             {EXPORTS_END}{TABLES_BEGIN}\
             _FAMILY_MEMBERS = [_CORE_MEMBER, _PY_MEMBER]\n\
             {TABLES_END}{SHARDS_BEGIN}\
             _SHARD_ASPECTS = {{\n    \
             \"real_lint\": _real_lint_aspect,\n    \
             \"real_py_format\": _real_py_format_aspect,\n    \
             \"real_py_lint\": _real_py_lint_aspect,\n\
             }}\n\
             {SHARDS_END}"
        )
    );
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
    assert_eq!(
        table_symbols(&files).unwrap_err(),
        "a/private/quality:x.bzl and b/private/quality:x.bzl share the table prefix _X_"
    );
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
    assert_eq!(
        conformance_quality_bzl(&sample()).unwrap(),
        format!(
            "\"\"\"{REFRESH}\"\"\"\n\n\
             load(\"//core/quality/testdata:config_subject.bzl\", \"config_subject_rule\")\n\
             load(\"//py/private/quality:py.bzl\", \"real_py_format_aspect\", \"real_py_lint_aspect\")\n\n\
             visibility([\"//...\"])\n\n\
             py_format_subject = config_subject_rule([real_py_format_aspect])\n\n\
             py_lint_subject = config_subject_rule([real_py_lint_aspect])\n\n\
             QUALITY_SUBJECTS = {{\n    \
             \"py\": {{\n        \
             \"format\": py_format_subject,\n        \
             \"lint\": py_lint_subject,\n    \
             }},\n\
             }}\n"
        )
    );
}

#[test]
fn parse_rejects_unknown_kinds() {
    let args: Vec<OsString> = ["nope=x", "--", "a/lang.json"].map(OsString::from).to_vec();
    assert_eq!(
        parse(&args).unwrap_err(),
        "nope=x: expected <kind>=<path>, kind one of all_languages.bzl, all_languages_src, \
         conformance_quality.bzl, core_aspects, ecosystems_languages.json, \
         families_languages.json, langs.bzl, lock_registry.bzl, lock_registry.json, \
         quality_members.bzl, platform_keys.bzl, platforms.bzl, platforms.rs, platforms_json \
         or toolchains/<lang>"
    );
    let twice: Vec<OsString> = ["langs.bzl=a", "langs.bzl=b"].map(OsString::from).to_vec();
    assert_eq!(parse(&twice).unwrap_err(), "langs.bzl given twice");
    let langs_args: Vec<OsString> = ["langs.bzl=out", "--", "a/lang.json"]
        .map(OsString::from)
        .to_vec();
    let (named, inputs) = parse(&langs_args).unwrap();
    assert_eq!(named.get("langs.bzl"), Some(&PathBuf::from("out")));
    assert_eq!(inputs, vec![PathBuf::from("a/lang.json")]);
}
pub(super) fn sample_platforms() -> Value {
    serde_json::json!({
        "os": {"linux": ["@platforms//os:linux"], "web": ["@platforms//os:none", "@platforms//cpu:wasm32"]},
        "cpu": {"arm64": "@platforms//cpu:aarch64", "wasm32": "@platforms//cpu:wasm32"},
        "glibc": "2.17",
        "host_glibc": "2.31",
        "min_os": {"linux": "5.4"},
        "platforms": {
            "linux_arm64": {"os": "linux", "cpu": "arm64", "owner": "core", "host": true, "supported": true, "rust": "aarch64-unknown-linux-gnu", "c": "aarch64-unknown-linux-gnu", "names": {"gnu": "gnu", "triple": "arm64-gnu"}},
            "web_wasm32": {"os": "web", "cpu": "wasm32", "owner": "core", "host": false, "supported": false, "rust": "wasm32-unknown-unknown", "c": "wasm32-unknown-unknown", "names": {"gnu": "mac", "triple": "aarch64-mac"}}
        }
    })
}

pub(super) fn two_platforms() -> Value {
    let mut table = sample_platforms();
    table["cpu"]["x86_64"] = serde_json::json!("@platforms//cpu:x86_64");
    let mut second = table["platforms"]["linux_arm64"].clone();
    second["cpu"] = serde_json::json!("x86_64");
    table["platforms"]["linux_x86_64"] = second;
    table["platforms"]["linux_arm64"]["libc"] =
        serde_json::json!({"musl": {"rust": "r", "c": "c", "constraints": ["@l//:musl"]}});
    table
}

#[test]
fn platforms_bzl_resolves_constraints_once_and_lists_hosts() {
    let (skeleton, decoded) = json_decodes(&platforms_bzl(&sample_platforms()).unwrap());
    let table = platform_table(&sample_platforms()).unwrap();
    assert_eq!(
        table.platforms["linux_arm64"]["constraints"],
        serde_json::json!(["@platforms//os:linux", "@platforms//cpu:aarch64"])
    );
    assert_eq!(
        table.platforms["web_wasm32"]["constraints"],
        serde_json::json!(["@platforms//os:none", "@platforms//cpu:wasm32"])
    );
    assert_eq!(
        skeleton,
        format!(
            "\"\"\"{PLATFORMS_REFRESH}\"\"\"\n\n\
             visibility(\"public\")\n\n\
             PLATFORMS = json.decode(...)\n\n\
             OS_CONSTRAINTS = json.decode(...)\n\n\
             CPU_CONSTRAINTS = json.decode(...)\n\n\
             EMULATED_BY = json.decode(...)\n\n\
             GLIBC_FLOOR = \"2.17\"\n\n\
             HOST_GLIBC_FLOOR = \"2.31\"\n\n\
             MIN_OS_FLOOR = json.decode(...)\n\n\
             HOST_PLATFORMS = [\"linux_arm64\"]\n\n\
             SUPPORTED_PLATFORMS = [\"linux_arm64\"]\n"
        )
    );
    let mut platforms = sample_platforms()["platforms"].clone();
    for (name, constraints) in [
        (
            "linux_arm64",
            ["@platforms//os:linux", "@platforms//cpu:aarch64"],
        ),
        (
            "web_wasm32",
            ["@platforms//os:none", "@platforms//cpu:wasm32"],
        ),
    ] {
        platforms[name]["constraints"] = serde_json::json!(constraints);
        platforms[name]["libc"] = serde_json::json!({});
    }
    assert_eq!(
        decoded,
        BTreeMap::from([
            (
                "CPU_CONSTRAINTS".to_owned(),
                sample_platforms()["cpu"].clone()
            ),
            ("EMULATED_BY".to_owned(), serde_json::json!({})),
            (
                "MIN_OS_FLOOR".to_owned(),
                sample_platforms()["min_os"].clone()
            ),
            (
                "OS_CONSTRAINTS".to_owned(),
                sample_platforms()["os"].clone()
            ),
            ("PLATFORMS".to_owned(), platforms),
        ])
    );
    assert_eq!(
        platforms_rs(&sample_platforms()).unwrap(),
        "//! Platforms the rules support and the ones that can host the toolchain.\n\n/// Platforms that can host the toolchain.\npub const HOST_PLATFORMS: [&str; 1] = [\"linux_arm64\"];\n/// Platforms the rules support.\npub const SUPPORTED_PLATFORMS: [&str; 1] = [\"linux_arm64\"];\n/// Hosts that no language supports, with the reason.\npub const UNSUPPORTED_HOSTS: [(&str, &str); 0] = [];\n/// Rust target triples of every platform and libc variant, sorted.\npub const RUST_TRIPLES: [&str; 2] = [\"aarch64-unknown-linux-gnu\", \"wasm32-unknown-unknown\"];\n"
    );
}

#[test]
fn platform_keys_bzl_keeps_only_the_fields_repository_rules_read() {
    let mut table = sample_platforms();
    table["platforms"]["linux_arm64"]["libc"] =
        serde_json::json!({"musl": {"rust": "aarch64-unknown-linux-musl"}});
    let (skeleton, decoded) = json_decodes(&platform_keys_bzl(&table).unwrap());
    assert_eq!(
        skeleton,
        format!(
            "\"\"\"{PLATFORMS_REFRESH}\"\"\"\n\n\
             visibility(\"public\")\n\n\
             PLATFORMS = json.decode(...)\n\n\
             HOST_PLATFORMS = [\"linux_arm64\"]\n"
        )
    );
    assert_eq!(
        decoded["PLATFORMS"],
        serde_json::json!({
            "linux_arm64": {"os": "linux", "cpu": "arm64", "constraints": ["@platforms//os:linux", "@platforms//cpu:aarch64"], "names": {"gnu": "gnu", "triple": "arm64-gnu"}},
            "web_wasm32": {"os": "web", "cpu": "wasm32", "constraints": ["@platforms//os:none", "@platforms//cpu:wasm32"], "names": {"gnu": "mac", "triple": "aarch64-mac"}}
        })
    );
}

#[test]
fn platform_outputs_render_from_the_table_parsed_once_by_run() {
    let named = BTreeMap::new();
    let table = sample_platforms();
    assert_eq!(
        render(
            "platforms.rs",
            &sample_manifests(),
            &no_core(),
            &named,
            Some(&table)
        )
        .unwrap(),
        platforms_rs(&table).unwrap()
    );
    assert_eq!(
        render(
            "platform_keys.bzl",
            &sample_manifests(),
            &no_core(),
            &named,
            Some(&table)
        )
        .unwrap(),
        platform_keys_bzl(&table).unwrap()
    );
    assert_eq!(
        render(
            "platforms.bzl",
            &sample_manifests(),
            &no_core(),
            &named,
            None
        )
        .unwrap_err(),
        "platforms outputs need platforms_json=<platforms.json>"
    );
    assert_eq!(
        render(
            "toolchains/py",
            &sample_manifests(),
            &no_core(),
            &named,
            None
        )
        .unwrap_err(),
        "toolchains outputs need platforms_json=<platforms.json>"
    );
}

#[test]
fn rust_triples_include_libc_variants() {
    assert_eq!(
        platforms_rs(&two_platforms()).unwrap(),
        "//! Platforms the rules support and the ones that can host the toolchain.\n\n\
         /// Platforms that can host the toolchain.\n\
         pub const HOST_PLATFORMS: [&str; 2] = [\"linux_arm64\", \"linux_x86_64\"];\n\
         /// Platforms the rules support.\n\
         pub const SUPPORTED_PLATFORMS: [&str; 2] = [\"linux_arm64\", \"linux_x86_64\"];\n\
         /// Hosts that no language supports, with the reason.\n\
         pub const UNSUPPORTED_HOSTS: [(&str, &str); 0] = [];\n\
         /// Rust target triples of every platform and libc variant, sorted.\n\
         pub const RUST_TRIPLES: [&str; 3] = [\"aarch64-unknown-linux-gnu\", \"r\", \"wasm32-unknown-unknown\"];\n"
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
fn a_minimum_os_is_a_version_of_a_listed_os() {
    for (floors, error) in [
        (
            serde_json::json!({"haiku": "1"}),
            "platforms.json min_os haiku is not in the os table",
        ),
        (
            serde_json::json!({"linux": 5}),
            "platforms.json min_os linux is not a string",
        ),
        (
            serde_json::json!("5.4"),
            "platforms.json min_os is not an object",
        ),
    ] {
        let mut table = sample_platforms();
        table["min_os"] = floors;
        assert_eq!(platform_table(&table).err().unwrap(), error);
    }
}

#[test]
fn an_unsupported_host_says_why() {
    let mut table = sample_platforms();
    table["platforms"]["linux_arm64"]["supported"] = serde_json::json!(false);
    assert!(platform_table(&table).is_err());
    table["platforms"]["linux_arm64"]["unsupported"] = serde_json::json!("");
    assert!(platform_table(&table).is_err());
    table["platforms"]["linux_arm64"]["unsupported"] = serde_json::json!("no runner");
    let rendered = platforms_rs(&table).unwrap();
    assert!(
        rendered.contains("= [(\"linux_arm64\", \"no runner\")];"),
        "{rendered}"
    );
    table["platforms"]["linux_arm64"]["supported"] = serde_json::json!(true);
    assert!(platform_table(&table).is_err());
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
}
