use super::parse;
use crate::ModuleError;
use crate::compare_module_versions;
use crate::label_path;
use crate::local_rules_dx;
use std::path::Path;

const PATCHED: &str = "bazel_dep(name = \"demo\", version = \"1.0.0\")\nsingle_version_override(\n    module_name = \"demo\",\n    patch_strip = 1,\n    patches = [\"//patches/demo:fix.patch\"],\n    version = \"1.0.0\",\n)\n";

#[test]
fn label_path_maps_main_repository_labels_only() {
    assert_eq!(label_path("//:Cargo.toml"), Ok("Cargo.toml".to_owned()));
    assert_eq!(
        label_path("//a/b:Cargo.toml"),
        Ok("a/b/Cargo.toml".to_owned())
    );
    for label in [
        "@x//a:Cargo.toml",
        ":Cargo.toml",
        "//../a:Cargo.toml",
        "//a:../Cargo.toml",
        "//a",
    ] {
        assert!(label_path(label).is_err(), "{label}");
    }
}

#[test]
fn single_version_override_is_found_missing_ambiguous_or_computed() {
    let module = parse(PATCHED);
    assert_eq!(
        module.single_version_override("demo").expect("found").line,
        2
    );
    assert_eq!(
        module.override_version("demo").expect("literal").value,
        "1.0.0"
    );
    assert_eq!(
        module.single_version_override("other"),
        Err(ModuleError::OverrideNotFound {
            name: "other".to_owned()
        })
    );
    let twice = parse(
        "single_version_override(module_name = \"demo\", version = \"1\")\nsingle_version_override(module_name = \"demo\", version = \"2\")\n",
    );
    assert_eq!(
        twice.single_version_override("demo"),
        Err(ModuleError::OverrideAmbiguous {
            count: 2,
            name: "demo".to_owned()
        })
    );
    let computed =
        parse("N = \"demo\"\nsingle_version_override(module_name = N, version = \"1\")\n");
    assert_eq!(
        computed.single_version_override("demo"),
        Err(ModuleError::OverrideComputedName { line: 2 })
    );
    let patch_only = parse("single_version_override(module_name = \"demo\", patches = [])\n");
    assert_eq!(
        patch_only.override_version("demo"),
        Err(ModuleError::OverrideMissingVersion {
            line: 1,
            name: "demo".to_owned()
        })
    );
    let computed_version =
        parse("V = \"1\"\nsingle_version_override(module_name = \"demo\", version = V)\n");
    assert_eq!(
        computed_version.override_version("demo"),
        Err(ModuleError::OverrideComputedVersion {
            line: 2,
            name: "demo".to_owned()
        })
    );
}

#[test]
fn set_override_version_keeps_the_patches_and_the_bazel_dep() {
    let out = parse(PATCHED)
        .set_override_version("demo", "1.2.0")
        .expect("edits");
    assert_eq!(
        out,
        PATCHED.replace("    version = \"1.0.0\",", "    version = \"1.2.0\",")
    );
    let reparsed = parse(&out);
    assert_eq!(
        reparsed.bazel_dep_version("demo").expect("dep").value,
        "1.0.0"
    );
    assert_eq!(
        reparsed
            .single_version_override("demo")
            .expect("override")
            .str_list("patches"),
        vec!["//patches/demo:fix.patch"]
    );
}

#[test]
fn floor_comment_reads_the_lines_directly_above() {
    assert_eq!(
        parse("# unrelated\nbazel_dep(name = \"demo\", version = \"1.0.0\")\n")
            .floor_comment("demo"),
        Ok(None)
    );
    let multi = "# keep\n# floor: a\n# floor: b\nbazel_dep(name = \"demo\", version = \"1.0.0\")\n";
    assert_eq!(
        parse(multi).floor_comment("demo"),
        Ok(Some("a b".to_owned()))
    );
    let gap = "# floor: stale\n\nbazel_dep(name = \"demo\", version = \"1.0.0\")\n";
    assert_eq!(parse(gap).floor_comment("demo"), Ok(None));
}

#[test]
fn module_versions_follow_bazel_order() {
    use core::cmp::Ordering::{Equal, Greater, Less};
    for (left_value, right_value, order) in [
        ("34.0.bcr.1", "34.0.bcr.2", Less),
        ("34.0", "34.0.bcr.1", Less),
        ("2.0.0-alpha.6", "2.0.0", Less),
        ("2.0.0-alpha.6", "2.0.0-alpha.10", Less),
        ("2.0.0-alpha.6", "2.0.0-beta.1", Less),
        ("0.2.9", "0.2.10", Less),
        ("7.1", "7.1.0", Less),
        ("1.0.0+build", "1.0.0", Equal),
        ("1.0.0", "", Less),
        ("5.4.6.bcr.1", "5.4.6", Greater),
        ("1.0.0", "1.0.0", Equal),
        ("", "", Equal),
        ("20230802.0", "20230802.0.bcr.1", Less),
        ("1.0.0-1", "1.0.0-rc", Less),
        ("1.9", "1.x", Less),
        ("9999999999999999999", "18446744073709551615", Less),
        ("1.01", "1.1", Less),
        ("1.01", "1.0", Greater),
        ("1.01.0", "1.1", Less),
    ] {
        assert_eq!(
            compare_module_versions(left_value, right_value),
            order,
            "{left_value} vs {right_value}"
        );
        assert_eq!(
            compare_module_versions(right_value, left_value),
            order.reverse(),
            "{right_value} vs {left_value}"
        );
    }
}

#[test]
fn dropping_an_override_patch_keeps_the_others() {
    let lines = "single_version_override(\n    module_name = \"m\",\n    patch_strip = 1,\n    patches = [\n        \"//patches/m:a.patch\",\n        \"//patches/m:b.patch\",\n    ],\n    version = \"1.0.0\",\n)\n";
    let inline = "single_version_override(module_name = \"m\", patches = [\"//patches/m:a.patch\", \"//patches/m:b.patch\"], version = \"1.0.0\")\n";
    for (source, label, after) in [
        (
            lines,
            "//patches/m:a.patch",
            "single_version_override(\n    module_name = \"m\",\n    patch_strip = 1,\n    patches = [\n        \"//patches/m:b.patch\",\n    ],\n    version = \"1.0.0\",\n)\n",
        ),
        (
            inline,
            "//patches/m:a.patch",
            "single_version_override(module_name = \"m\", patches = [\"//patches/m:b.patch\"], version = \"1.0.0\")\n",
        ),
        (
            inline,
            "//patches/m:b.patch",
            "single_version_override(module_name = \"m\", patches = [\"//patches/m:a.patch\"], version = \"1.0.0\")\n",
        ),
    ] {
        assert_eq!(
            parse(source)
                .without_override_patch("m", label)
                .expect("drops"),
            after
        );
    }
}

#[test]
fn dropping_the_last_override_patch_drops_patch_strip() {
    let source = "single_version_override(\n    module_name = \"m\",\n    patch_strip = 1,\n    patches = [\n        \"//patches/m:a.patch\",\n    ],\n    version = \"1.0.0\",\n)\n";
    assert_eq!(
        parse(source)
            .without_override_patch("m", "//patches/m:a.patch")
            .expect("drops"),
        "single_version_override(\n    module_name = \"m\",\n    version = \"1.0.0\",\n)\n",
    );
    let inline = "single_version_override(module_name = \"m\", patches = [\"//patches/m:a.patch\"], patch_strip = 1, version = \"1.0.0\")\n";
    assert_eq!(
        parse(inline)
            .without_override_patch("m", "//patches/m:a.patch")
            .expect("drops"),
        "single_version_override(module_name = \"m\", version = \"1.0.0\")\n",
    );
    let trailing = "single_version_override(module_name = \"m\", version = \"1.0.0\", patches = [\"//patches/m:a.patch\"], patch_strip = 1)\n";
    assert_eq!(
        parse(trailing)
            .without_override_patch("m", "//patches/m:a.patch")
            .expect("drops"),
        "single_version_override(module_name = \"m\", version = \"1.0.0\")\n",
    );
}

#[test]
fn dropping_an_unlisted_override_patch_is_an_error() {
    let source = "single_version_override(module_name = \"m\", version = \"1.0.0\")\n";
    let error = parse(source)
        .without_override_patch("m", "//patches/m:a.patch")
        .expect_err("not listed");
    let text = error.to_string();
    assert!(
        text.contains("does not list") && text.contains("//patches/m:a.patch"),
        "{text}"
    );
}

#[test]
fn a_patch_list_bound_to_a_name_reads_and_drops_like_a_literal() {
    let source = "_PATCHES = [\n    \"//patches/m:a.patch\",\n    \"//patches/m:b.patch\",\n]\n\nsingle_version_override(\n    module_name = \"m\",\n    patches = _PATCHES,\n    version = \"1.0.0\",\n)\n\next.tag(patches = _PATCHES)\n";
    let module = parse(source);
    assert_eq!(
        module
            .single_version_override("m")
            .expect("found")
            .str_list("patches"),
        ["//patches/m:a.patch", "//patches/m:b.patch"]
    );
    assert_eq!(
        module
            .without_override_patch("m", "//patches/m:a.patch")
            .expect("drops"),
        source.replace("    \"//patches/m:a.patch\",\n", ""),
    );
}

#[test]
fn added_patch_lists_read_and_drop_like_one_literal() {
    let source = "_PATCHES = [\n    \"//patches/m:a.patch\",\n    \"//patches/m:b.patch\",\n]\n\nsingle_version_override(\n    module_name = \"m\",\n    patches = _PATCHES + [\"//patches/m:c.patch\"],\n    version = \"1.0.0\",\n)\n";
    let module = parse(source);
    assert_eq!(
        module
            .single_version_override("m")
            .expect("found")
            .str_list("patches"),
        [
            "//patches/m:a.patch",
            "//patches/m:b.patch",
            "//patches/m:c.patch"
        ]
    );
    assert_eq!(
        module
            .without_override_patch("m", "//patches/m:a.patch")
            .expect("drops"),
        source.replace("    \"//patches/m:a.patch\",\n", ""),
    );
    assert_eq!(
        module
            .without_override_patch("m", "//patches/m:c.patch")
            .expect("drops"),
        source.replace("[\"//patches/m:c.patch\"]", "[]"),
    );
}

#[test]
fn a_name_bound_twice_or_to_a_non_list_stays_an_identifier() {
    for source in [
        "_P = [\"//patches/m:a.patch\"]\n_P = []\nsingle_version_override(module_name = \"m\", patches = _P)\n",
        "_P = \"//patches/m:a.patch\"\nsingle_version_override(module_name = \"m\", patches = _P)\n",
        "_P = [\"//patches/m:a.patch\"]\nsingle_version_override(module_name = \"m\", patches = _P + OTHER)\n",
        "_P = [_P]\nsingle_version_override(module_name = \"m\", patches = _P)\n",
    ] {
        let module = parse(source);
        let call = module.single_version_override("m").expect("found");
        assert!(call.str_list("patches").is_empty(), "{source}");
    }
}

#[test]
fn local_rules_dx_reads_back_as_the_checkout_path() {
    for checkout in [
        "/src/rules_dx",
        "C:\\src\\rules_dx",
        "/a\"b\\c",
        "/src/e\u{301}x",
    ] {
        let module = parse(&local_rules_dx(Path::new(checkout)));
        let paths: Vec<_> = module
            .calls_named("local_path_override")
            .map(|call| (call.str("module_name"), call.str("path")))
            .collect();
        assert_eq!(paths, [(Some("rules_dx"), Some(checkout))]);
    }
}
