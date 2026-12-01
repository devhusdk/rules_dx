use super::*;
use dx_test_scratch::{scratch, write};
use dx_user_patches::Patch;

const CONSUMER: &str =
    "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

const FOO: Module = Module {
    name: "foo",
    version: "2.0.0",
    patch_strip: 1,
    opt_in: false,
    patches: &[Patch {
        file: "fix.patch",
        text: "Upstream: o/foo#1\n--- a/x\n+++ b/x\n",
    }],
};

const BAR: Module = Module {
    name: "bar",
    version: "1.0.0",
    patch_strip: 1,
    opt_in: true,
    patches: &[Patch {
        file: "bar.patch",
        text: "Upstream: o/bar#2\n",
    }],
};

const GO: Module = Module {
    name: "rules_go",
    version: "0.65.0",
    patch_strip: 1,
    opt_in: false,
    patches: &[Patch {
        file: "root_sdk_toolchains.patch",
        text: "Upstream: bazel-contrib/rules_go#4810\n",
    }],
};

const INCLUDE: &str = "third_party/rules_dx/rules_dx.MODULE.bazel";

const INCLUDING: &str = "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

const FOO_INCLUDE: &str = "# Managed by dx generate: the patches rules_dx gives its users, pinned to the versions it tests.\n\nsingle_version_override(\n    module_name = \"foo\",\n    patch_strip = 1,\n    patches = [\"//third_party/rules_dx:foo.fix.patch\"],\n    version = \"2.0.0\",\n)\n";

fn plan_for(module: &str, modules: &[Module]) -> (dx_test_scratch::TempDir, UserPatches) {
    let dir = scratch("user_patches").unwrap();
    write(dir.path(), MODULE_FILE, module).unwrap();
    let plan = plan_with(dir.path(), modules).expect("plan");
    (dir, plan)
}

fn apply(root: &Path, plan: &UserPatches) {
    for edit in &plan.edits {
        write(root, &edit.path, &edit.new).unwrap();
    }
    for path in &plan.removals {
        std::fs::remove_file(root.join(path)).unwrap();
    }
}

fn edited<'a>(plan: &'a UserPatches, path: &str) -> &'a str {
    &plan
        .edits
        .iter()
        .find(|edit| edit.path == path)
        .unwrap_or_else(|| panic!("no edit of {path}: {plan:?}"))
        .new
}

fn module_text(plan: &UserPatches) -> &str {
    edited(plan, MODULE_FILE)
}

fn paths(plan: &UserPatches) -> Vec<&str> {
    plan.edits.iter().map(|edit| edit.path.as_str()).collect()
}

#[test]
fn writes_the_include_and_the_patches_once() {
    let (dir, plan) = plan_for(CONSUMER, &[FOO]);
    assert_eq!(
        paths(&plan),
        [
            "third_party/rules_dx/.gitattributes",
            "third_party/rules_dx/BUILD.bazel",
            "third_party/rules_dx/foo.fix.patch",
            INCLUDE,
            MODULE_FILE
        ]
    );
    assert_eq!(module_text(&plan), INCLUDING);
    assert_eq!(edited(&plan, INCLUDE), FOO_INCLUDE);
    assert_eq!(plan.edits[0].new, "* -text\n");
    assert_eq!(
        plan.edits[1].new,
        "# Managed by dx generate; it rewrites this directory.\n\nexports_files([\"foo.fix.patch\"])\n"
    );
    assert_eq!(plan.edits[2].new, FOO.patches[0].text);
    apply(dir.path(), &plan);
    assert_eq!(
        plan_with(dir.path(), &[FOO]).expect("plan"),
        UserPatches::default()
    );
}

#[test]
fn points_the_labels_of_the_rules_dx_repository_at_the_dependency() {
    const ROOTED: Module = Module {
        name: "foo",
        version: "2.0.0",
        patch_strip: 1,
        opt_in: false,
        patches: &[Patch {
            file: "rooted.patch",
            text: "+ [\"@@//config:toolchains_gate\", Label(\"@@//patches/ring:a.patch\"), \"@@//\"]\n",
        }],
    };
    let (_dir, plan) = plan_for(CONSUMER, &[ROOTED]);
    assert_eq!(
        edited(&plan, "third_party/rules_dx/foo.rooted.patch"),
        "+ [\"@@rules_dx+//config:toolchains_gate\", Label(\"@@rules_dx+//patches/ring:a.patch\"), \"@@//\"]\n"
    );
}

#[test]
fn keeps_the_include_out_of_the_users_own_calls() {
    let module = format!("{INCLUDING}bazel_dep(name = \"foo\", version = \"2.0.0\")\n");
    let dir = scratch("user_patches_include").unwrap();
    write(dir.path(), MODULE_FILE, &module).unwrap();
    write(dir.path(), INCLUDE, FOO_INCLUDE).unwrap();
    let plan = plan_with(dir.path(), &[FOO]).expect("plan");
    assert!(plan.notes.is_empty(), "{plan:?}");
    assert_eq!(
        paths(&plan),
        [
            "third_party/rules_dx/.gitattributes",
            "third_party/rules_dx/BUILD.bazel",
            "third_party/rules_dx/foo.fix.patch",
        ]
    );
}

#[test]
fn removes_files_it_did_not_write() {
    let dir = scratch("user_patches_stale").unwrap();
    write(dir.path(), MODULE_FILE, CONSUMER).unwrap();
    write(dir.path(), "third_party/rules_dx/old.patch", "x\n").unwrap();
    let plan = plan_with(dir.path(), &[FOO]).expect("plan");
    assert_eq!(plan.removals, ["third_party/rules_dx/old.patch"]);
}

#[test]
fn plans_nothing_outside_a_consumer() {
    let (_dir, plan) = plan_for("module(name = \"rules_dx\")\n", &[FOO]);
    assert_eq!(plan, UserPatches::default());
    let (_dir, plan) = plan_for("module(name = \"app\")\n", &[FOO]);
    assert_eq!(plan, UserPatches::default());
}

#[test]
fn skips_an_opt_in_module_the_consumer_does_not_depend_on() {
    let (_dir, plan) = plan_for(CONSUMER, &[BAR]);
    assert_eq!(plan, UserPatches::default());
    let module = format!("{CONSUMER}bazel_dep(name = \"bar\", version = \"1.0.0\")\n");
    let (_dir, plan) = plan_for(&module, &[BAR]);
    assert!(edited(&plan, INCLUDE).contains("module_name = \"bar\""));
}

#[test]
fn adds_its_patches_to_an_override_at_the_same_version() {
    let module = format!(
        "{CONSUMER}single_version_override(\n    module_name = \"foo\",\n    patch_strip = 1,\n    patches = [\"//third_party:mine.patch\"],\n    version = \"2.0.0\",\n)\n"
    );
    let (dir, plan) = plan_for(&module, &[FOO]);
    let want = format!(
        "{CONSUMER}single_version_override(\n    module_name = \"foo\",\n    patch_strip = 1,\n    patches = [\n        \"//third_party:mine.patch\",\n        \"//third_party/rules_dx:foo.fix.patch\",\n    ],\n    version = \"2.0.0\",\n)\n"
    );
    assert_eq!(module_text(&plan), want);
    assert!(!paths(&plan).contains(&INCLUDE), "{plan:?}");
    apply(dir.path(), &plan);
    assert_eq!(
        plan_with(dir.path(), &[FOO]).expect("plan"),
        UserPatches::default()
    );
}

#[test]
fn leaves_an_override_at_another_version_and_warns() {
    let module = format!(
        "{CONSUMER}single_version_override(\n    module_name = \"foo\",\n    version = \"3.0.0\",\n)\n"
    );
    let (_dir, plan) = plan_for(&module, &[FOO]);
    assert!(plan.edits.is_empty(), "{plan:?}");
    assert_eq!(
        plan.notes,
        [
            "warning: MODULE.bazel pins foo to another version than 2.0.0, so the rules_dx patches for foo do not apply"
        ]
    );
}

#[test]
fn warns_when_the_consumer_asks_for_a_newer_version() {
    let module = format!("{CONSUMER}bazel_dep(name = \"foo\", version = \"2.1.0\")\n");
    let (_dir, plan) = plan_for(&module, &[FOO]);
    assert!(plan.edits.is_empty(), "{plan:?}");
    assert_eq!(plan.notes.len(), 1, "{:?}", plan.notes);
}

#[test]
fn drops_the_include_patches_and_merged_labels_when_the_fix_ships() {
    let mine = "single_version_override(\n    module_name = \"foo\",\n    patch_strip = 1,\n    patches = [\"//third_party:mine.patch\"],\n    version = \"2.0.0\",\n)\n";
    let (dir, plan) = plan_for(&format!("{CONSUMER}{mine}"), &[FOO, GO]);
    apply(dir.path(), &plan);
    assert!(module_text(&plan).contains("include(\""));
    let plan = plan_with(dir.path(), &[]).expect("plan");
    assert_eq!(
        plan.removals,
        [
            "third_party/rules_dx/.gitattributes",
            "third_party/rules_dx/BUILD.bazel",
            "third_party/rules_dx/foo.fix.patch",
            INCLUDE,
            "third_party/rules_dx/rules_go.root_sdk_toolchains.patch",
        ]
    );
    assert_eq!(module_text(&plan), format!("{CONSUMER}{mine}"));
}

#[test]
fn gives_a_go_consumer_a_root_sdk_that_shadows_the_others() {
    let (_dir, plan) = plan_for(CONSUMER, &[GO]);
    let text = edited(&plan, INCLUDE);
    assert!(
        text.contains(
            "bazel_dep(name = \"rules_go\", version = \"0.65.0\", dev_dependency = True)\n"
        )
    );
    assert!(text.contains(
        "dx_go_sdk = use_extension(\"@rules_go//go:extensions.bzl\", \"go_sdk\", dev_dependency = True)\n"
    ));
    assert!(text.contains("dx_go_sdk.download(\n"));
    assert!(text.contains(&format!("    version = \"{GO_SDK_VERSION}\",\n")));
    assert!(text.contains("dx_go_sdk.ignore_shadowed_dependency_sdks()\n"));
}

#[test]
fn keeps_a_go_sdk_the_consumer_downloads() {
    let module = format!(
        "{CONSUMER}bazel_dep(name = \"rules_go\", version = \"0.65.0\")\ngo_sdk = use_extension(\"@rules_go//go:extensions.bzl\", \"go_sdk\")\ngo_sdk.download(version = \"1.26.0\")\n"
    );
    let (_dir, plan) = plan_for(&module, &[GO]);
    let text = edited(&plan, INCLUDE);
    assert!(!text.contains("dx_go_sdk.download("), "{text}");
    assert!(!text.contains("bazel_dep(name = \"rules_go\", version = \"0.65.0\", dev"));
    assert!(text.contains("dx_go_sdk.ignore_shadowed_dependency_sdks()\n"));
}

#[test]
fn without_include_drops_only_the_include_line() {
    assert_eq!(without_include(INCLUDING), CONSUMER);
    assert_eq!(without_include(CONSUMER), CONSUMER);
}

const PIN_INCLUDE: &str = "# Managed by dx generate: the patches rules_dx gives its users, pinned to the versions it tests.\n\nsingle_version_override(\n    module_name = \"deep\",\n    version = \"3.1.0\",\n)\n";

fn pinned_for(module: &str, lock: Option<&str>) -> (dx_test_scratch::TempDir, UserPatches) {
    let dir = scratch("user_patches_pins").unwrap();
    write(dir.path(), MODULE_FILE, module).unwrap();
    if let Some(lock) = lock {
        write(dir.path(), "MODULE.bazel.lock", lock).unwrap();
    }
    let plan = plan_pinned(dir.path(), &[], &[("deep", "3.1.0")]).expect("plan");
    (dir, plan)
}

fn lock_of(version: &str) -> String {
    format!(
        "{{\"registryFileHashes\": {{\"https://bcr.bazel.build/modules/deep/{version}/MODULE.bazel\": \"h\"}}}}"
    )
}

#[test]
fn pins_a_deep_module_to_the_tested_version() {
    let (dir, plan) = pinned_for(CONSUMER, None);
    assert_eq!(paths(&plan), [INCLUDE, MODULE_FILE]);
    assert_eq!(edited(&plan, INCLUDE), PIN_INCLUDE);
    assert_eq!(module_text(&plan), INCLUDING);
    apply(dir.path(), &plan);
    let again = plan_pinned(dir.path(), &[], &[("deep", "3.1.0")]).expect("plan");
    assert_eq!(again, UserPatches::default());
}

#[test]
fn a_lock_ahead_of_the_pin_raises_it_and_one_behind_leaves_it() {
    let (_dir, plan) = pinned_for(CONSUMER, Some(&lock_of("3.2.0")));
    assert!(
        edited(&plan, INCLUDE).contains("version = \"3.2.0\""),
        "{plan:?}"
    );
    let (_dir, plan) = pinned_for(CONSUMER, Some(&lock_of("3.0.0")));
    assert_eq!(edited(&plan, INCLUDE), PIN_INCLUDE);
}

#[test]
fn leaves_alone_a_module_the_user_overrides_or_asks_higher() {
    for extra in [
        "single_version_override(module_name = \"deep\", version = \"3.0.0\")\n",
        "archive_override(module_name = \"deep\", urls = [\"u\"])\n",
        "bazel_dep(name = \"deep\", version = \"3.5.0\")\n",
    ] {
        let (_dir, plan) = pinned_for(&format!("{CONSUMER}{extra}"), None);
        assert!(
            plan.edits.is_empty() && plan.notes.is_empty(),
            "{extra}: {plan:?}"
        );
    }
}

#[test]
fn pins_beside_the_patches_and_not_a_patched_module() {
    let dir = scratch("user_patches_pins_patched").unwrap();
    write(dir.path(), MODULE_FILE, CONSUMER).unwrap();
    let pins = [("deep", "3.1.0"), ("foo", "1.0.0")];
    let plan = plan_pinned(dir.path(), &[FOO], &pins).expect("plan");
    let include = edited(&plan, INCLUDE);
    assert!(
        include.contains("module_name = \"foo\",\n    patch_strip = 1"),
        "{include}"
    );
    assert!(include.contains("module_name = \"deep\""), "{include}");
    assert!(!include.contains("version = \"1.0.0\""), "{include}");
}
