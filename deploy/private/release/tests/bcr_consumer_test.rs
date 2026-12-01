//! Runs `bcr_test_module`'s presubmit targets for this host as written, against this checkout.

use dx_nested as nested;
use dx_nested::compose::{rules_dx_override, write_user_patches};
use dx_release_tools::presubmit;
use dx_testing::{read_text, rules_dx_source, write_text};
use release_consumer::{
    RELEASE_PATCH_SKIP, built_dx_asset, copy_crate_patches, run_in, write_source_dx_rc,
};

#[test]
fn bcr_test_module_runs_its_presubmit_targets() {
    let source = rules_dx_source().unwrap_or_else(|error| panic!("{error}"));
    let presubmit = read_text(&source.join(".bcr/presubmit.yml"));
    let case = nested::case("quickstart_bcr");
    for name in [
        "BUILD.bazel",
        "MODULE.bazel",
        "hello_test.rs",
        "main_in_dep/BUILD.bazel",
        "main_in_dep/main.cc",
        "qt_hello/BUILD.bazel",
        "qt_hello/qt_hello.cc",
        "toolchain.bzl",
    ] {
        let text = read_text(&source.join("bcr_test_module").join(name));
        write_text(&case.root().join(name), &text);
    }
    write_text(
        &case.root().join(".bazelversion"),
        &read_text(&source.join(".bazelversion")),
    );
    copy_crate_patches(&source, &case);
    write_source_dx_rc(&case);
    let module_path = case.root().join("MODULE.bazel");
    let mut module = read_text(&module_path);
    module.push_str(&rules_dx_override(&source));
    module.push_str(&built_dx_asset("quickstart_bcr"));
    write_text(&module_path, &module);
    write_user_patches(case.root(), &RELEASE_PATCH_SKIP).unwrap_or_else(|error| panic!("{error}"));
    case.use_lock("release_bcr");

    let host = presubmit::host_platforms();
    let flags = presubmit::host_run_flags(&presubmit, host);
    for (verb, target) in presubmit::host_targets(&presubmit, host) {
        let mut args = vec![verb.as_str(), target.as_str()];
        if verb == "run" {
            args.extend(flags.iter().map(String::as_str));
        }
        let build_flags = presubmit::host_build_flags(&presubmit, host, &target);
        if verb == "build" {
            args.extend(build_flags.iter().map(String::as_str));
        }
        run_in("bcr_consumer_test", &case, &args, &target);
    }
}
