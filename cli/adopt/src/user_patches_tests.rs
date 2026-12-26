use super::*;
use dx_test_scratch::{tempdir, write};

fn applied(root: &Path, plan: &UserPatches) -> Vec<String> {
    let mut wrote = Vec::new();
    apply(root, plan, &mut wrote).expect("applied");
    wrote
}

const CONSUMER: &str =
    "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

const FOO: Module = Module {
    name: "foo",
    version: "2.0.0",
    patch_strip: 1,
    opt_in: false,
    patches: &[Patch {
        file: "fix.patch",
        runtimes: false,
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
        runtimes: false,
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
        runtimes: false,
        text: "Upstream: bazel-contrib/rules_go#4810\n",
    }],
};

const LLVM: Module = Module {
    name: "llvm",
    version: "0.8.27",
    patch_strip: 1,
    opt_in: false,
    patches: &[
        Patch {
            file: "first.patch",
            runtimes: true,
            text: "Upstream: o/llvm#1\n",
        },
        Patch {
            file: "prebuilt_runtimes.patch",
            runtimes: true,
            text: "Upstream: o/llvm#2\n",
        },
        Patch {
            file: "tools.patch",
            runtimes: false,
            text: "Upstream: o/llvm#3\n",
        },
    ],
};

const INCLUDE: &str = "third_party/rules_dx/rules_dx.MODULE.bazel";

const INCLUDING: &str = "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

const FOO_INCLUDE: &str = "# Managed by dx generate: the patches rules_dx gives its users, pinned to the versions it tests.\n\nsingle_version_override(\n    module_name = \"foo\",\n    patch_strip = 1,\n    patches = [\"//third_party/rules_dx:foo.fix.patch\"],\n    version = \"2.0.0\",\n)\n";

const DEV_ONLY: [&str; 2] = ["avro-cpp", "gcc_toolchain"];

fn plan_for(module: &str, modules: &[Module]) -> (dx_test_scratch::TempDir, UserPatches) {
    let dir = tempdir("user_patches");
    write(dir.path(), MODULE_FILE, module).unwrap();
    let plan = plan_with(dir.path(), modules).expect("plan");
    (dir, plan)
}

fn edited<'src>(plan: &'src UserPatches, path: &str) -> &'src str {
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

fn included(plan: &UserPatches) -> ModuleFile {
    ModuleFile::parse(edited(plan, INCLUDE)).expect("the include parses")
}

fn call_names(file: &ModuleFile) -> Vec<&str> {
    file.calls().iter().map(|call| call.name.as_str()).collect()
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
    assert_eq!(plan.edits[0].new, "* -text linguist-generated=true\n");
    assert_eq!(
        plan.edits[1].new,
        "# Managed by dx generate; it rewrites this directory.\n# gazelle:ignore\n\nexports_files([\"foo.fix.patch\"])\n"
    );
    assert_eq!(plan.edits[2].new, FOO.patches[0].text);
    assert_eq!(applied(dir.path(), &plan), paths(&plan));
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
            runtimes: false,
            text: "+ [\"@@//config:toolchains_gate\", Label(\"@@//patches/ring:a.patch\"), \"@@//\"]\n+    actual = \"@@//rust/toolchain:cargo\",\n",
        }],
    };
    let (_dir, plan) = plan_for(CONSUMER, &[ROOTED]);
    assert_eq!(
        edited(&plan, "third_party/rules_dx/foo.rooted.patch"),
        "+ [\"@@rules_dx+//config:toolchains_gate\", Label(\"@@rules_dx+//patches/ring:a.patch\"), \"@@//\"]\n+    actual = \"@@rules_dx+//rust/toolchain:cargo\",\n"
    );
}

#[test]
fn rewrites_only_the_lines_a_patch_adds() {
    let text = "--- a/@@//x.bzl\n+++ b/@@//x.bzl\n@@ -1,2 +1,2 @@\n load(\"@@//a:b.bzl\", \"c\")\n-    actual = \"@@//old:x\",\n+    actual = \"@@//new:x\",\n";
    assert_eq!(
        consumer_text(text),
        "--- a/@@//x.bzl\n+++ b/@@//x.bzl\n@@ -1,2 +1,2 @@\n load(\"@@//a:b.bzl\", \"c\")\n-    actual = \"@@//old:x\",\n+    actual = \"@@rules_dx+//new:x\",\n"
    );
}

#[test]
fn keeps_the_include_out_of_the_users_own_calls() {
    let module = format!("{INCLUDING}bazel_dep(name = \"foo\", version = \"2.0.0\")\n");
    let dir = tempdir("user_patches_include");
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
    let dir = tempdir("user_patches_stale");
    write(dir.path(), MODULE_FILE, CONSUMER).unwrap();
    write(dir.path(), "third_party/rules_dx/old.patch", "x\n").unwrap();
    let plan = plan_with(dir.path(), &[FOO]).expect("plan");
    assert_eq!(plan.removals, ["third_party/rules_dx/old.patch"]);
    let wrote = applied(dir.path(), &plan);
    assert_eq!(
        wrote.last().map(String::as_str),
        Some("removed:third_party/rules_dx/old.patch")
    );
    assert!(!dir.path().join("third_party/rules_dx/old.patch").exists());
    assert_eq!(
        plan_with(dir.path(), &[FOO]).expect("plan"),
        UserPatches::default()
    );
}

#[test]
fn a_managed_file_it_cannot_read_stops_the_plan() {
    for name in [".gitattributes", "BUILD.bazel", "foo.fix.patch"] {
        let dir = tempdir("user_patches_unreadable");
        write(dir.path(), MODULE_FILE, CONSUMER).unwrap();
        let path = format!("{DIR}/{name}");
        write(dir.path(), &path, "").unwrap();
        fs::write(dir.path().join(&path), b"caf\xe9\n").unwrap();
        let error = plan_with(dir.path(), &[FOO]).expect_err(name);
        assert!(error.to_string().contains(&path), "{error}");
    }
}

#[test]
fn plans_nothing_outside_a_consumer() {
    let (_dir, plan) = plan_for("module(name = \"rules_dx\")\n", &[FOO]);
    assert_eq!(plan, UserPatches::default());
    let (_dir_2, plan_2) = plan_for("module(name = \"app\")\n", &[FOO]);
    assert_eq!(plan_2, UserPatches::default());
}

#[test]
fn skips_an_opt_in_module_the_consumer_does_not_depend_on() {
    let (_dir, plan) = plan_for(CONSUMER, &[BAR]);
    assert_eq!(plan, UserPatches::default());
    let module = format!("{CONSUMER}bazel_dep(name = \"bar\", version = \"1.0.0\")\n");
    let (_dir_3, plan_3) = plan_for(&module, &[BAR]);
    assert_eq!(
        edited(&plan_3, INCLUDE),
        "# Managed by dx generate: the patches rules_dx gives its users, pinned to the versions it tests.\n\nsingle_version_override(\n    module_name = \"bar\",\n    patch_strip = 1,\n    patches = [\"//third_party/rules_dx:bar.bar.patch\"],\n    version = \"1.0.0\",\n)\n"
    );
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
    assert_eq!(applied(dir.path(), &plan), paths(&plan));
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
    assert_eq!(
        plan.notes,
        [
            "warning: MODULE.bazel asks for foo 2.1.0, and the patches are for 2.0.0, so the rules_dx patches for foo do not apply"
        ]
    );
}

#[test]
fn drops_the_include_patches_and_merged_labels_when_the_fix_ships() {
    let mine = "single_version_override(\n    module_name = \"foo\",\n    patch_strip = 1,\n    patches = [\"//third_party:mine.patch\"],\n    version = \"2.0.0\",\n)\n";
    let module = format!("{CONSUMER}\n{mine}");
    let (dir, plan) = plan_for(&module, &[FOO, GO]);
    assert_eq!(applied(dir.path(), &plan), paths(&plan));
    assert_eq!(
        module_text(&plan),
        format!(
            "{INCLUDING}\nsingle_version_override(\n    module_name = \"foo\",\n    patch_strip = 1,\n    patches = [\n        \"//third_party:mine.patch\",\n        \"//third_party/rules_dx:foo.fix.patch\",\n    ],\n    version = \"2.0.0\",\n)\n"
        )
    );
    let plan_4 = plan_with(dir.path(), &[]).expect("plan");
    assert_eq!(
        plan_4.removals,
        [
            "third_party/rules_dx/.gitattributes",
            "third_party/rules_dx/BUILD.bazel",
            "third_party/rules_dx/foo.fix.patch",
            INCLUDE,
            "third_party/rules_dx/rules_go.root_sdk_toolchains.patch",
        ]
    );
    let _wrote = applied(dir.path(), &plan_4);
    assert_eq!(
        fs::read_to_string(dir.path().join(MODULE_FILE)).expect("module"),
        module
    );
    assert_eq!(
        fs::read_dir(dir.path().join(DIR))
            .expect("directory")
            .count(),
        0
    );
    assert_eq!(
        plan_with(dir.path(), &[]).expect("plan"),
        UserPatches::default()
    );
}

#[test]
fn gives_a_go_consumer_a_root_sdk_that_shadows_the_others() {
    let (_dir, plan) = plan_for(CONSUMER, &[GO]);
    let include = included(&plan);
    assert_eq!(
        call_names(&include),
        [
            "single_version_override",
            "bazel_dep",
            "use_extension",
            "dx_go_sdk.download",
            "dx_go_sdk.ignore_shadowed_dependency_sdks",
        ]
    );
    let dep = include.bazel_dep("rules_go").expect("rules_go dep");
    let dev = Some(&Value::Ident("True".to_owned()));
    assert_eq!(
        (dep.str("version"), dep.arg("dev_dependency")),
        (Some("0.65.0"), dev)
    );
    let extension = &include.calls()[2];
    assert_eq!(
        (
            extension.binding.as_deref(),
            first_str(extension, 0, "extension_bzl_file"),
            first_str(extension, 1, "extension_name"),
            extension.arg("dev_dependency"),
        ),
        (
            Some("dx_go_sdk"),
            Some("@rules_go//go:extensions.bzl"),
            Some("go_sdk"),
            dev
        )
    );
    assert_eq!(include.calls()[3].str("version"), Some(GO_SDK_VERSION));
}

#[test]
fn keeps_a_go_sdk_the_consumer_downloads() {
    let module = format!(
        "{CONSUMER}bazel_dep(name = \"rules_go\", version = \"0.65.0\")\ngo_sdk = use_extension(\"@rules_go//go:extensions.bzl\", \"go_sdk\")\ngo_sdk.download(version = \"1.26.0\")\n"
    );
    let (_dir, plan) = plan_for(&module, &[GO]);
    assert_eq!(
        call_names(&included(&plan)),
        [
            "single_version_override",
            "use_extension",
            "dx_go_sdk.ignore_shadowed_dependency_sdks",
        ]
    );
}

#[test]
fn without_include_drops_only_the_include_line() {
    assert_eq!(without_include(INCLUDING), CONSUMER);
    assert_eq!(without_include(CONSUMER), CONSUMER);
}

#[test]
fn sets_the_include_apart_with_blank_lines() {
    let head = CONSUMER.trim_end();
    let include = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")";
    let dep = "bazel_dep(name = \"other\", version = \"1.0.0\")\n";
    for (module, want) in [
        (head.to_owned(), format!("{head}\n\n{include}")),
        (
            format!("{head}\n{dep}"),
            format!("{head}\n\n{include}\n\n{dep}"),
        ),
        (
            format!("{head}\n\n{dep}"),
            format!("{head}\n\n{include}\n\n{dep}"),
        ),
        (
            format!("{head}  # pinned\n{dep}"),
            format!("{head}  # pinned\n\n{include}\n\n{dep}"),
        ),
        (
            CONSUMER.replace('\n', "\r\n"),
            INCLUDING.replace('\n', "\r\n"),
        ),
    ] {
        let (_dir, plan) = plan_for(&module, &[FOO]);
        assert_eq!(module_text(&plan), want);
    }
    assert_eq!(
        without_include(&INCLUDING.replace('\n', "\r\n")),
        CONSUMER.replace('\n', "\r\n")
    );
}

#[test]
fn the_include_is_dev_only_when_the_rules_dx_dependency_is() {
    let dev = |text: &str| {
        text.replace(
            "version = \"1.0.0\")",
            "version = \"1.0.0\", dev_dependency = True)",
        )
    };
    let dev_include = |text: &str| {
        text.replace(
            "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")",
            "include(\n    \"//third_party/rules_dx:rules_dx.MODULE.bazel\",\n    dev_dependency = True,\n)",
        )
    };
    let rule_set = dev_include(&dev(INCLUDING));
    let rule_set_crlf = rule_set.replace('\n', "\r\n");
    for (module, want) in [
        (dev(CONSUMER).replace('\n', "\r\n"), rule_set_crlf.as_str()),
        (dev(INCLUDING).replace('\n', "\r\n"), rule_set_crlf.as_str()),
        (dev(CONSUMER), rule_set.as_str()),
        (dev(INCLUDING), rule_set.as_str()),
        (dev_include(INCLUDING), INCLUDING),
        (CONSUMER.to_owned(), INCLUDING),
    ] {
        let (dir, plan) = plan_for(&module, &[FOO]);
        assert_eq!(module_text(&plan), want);
        for edit in &plan.edits {
            write(dir.path(), &edit.path, &edit.new).unwrap();
        }
        assert_eq!(
            plan_with(dir.path(), &[FOO]).expect("plan"),
            UserPatches::default()
        );
        write(dir.path(), MODULE_FILE, want).unwrap();
        let dropped = plan_with(dir.path(), &[]).expect("plan");
        assert_eq!(module_text(&dropped), without_include(want));
        assert!(!module_text(&dropped).contains("include("), "{dropped:?}");
    }
}

fn shipped(name: &str) -> &'static Module {
    MODULES
        .iter()
        .find(|module| module.name == name)
        .unwrap_or_else(|| panic!("MODULES has no {name}"))
}

#[test]
fn a_consumer_without_cpp_gets_no_override_for_a_dev_only_module() {
    let (_dir, plan) = plan_for(CONSUMER, MODULES);
    let include = included(&plan);
    for name in DEV_ONLY {
        assert!(shipped(name).opt_in, "{name} must be opt-in");
        assert!(
            include.single_version_override(name).is_err(),
            "{name}: {plan:?}"
        );
    }
}

#[test]
fn a_bare_consumer_gets_the_llvm_patches() {
    let (_dir, plan) = plan_for(CONSUMER, MODULES);
    assert!(
        included(&plan).single_version_override("llvm").is_ok(),
        "{plan:?}"
    );
}

#[test]
fn a_consumer_on_gcc_toolchain_gets_its_patches() {
    let gcc = shipped("gcc_toolchain");
    let module = format!(
        "{CONSUMER}bazel_dep(name = \"gcc_toolchain\", version = \"{}\")\n",
        gcc.version
    );
    let (_dir, plan) = plan_for(&module, MODULES);
    assert!(
        included(&plan)
            .single_version_override("gcc_toolchain")
            .is_ok(),
        "{plan:?}"
    );
}

#[test]
fn every_shipped_patch_reaches_a_consumer_of_its_module() {
    let mut module = CONSUMER.to_owned();
    for Module { name, version, .. } in MODULES {
        writeln!(
            module,
            "bazel_dep(name = \"{name}\", version = \"{version}\")"
        )
        .unwrap();
    }
    let (_dir, plan) = plan_for(&module, MODULES);
    for patch in MODULES.iter().flat_map(|shipped| shipped.patches) {
        let given = consumer_text(patch.text);
        assert!(
            plan.edits.iter().any(|edit| edit.new == given),
            "{} is not planned",
            patch.file
        );
    }
}

#[test]
fn no_shipped_patch_is_marked_for_the_root_module() {
    for Patch { file, text, .. } in MODULES.iter().flat_map(|shipped| shipped.patches) {
        assert!(
            !text.lines().any(|line| line.starts_with("Scope:")),
            "{file} is only for rules_dx itself"
        );
    }
}

fn llvm_include(module: &str) -> ModuleFile {
    let (_dir, plan) = plan_for(module, &[LLVM]);
    ModuleFile::parse(edited(&plan, INCLUDE)).expect("parses")
}

fn runtimes_tags(include: &ModuleFile) -> Vec<&Call> {
    include
        .calls()
        .iter()
        .filter(|call| call.name.split_once('.').map(|(_, tag)| tag) == Some("prebuilt_runtimes"))
        .collect()
}

#[test]
fn keys_the_llvm_runtimes_on_the_patches_they_are_built_from() {
    let include = llvm_include(CONSUMER);
    let applied = include
        .single_version_override("llvm")
        .expect("override")
        .str_list("patches");
    assert_eq!(applied, labels(&LLVM));
    let tags = runtimes_tags(&include);
    let [tag] = tags.as_slice() else {
        panic!("want one prebuilt_runtimes tag: {tags:?}");
    };
    assert_eq!(
        tag.str_list("patches"),
        [
            "//third_party/rules_dx:llvm.first.patch",
            "//third_party/rules_dx:llvm.prebuilt_runtimes.patch",
        ]
    );
    assert_eq!(
        tag.str("index"),
        Some("@rules_dx//cli/prebuilt:prebuilt.json")
    );
    let extension = include
        .calls_named("use_extension")
        .find(|call| {
            tag.name.split_once('.').map(|(binding, _)| binding) == call.binding.as_deref()
        })
        .expect("the tag's extension");
    assert_eq!(
        first_str(extension, 0, "extension_bzl_file"),
        Some("@llvm//extensions:llvm.bzl")
    );
    assert!(
        include
            .calls_named("bazel_dep")
            .any(|call| call.str("name") == Some("llvm")),
        "the consumer cannot see @llvm without a bazel_dep"
    );
}

#[test]
fn names_the_llvm_and_rules_dx_repositories_the_consumer_chose() {
    let module = "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\nbazel_dep(name = \"llvm\", version = \"0.8.27\", repo_name = \"toolchains_llvm\")\n";
    let include = llvm_include(module);
    assert_eq!(
        runtimes_tags(&include)
            .first()
            .and_then(|tag| tag.str("index")),
        Some("@dx//cli/prebuilt:prebuilt.json")
    );
    assert!(include.calls_named("use_extension").any(|call| first_str(
        call,
        0,
        "extension_bzl_file"
    ) == Some(
        "@toolchains_llvm//extensions:llvm.bzl"
    )));
    assert!(include.calls_named("bazel_dep").next().is_none());
}

#[test]
fn keeps_a_prebuilt_runtimes_tag_the_consumer_has() {
    let module = format!(
        "{CONSUMER}bazel_dep(name = \"llvm\", version = \"0.8.27\")\nllvm = use_extension(\"@llvm//extensions:llvm.bzl\", \"llvm\")\nllvm.prebuilt_runtimes(index = \"//:index.json\", patches = [])\n"
    );
    let include = llvm_include(&module);
    let tags = runtimes_tags(&include);
    assert!(tags.is_empty(), "{tags:?}");
}

fn imports(include: &ModuleFile) -> Vec<Option<&str>> {
    include
        .calls_named("use_repo")
        .map(|call| first_str(call, 1, "repo_name"))
        .collect()
}

#[test]
fn imports_the_repository_the_llvm_extension_asks_the_root_module_for() {
    assert_eq!(imports(&llvm_include(CONSUMER)), [Some("llvm-project")]);
}

#[test]
fn leaves_the_llvm_import_to_a_consumer_that_uses_the_extension() {
    let module = format!(
        "{CONSUMER}bazel_dep(name = \"llvm\", version = \"0.8.27\")\nllvm = use_extension(\"@llvm//extensions:llvm.bzl\", \"llvm\")\nuse_repo(llvm, \"llvm-project\")\n"
    );
    let include = llvm_include(&module);
    assert_eq!(runtimes_tags(&include).len(), 1);
    assert_eq!(imports(&include), []);
}

#[test]
fn gives_no_runtimes_tag_for_an_override_the_consumer_writes() {
    let module = format!(
        "{CONSUMER}single_version_override(\n    module_name = \"llvm\",\n    version = \"0.8.27\",\n)\n"
    );
    let (_dir, plan) = plan_for(&module, &[LLVM]);
    assert!(!paths(&plan).contains(&INCLUDE), "{plan:?}");
    let module_file = ModuleFile::parse(module_text(&plan)).expect("parses");
    assert_eq!(
        module_file
            .single_version_override("llvm")
            .expect("override")
            .str_list("patches"),
        labels(&LLVM)
    );
}

#[test]
fn a_failed_removal_keeps_what_was_done_before_it() {
    let dir = tempdir("dx-user-patches-partial-");
    write(dir.path(), "old.patch", "old\n").unwrap();
    let plan = UserPatches {
        edits: vec![ModuleEdit {
            new: "new\n".to_owned(),
            old: String::new(),
            path: "new.patch".to_owned(),
        }],
        notes: Vec::new(),
        removals: ["old.patch", "gone.patch", "later.patch"]
            .map(str::to_owned)
            .to_vec(),
    };
    let mut wrote = Vec::new();
    let error = apply(dir.path(), &plan, &mut wrote).expect_err("gone.patch does not exist");
    assert!(
        matches!(&error, AdoptError::WriteFile { path, .. } if path == "gone.patch"),
        "{error:?}"
    );
    assert_eq!(wrote, ["new.patch", "removed:old.patch"]);
}

#[test]
fn a_failed_batch_reports_only_the_edits_it_wrote() {
    let dir = tempdir("user-patches-partial");
    let plan = UserPatches {
        edits: ["first.patch", "parent", "parent/child.patch"]
            .map(|path| ModuleEdit {
                new: "new\n".to_owned(),
                old: String::new(),
                path: path.to_owned(),
            })
            .to_vec(),
        notes: Vec::new(),
        removals: vec!["first.patch".to_owned()],
    };
    let mut wrote = Vec::new();
    let error = apply(dir.path(), &plan, &mut wrote).expect_err("parent becomes a directory");
    assert!(
        matches!(&error, AdoptError::WriteFile { path, .. } if path == "parent"),
        "{error:?}"
    );
    assert_eq!(wrote, ["first.patch"]);
    assert_eq!(
        fs::read_to_string(dir.path().join("first.patch")).expect("kept"),
        "new\n"
    );
}
