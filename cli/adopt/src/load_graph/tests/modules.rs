use super::support::{compared, extension, global, impact, packages};
use crate::load_graph::impact::bzl_impact;
use crate::load_graph::module_inputs::{ModuleInput, module_inputs};
use crate::lock_hubs::{lock_of, manifest_of};
use dx_error::ErrorKind;
use dx_test_scratch::write;
use std::path::Path;

#[test]
fn extension_files_fail_on_parse_errors() {
    let scratch = dx_test_scratch::tempdir("dx-ext-error-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\n",
    )
    .unwrap();
    write(root, "tools/ext.bzl", "load(\":a.bzl\"\n").unwrap();
    let changed = ["tools/a.bzl".to_owned()];
    let error = bzl_impact(root, &changed, &[]).expect_err("parse error");
    assert!(error.message().starts_with("tools/ext.bzl: "), "{error}");
    write(root, "MODULE.bazel", "module(name = \n").unwrap();
    let module_error = bzl_impact(root, &changed, &[]).expect_err("module parse error");
    assert!(
        module_error.message().starts_with("MODULE.bazel: "),
        "{module_error}"
    );
}

#[test]
fn extension_files_follow_the_loads_their_symbol_reads() {
    let scratch = dx_test_scratch::tempdir("dx-ext-helper-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\", repo_name = \"own\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\ny = use_extension(\"//tools:ext.bzl\", \"y\")\n",
    ).unwrap();
    write(
        root,
        "tools/ext.bzl",
        "load(\":helper.bzl\", \"h\")\nload(\"@demo//lib:shared.bzl\", \"s\")\nload(\"@own//lib:own.bzl\", \"o\")\nload(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_archive\")\nload(\"//lib:only_y.bzl\", \"Y\")\n\ndef _x_impl(ctx):\n    http_archive(name = h + s)\n\nx = module_extension(implementation = _x_impl, doc = o)\n\ny = module_extension(implementation = lambda ctx: Y)\n",
    ).unwrap();
    write(
        root,
        "tools/helper.bzl",
        "load(\"//lib:deep.bzl\", \"d\")\nload(\"//lib:unused.bzl\", \"u\")\n\nh = d\n",
    )
    .unwrap();
    write(root, "lib/shared.bzl", "S = 1\n").unwrap();
    write(root, "lib/own.bzl", "O = 1\n").unwrap();
    write(root, "lib/deep.bzl", "D = 1\n").unwrap();
    write(root, "lib/unused.bzl", "U = 1\n").unwrap();
    write(root, "lib/only_y.bzl", "Y = 1\n").unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"//lib:shared.bzl\", \"s\")\n",
    )
    .unwrap();
    assert_eq!(
        impact(
            root,
            &[
                "lib/deep.bzl",
                "lib/only_y.bzl",
                "lib/own.bzl",
                "lib/shared.bzl",
                "lib/unused.bzl",
                "tools/ext.bzl",
                "tools/helper.bzl"
            ],
            &[]
        ),
        [
            extension("lib/deep.bzl", &["x"], &[]),
            extension("lib/only_y.bzl", &["y"], &[]),
            extension("lib/own.bzl", &["x"], &[]),
            extension("lib/shared.bzl", &["x"], &["//app:all"]),
            packages("lib/unused.bzl", &[]),
            extension("tools/ext.bzl", &["x", "y"], &[]),
            extension("tools/helper.bzl", &["x"], &[]),
        ]
    );
}

#[test]
fn extension_files_name_direct_extensions_and_repo_rules() {
    let scratch = dx_test_scratch::tempdir("dx-ext-direct-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nx = use_extension(\"//tools/ext:x.bzl\", \"x\")\nr = use_repo_rule(repo_rule_bzl_file = \"@@//tools:repo.bzl\", repo_rule_name = \"r\")\ny = use_extension(\":root.bzl\", \"y\")\n",
    ).unwrap();
    write(root, "tools/ext/x.bzl", "X = 1\n").unwrap();
    write(root, "tools/repo.bzl", "R = 1\n").unwrap();
    write(root, "root.bzl", "Y = 1\n").unwrap();
    write(root, "other.bzl", "O = 1\n").unwrap();
    assert_eq!(
        impact(
            root,
            &["other.bzl", "root.bzl", "tools/ext/x.bzl", "tools/repo.bzl"],
            &[]
        ),
        [
            packages("other.bzl", &[]),
            extension("root.bzl", &["y"], &[]),
            extension("tools/ext/x.bzl", &["x"], &[]),
            extension("tools/repo.bzl", &["r"], &[]),
        ]
    );
}

#[test]
fn extension_files_read_included_module_files() {
    let scratch = dx_test_scratch::tempdir("dx-ext-include-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\ninclude(\"//deps:go.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        root,
        "deps/go.MODULE.bazel",
        "go = use_extension(\"//deps:go.bzl\", \"go\")\n",
    )
    .unwrap();
    write(root, "deps/go.bzl", "G = 1\n").unwrap();
    assert_eq!(
        impact(root, &["deps/go.bzl"], &[]),
        [extension("deps/go.bzl", &["go"], &[])]
    );
}

#[test]
fn extension_files_skip_external_extensions_and_missing_module() {
    let scratch = dx_test_scratch::tempdir("dx-ext-external-");
    let root = scratch.path();
    write(root, "rust/extensions.bzl", "R = 1\n").unwrap();
    assert_eq!(
        impact(root, &["rust/extensions.bzl"], &[]),
        [packages("rust/extensions.bzl", &[])]
    );
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nrust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\n",
    ).unwrap();
    assert_eq!(
        impact(root, &["rust/extensions.bzl"], &[]),
        [packages("rust/extensions.bzl", &[])]
    );
}

#[test]
fn extension_files_widen_when_their_repos_reach_everything() {
    let scratch = dx_test_scratch::tempdir("dx-ext-global-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\n\
tc = use_extension(\"//e:tc.bzl\", \"tc\")\nuse_repo(tc, \"tc_repo\")\nregister_toolchains(\"@tc_repo//:all\")\n\
src = use_extension(\"//e:src.bzl\", \"src\")\nuse_repo(src, src_repo = \"real\")\n\
sink = use_extension(\"//e:sink.bzl\", \"sink\")\nsink.pin(lock = \"@src_repo//:lock\")\n\
iso = use_extension(\"//e:iso.bzl\", \"iso\", isolate = True)\n\
dyn = use_extension(\"//e:dyn.bzl\", \"dyn\")\nuse_repo(dyn, NAMES)\n\
rc = use_extension(\"//e:rc.bzl\", \"rc\")\nuse_repo(rc, \"rc_repo\")\n\
plain = use_extension(\"//e:plain.bzl\", \"plain\")\nuse_repo(plain, \"plain_repo\")\n\
dep = use_extension(\"//e:dep.bzl\", \"dep\")\nuse_repo(dep, \"dep_repo\")\n",
    )
    .unwrap();
    for name in ["tc", "src", "iso", "dyn", "rc", "plain", "dep"] {
        write(root, &format!("e/{name}.bzl"), "X = 1\n").unwrap();
    }
    write(root, "e/sink.bzl", "load(\"@dep_repo//:x.bzl\", \"x\")\n").unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"@plain_repo//:defs.bzl\", \"p\")\n",
    )
    .unwrap();
    write(root, ".bazelrc", "build --@rc_repo//:flag=1\n").unwrap();
    let changed = ["dep", "dyn", "iso", "plain", "rc", "sink", "src", "tc"]
        .map(|name| format!("e/{name}.bzl"));
    let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
    assert_eq!(
        impact(root, &changed, &[]),
        [
            global("e/dep.bzl", "module extension input"),
            global("e/dyn.bzl", "module extension input"),
            global("e/iso.bzl", "module extension input"),
            extension("e/plain.bzl", &["plain"], &["//app:all"]),
            global("e/rc.bzl", "module extension input"),
            extension("e/sink.bzl", &["sink"], &[]),
            global("e/src.bzl", "module extension input"),
            global("e/tc.bzl", "module extension input"),
        ]
    );
    assert_eq!(
        compared(root, &changed),
        [
            packages("e/dep.bzl", &[]),
            packages("e/dyn.bzl", &[]),
            packages("e/iso.bzl", &[]),
            extension("e/plain.bzl", &["plain"], &["//app:all"]),
            packages("e/rc.bzl", &[]),
            extension("e/sink.bzl", &["sink"], &[]),
            packages("e/src.bzl", &[]),
            packages("e/tc.bzl", &[]),
        ]
    );
    write(root, ".bazelrc", "build --@@+plain+plain_repo//:flag=1\n").unwrap();
    assert_eq!(
        impact(root, &["e/plain.bzl"], &[]),
        [global("e/plain.bzl", "module extension input")]
    );
}

fn input_paths(root: &Path) -> (Vec<String>, bool) {
    let inputs = module_inputs(root).expect("module inputs");
    let mut paths: Vec<String> = inputs.files.into_iter().map(|file| file.path).collect();
    paths.sort();
    (paths, inputs.complete)
}

#[test]
fn module_inputs_are_incomplete_for_computed_values_or_missing_module() {
    let scratch = dx_test_scratch::tempdir("dx-module-inputs-computed-");
    let root = scratch.path();
    assert_eq!(input_paths(root), (Vec::new(), false));
    let split = format!(
        "npm.npm_translate_lock(pnpm_lock = \"//:\" + \"{}\")",
        lock_of("npm").expect("hub")
    );
    for tag in [
        "npm.npm_translate_lock(pnpm_lock = LOCK)",
        split.as_str(),
        "npm.npm_translate_lock(**KW)",
    ] {
        write(
            root,
            "MODULE.bazel",
            &format!(
                "module(name = \"demo\")\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n{tag}\n"
            ),
        ).unwrap();
        assert_eq!(input_paths(root), (Vec::new(), false), "{tag}");
    }
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nbazel_dep(name = \"x\", version = VERSION)\nother.tag(lock = \"//:x.lock\")\n",
    ).unwrap();
    assert_eq!(input_paths(root), (Vec::new(), true));
}

#[test]
fn module_inputs_collect_tag_repo_rule_override_and_include_labels() {
    let scratch = dx_test_scratch::tempdir("dx-module-inputs-");
    let root = scratch.path();
    let npm_lock = lock_of("npm").expect("hub");
    let npm_manifest = manifest_of("npm").expect("hub");
    let go_manifest = manifest_of("go").expect("hub");
    write(
        root,
        "MODULE.bazel",
        &[
            "module(name = \"demo\")\n",
            "bazel_dep(name = \"rules_go\", version = \"0.50.0\")\n",
            "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n",
            &format!("npm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:{npm_lock}\", data = [\"@demo//web:{npm_manifest}\", \"@other//:x.json\"], dev = True)\n"),
            "pip = use_extension(\"@rules_python//python/extensions:pip.bzl\", \"pip\")\n",
            "pip.parse(hub_name = \"pypi\", python_version = \"3.11\", requirements_by_platform = {\"//py:r.txt\": \"linux_*\"})\n",
            "archive = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_archive\")\n",
            "archive(name = \"zlib\", build_file = \"@@//third_party:zlib.BUILD\", urls = [\"https://example.com/z.tgz\"])\n",
            "archive_override(module_name = \"rules_go\", patches = [\"@//patches:go.patch\"])\n",
            "register_toolchains(\"//toolchains:all\")\n",
            "use_repo(npm, \"npm\")\n",
            "include(\"//deps:go.MODULE.bazel\")\n",
        ]
        .concat(),
    ).unwrap();
    write(
        root,
        "deps/go.MODULE.bazel",
        &format!(
            "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \":{go_manifest}\")\n"
        ),
    ).unwrap();
    let mut expected = vec![
        "deps/go.MODULE.bazel".to_owned(),
        format!("deps/{go_manifest}"),
        "patches/go.patch".to_owned(),
        npm_lock.to_owned(),
        "py/r.txt".to_owned(),
        "third_party/zlib.BUILD".to_owned(),
        format!("web/{npm_manifest}"),
    ];
    expected.sort();
    assert_eq!(input_paths(root), (expected, true));
    let inputs = module_inputs(root).expect("module inputs");
    let lock = inputs
        .files
        .iter()
        .find(|file| file.path == npm_lock)
        .expect("pnpm lock");
    assert_eq!(
        lock,
        &ModuleInput {
            path: npm_lock.to_owned(),
            extension: Some((
                "@aspect_rules_js//npm:extensions.bzl".to_owned(),
                "npm".to_owned()
            )),
            tag: "npm_translate_lock".to_owned(),
            hub: Some("npm".to_owned()),
        }
    );
    let requirements = inputs
        .files
        .iter()
        .find(|file| file.path == "py/r.txt")
        .expect("requirements");
    assert_eq!(requirements.hub.as_deref(), Some("pypi"));
    let build_file = inputs
        .files
        .iter()
        .find(|file| file.path == "third_party/zlib.BUILD")
        .expect("build file");
    assert_eq!(build_file.tag, "archive");
}

#[test]
fn module_inputs_fail_on_parse_errors_and_missing_includes() {
    let scratch = dx_test_scratch::tempdir("dx-module-inputs-error-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \n").unwrap();
    let error = module_inputs(root).expect_err("parse error");
    assert!(error.message().starts_with("MODULE.bazel: "), "{error}");
    write(
        root,
        "MODULE.bazel",
        "include(\"//deps:gone.MODULE.bazel\")\n",
    )
    .unwrap();
    let missing = module_inputs(root).expect_err("missing include");
    assert_eq!(
        missing.message(),
        "deps/gone.MODULE.bazel is included but missing"
    );
    assert_eq!(missing.kind(), ErrorKind::Failure);
}
