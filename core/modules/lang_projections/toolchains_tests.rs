use crate::platforms::platform_table;
use crate::tests::{sample_platforms, two_platforms};
use crate::toolchains::{build_header, toolchain_files_bzl, toolchain_rows, toolchains_build};
use alloc::collections::BTreeMap;
use serde_json::{Value, json};

const ARM64: [&str; 2] = ["@platforms//os:linux", "@platforms//cpu:aarch64"];
const X86_64: [&str; 2] = ["@platforms//os:linux", "@platforms//cpu:x86_64"];
const WASM32: [&str; 2] = ["@platforms//os:none", "@platforms//cpu:wasm32"];

#[derive(Debug, PartialEq, Eq)]
struct Row {
    name: String,
    exec: Option<Vec<String>>,
    target: Option<Vec<String>>,
    settings: Vec<String>,
    toolchain: String,
    toolchain_type: String,
}

fn owned(labels: &[&str]) -> Vec<String> {
    labels.iter().map(|&label| label.to_owned()).collect()
}

fn joined(base: &[&str], extra: &[&str]) -> Vec<String> {
    owned(&[base, extra].concat())
}

fn row(
    name: &str,
    exec: Option<Vec<String>>,
    target: Option<Vec<String>>,
    settings: &[&str],
    toolchain: &str,
    toolchain_type: &str,
) -> Row {
    Row {
        name: name.to_owned(),
        exec,
        target,
        settings: owned(settings),
        toolchain: toolchain.to_owned(),
        toolchain_type: toolchain_type.to_owned(),
    }
}

fn rows_of(manifest: &Value, table: &Value) -> Result<Vec<Row>, String> {
    let platforms = platform_table(table)?;
    Ok(toolchain_rows("x", manifest, &platforms)?
        .into_iter()
        .map(|found| Row {
            name: found.name,
            exec: found.exec,
            target: found.target,
            settings: found.settings,
            toolchain: found.toolchain,
            toolchain_type: found.toolchain_type,
        })
        .collect())
}

fn rows(manifest: &Value, table: &Value) -> Vec<Row> {
    rows_of(manifest, table).unwrap_or_else(|error| panic!("{error}"))
}

fn names(found: &[Row]) -> Vec<&str> {
    found.iter().map(|entry| entry.name.as_str()).collect()
}

#[test]
fn rows_with_more_constraints_sort_first_and_fill_the_target_from_platform_names() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "@rules_dx//x:toolchain_type",
        "platforms": ["linux_arm64", "web_wasm32"],
        "target": "@hub//:{cpu}_{gnu}"
    }});
    let mut table = sample_platforms();
    table["os"]["web"] = serde_json::json!(["@platforms//os:none", "@x//:extra"]);
    assert_eq!(
        rows(&manifest, &table),
        [
            row(
                "r96_exec_web_wasm32",
                Some(owned(&[
                    "@platforms//os:none",
                    "@x//:extra",
                    "@platforms//cpu:wasm32"
                ])),
                None,
                &[],
                "@hub//:wasm32_mac",
                "@rules_dx//x:toolchain_type",
            ),
            row(
                "r97_exec_linux_arm64",
                Some(owned(&ARM64)),
                None,
                &[],
                "@hub//:arm64_gnu",
                "@rules_dx//x:toolchain_type",
            ),
        ]
    );
}

#[test]
fn an_extra_kind_gets_its_own_rows_type_and_target() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64", "web_wasm32"],
        "target": "@h//:{triple}",
        "extra": [{"name": "boot", "type": "@l//:b", "target": "@b//:{triple}"}]
    }});
    assert_eq!(
        rows(&manifest, &sample_platforms()),
        [
            row(
                "r97_exec_boot_linux_arm64",
                Some(owned(&ARM64)),
                None,
                &[],
                "@b//:arm64-gnu",
                "@l//:b"
            ),
            row(
                "r97_exec_boot_web_wasm32",
                Some(owned(&WASM32)),
                None,
                &[],
                "@b//:aarch64-mac",
                "@l//:b"
            ),
            row(
                "r97_exec_linux_arm64",
                Some(owned(&ARM64)),
                None,
                &[],
                "@h//:arm64-gnu",
                "@l//:a"
            ),
            row(
                "r97_exec_web_wasm32",
                Some(owned(&WASM32)),
                None,
                &[],
                "@h//:aarch64-mac",
                "@l//:a"
            ),
        ]
    );
}

#[test]
fn the_side_decides_which_compatible_lists_a_row_has() {
    let both = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64"],
        "target": "@h_{platform}//:toolchain",
        "side": "both"
    }});
    assert_eq!(
        rows(&both, &sample_platforms()),
        [row(
            "r97_both_linux_arm64",
            Some(owned(&ARM64)),
            Some(owned(&ARM64)),
            &[],
            "@h_linux_arm64//:toolchain",
            "@l//:a",
        )]
    );
    let split = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64"],
        "target": "@h_{platform}//:toolchain",
        "side": "target",
        "extra": [{"name": "run", "type": "@l//:b", "target": "@h_{platform}//:toolchain", "side": "exec"}]
    }});
    assert_eq!(
        rows(&split, &sample_platforms()),
        [
            row(
                "r97_exec_run_linux_arm64",
                Some(owned(&ARM64)),
                None,
                &[],
                "@h_linux_arm64//:toolchain",
                "@l//:b"
            ),
            row(
                "r97_target_linux_arm64",
                None,
                Some(owned(&ARM64)),
                &[],
                "@h_linux_arm64//:toolchain",
                "@l//:a"
            ),
        ]
    );
}

#[test]
fn a_kind_without_platforms_is_one_row_with_only_its_settings() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "target": "@l//:one",
        "target_settings": ["@l//:on"]
    }});
    assert_eq!(
        rows(&manifest, &sample_platforms()),
        [row("r99_x", None, None, &["@l//:on"], "@l//:one", "@l//:a")]
    );
}

#[test]
fn a_libc_row_adds_its_constraints_on_the_target_and_extras_inherit_settings() {
    let mut table = sample_platforms();
    table["platforms"]["linux_arm64"]["libc"] =
        serde_json::json!({"musl": {"rust": "r", "c": "c", "constraints": ["@l//:musl"]}});
    let manifest = serde_json::json!({"toolchains": {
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
    assert_eq!(
        rows(&manifest, &table),
        [
            row(
                "r96_linux_arm64_musl",
                Some(owned(&ARM64)),
                Some(joined(&ARM64, &["@l//:musl"])),
                &["@l//:on"],
                "@h_linux_arm64_musl//:t",
                "@l//:a",
            ),
            row(
                "r97_both_linux_arm64",
                Some(owned(&ARM64)),
                Some(owned(&ARM64)),
                &["@l//:on"],
                "@h_linux_arm64//:t",
                "@l//:a",
            ),
            row(
                "r97_exec_cc_linux_arm64",
                Some(owned(&ARM64)),
                None,
                &["@l//:on", "@l//:cc"],
                "@h_linux_arm64//:cc",
                "@l//:c",
            ),
            row(
                "r97_exec_plain_linux_arm64",
                Some(owned(&ARM64)),
                None,
                &["@l//:on"],
                "@h_linux_arm64//:p",
                "@l//:p",
            ),
        ]
    );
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
        "constraints": {"os": {"linux": ["@rules_zig//zig/target:linux_only"]}},
        "extra": [{"name": "run", "type": "@rules_dx//zig:toolchain_type", "target": "@zig_{platform}//:exec"}]
    }});
    let found = rows(&manifest, &two_platforms());
    assert_eq!(
        names(&found),
        [
            "r94_target_linux_arm64_gnu",
            "r94_target_linux_arm64_musl",
            "r94_target_linux_x86_64_gnu",
            "r94_target_linux_x86_64_musl",
            "r97_exec_run_linux_arm64",
            "r97_exec_run_linux_x86_64",
        ]
    );
    assert_eq!(
        found.get(1),
        Some(&row(
            "r94_target_linux_arm64_musl",
            None,
            Some(joined(
                &ARM64,
                &[
                    "@rules_zig//zig/target:linux_only",
                    "@rules_zig//zig/target:musl"
                ]
            )),
            &["@rules_dx//zig:abi_musl"],
            "@zig_musl_linux_arm64_musl//:toolchain",
            "@rules_dx//zig:target_toolchain_type",
        ))
    );
    assert_eq!(
        found.get(3).map(|entry| &entry.target),
        Some(&Some(joined(
            &X86_64,
            &[
                "@rules_zig//zig/target:linux_only",
                "@rules_zig//zig/target:musl"
            ]
        )))
    );
    assert_eq!(
        found.get(4).map(|entry| (&entry.exec, &entry.target)),
        Some((&Some(owned(&ARM64)), &None))
    );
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
    assert_eq!(
        rows(&manifest, &two_platforms()),
        [
            row(
                "r97_exec_linux_arm64",
                Some(owned(&ARM64)),
                None,
                &[],
                "@h_linux_arm64//:toolchain",
                "@l//:a"
            ),
            row(
                "r98_target_odd_x86_32-linux",
                None,
                Some(owned(&["@platforms//cpu:x86_32"])),
                &[],
                "@t//:x86_32-linux",
                "@l//:b",
            ),
        ]
    );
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
    let found = rows(&manifest, &two_platforms());
    let pairs: Vec<_> = found
        .iter()
        .map(|entry| {
            (
                entry.name.as_str(),
                &entry.exec,
                &entry.target,
                entry.toolchain.as_str(),
            )
        })
        .collect();
    assert_eq!(
        pairs,
        [
            (
                "r96_linux_arm64_musl",
                &Some(owned(&ARM64)),
                &Some(joined(&ARM64, &["@l//:musl"])),
                "@swift_linux_arm64_musl//:toolchain"
            ),
            (
                "r97_both_linux_arm64",
                &Some(owned(&ARM64)),
                &Some(owned(&ARM64)),
                "@swift_linux_arm64//:toolchain"
            ),
            (
                "r97_both_linux_x86_64",
                &Some(owned(&X86_64)),
                &Some(owned(&X86_64)),
                "@swift_linux_x86_64//:toolchain"
            ),
            (
                "r97_linux_arm64_to_linux_x86_64",
                &Some(owned(&ARM64)),
                &Some(owned(&X86_64)),
                "@swift_linux_arm64_to_linux_x86_64//:toolchain"
            ),
            (
                "r97_linux_x86_64_to_linux_arm64",
                &Some(owned(&X86_64)),
                &Some(owned(&ARM64)),
                "@swift_linux_x86_64_to_linux_arm64//:toolchain"
            ),
        ]
    );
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
    let targets: Vec<(String, String)> = rows(&manifest, &table)
        .into_iter()
        .map(|entry| (entry.name, entry.toolchain))
        .collect();
    assert_eq!(
        targets,
        [
            ("r97_both_linux_arm64", "@impl//:tc_aarch64_aarch64_linux"),
            ("r97_both_linux_x86_64", "@impl//:tc_x86_64_x86_64_linux"),
            (
                "r97_linux_arm64_to_linux_x86_64",
                "@impl//:tc_aarch64_x86_64_linux"
            ),
            (
                "r97_linux_x86_64_to_linux_arm64",
                "@impl//:tc_x86_64_aarch64_linux"
            ),
        ]
        .map(|(name, toolchain)| (name.to_owned(), toolchain.to_owned()))
    );
}

#[test]
fn os_constraints_apply_to_the_side_with_that_os() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "t", "target": "@h_{platform}//:t", "side": "both",
        "platforms": ["linux_arm64", "web_wasm32"],
        "cross": [["linux_arm64", "web_wasm32"]],
        "constraints": {"os": {"linux": ["@l//:abi"]}}
    }});
    let abi = joined(&ARM64, &["@l//:abi"]);
    assert_eq!(
        rows(&manifest, &sample_platforms()),
        [
            row(
                "r96_both_linux_arm64",
                Some(abi.clone()),
                Some(abi.clone()),
                &[],
                "@h_linux_arm64//:t",
                "t"
            ),
            row(
                "r96_linux_arm64_to_web_wasm32",
                Some(abi),
                Some(owned(&WASM32)),
                &[],
                "@h_linux_arm64_to_web_wasm32//:t",
                "t",
            ),
            row(
                "r97_both_web_wasm32",
                Some(owned(&WASM32)),
                Some(owned(&WASM32)),
                &[],
                "@h_web_wasm32//:t",
                "t"
            ),
        ]
    );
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
    assert_eq!(
        rows(&manifest, &sample_platforms()),
        [
            row(
                "r96_exec_linux_arm64_gated",
                Some(owned(&ARM64)),
                None,
                &["@s//:on"],
                "@h_gated//:t",
                "t"
            ),
            row(
                "r97_exec_linux_arm64_plain",
                Some(owned(&ARM64)),
                None,
                &[],
                "@h_plain//:t",
                "t"
            ),
        ]
    );
}

#[test]
fn os_constraints_join_every_platform_of_that_os() {
    let manifest = serde_json::json!({"toolchains": {
        "type": "t", "target": "@h_{platform}//:t", "platforms": ["linux_arm64"],
        "constraints": {"os": {"linux": ["@l//:os"]}}
    }});
    assert_eq!(
        rows(&manifest, &two_platforms()),
        [row(
            "r96_exec_linux_arm64",
            Some(joined(&ARM64, &["@l//:os"])),
            None,
            &[],
            "@h_linux_arm64//:t",
            "t",
        )]
    );
}

#[test]
fn bad_toolchains_blocks_name_the_problem() {
    let base = serde_json::json!({"type": "t", "target": "@h_{platform}//:t", "platforms": ["linux_arm64"]});
    let with = |key: &str, value: Value| {
        let mut spec = base.clone();
        spec[key] = value;
        spec
    };
    let mut lone = with("libc", serde_json::json!(["musl"]));
    let _unused = lone.as_object_mut().map(|spec| spec.remove("platforms"));
    let cases = [
        (
            with("platforms", serde_json::json!(["beos"])),
            "x: toolchains platform beos is not in platforms.json",
        ),
        (
            with("target", serde_json::json!("@h//:{missing}")),
            "linux_arm64: target @h//:{missing} uses {missing} which is not in its os, cpu, names or variants",
        ),
        (
            with("target", serde_json::json!("@h//:{exec_nope}")),
            "linux_arm64: target @h//:{exec_nope} uses {exec_nope} which is not in its os, cpu, names or variants",
        ),
        (
            with("pairs", serde_json::json!("all")),
            "x: toolchains pairs and cross need side both",
        ),
        (
            with("pairs", serde_json::json!("some")),
            "x: toolchains pairs is not same or all",
        ),
        (lone, "x: toolchains libc needs platforms"),
        (
            with("platforms", serde_json::json!([])),
            "x: toolchains platforms is empty",
        ),
        (
            with(
                "extra",
                serde_json::json!([
                    {"name": "x", "type": "u", "target": "@h//:u", "side": "exec"},
                    {"name": "x", "type": "v", "target": "@h//:v"}
                ]),
            ),
            "x: two toolchains are named r97_exec_x_linux_arm64",
        ),
    ];
    for (spec, expected) in cases {
        assert_eq!(
            rows_of(&serde_json::json!({"toolchains": spec}), &two_platforms()).err(),
            Some(expected.to_owned()),
            "{spec}"
        );
    }
}

#[test]
fn the_build_file_names_platform_constraints_by_key_and_spells_out_the_rest() {
    let mut table = sample_platforms();
    table["platforms"]["linux_arm64"]["libc"] =
        serde_json::json!({"musl": {"rust": "r", "c": "c", "constraints": ["@l//:musl"]}});
    let manifest = serde_json::json!({"toolchains": {
        "type": "@l//:a",
        "platforms": ["linux_arm64"],
        "target": "@h_{platform}//:t",
        "side": "both",
        "target_settings": ["@l//:on"],
        "libc": ["musl"],
        "constraints": {"os": {"linux": ["@l//:abi"]}}
    }});
    let body = r#"
toolchain(
    name = "r95_linux_arm64_musl",
    exec_compatible_with = platform_constraints("linux_arm64") + ["@l//:abi"],
    target_compatible_with = platform_constraints("linux_arm64") + [
        "@l//:musl",
        "@l//:abi",
    ],
    target_settings = [
        "@l//:on",
    ],
    toolchain = "@h_linux_arm64_musl//:t",
    toolchain_type = "@l//:a",
)

toolchain(
    name = "r96_both_linux_arm64",
    exec_compatible_with = platform_constraints("linux_arm64") + ["@l//:abi"],
    target_compatible_with = platform_constraints("linux_arm64") + ["@l//:abi"],
    target_settings = [
        "@l//:on",
    ],
    toolchain = "@h_linux_arm64//:t",
    toolchain_type = "@l//:a",
)
"#;
    assert_eq!(
        toolchains_build("x", &manifest, &table),
        Ok(format!(
            "load(\"//core:platform_key.bzl\", \"platform_constraints\")\n\n{}{body}",
            build_header("x")
        ))
    );
    let plain = serde_json::json!({"toolchains": {"type": "@l//:a", "target": "@l//:one"}});
    assert_eq!(
        toolchains_build("x", &plain, &table),
        Ok(format!(
            "{}\ntoolchain(\n    name = \"r99_x\",\n    toolchain = \"@l//:one\",\n    toolchain_type = \"@l//:a\",\n)\n",
            build_header("x")
        ))
    );
}

#[test]
fn toolchain_files_name_each_language_with_a_toolchains_block() {
    let languages = BTreeMap::from([
        ("a".to_owned(), json!({"toolchains": {}})),
        ("b".to_owned(), json!({})),
        ("c".to_owned(), json!({"toolchains": {}})),
    ]);
    let text = toolchain_files_bzl(&languages).unwrap();
    assert!(
        text.ends_with(
            "TOOLCHAIN_FILES = [\n    \"//toolchains/a:BUILD.bazel\",\n    \"//toolchains/c:BUILD.bazel\",\n]\n"
        ),
        "{text}"
    );
}
