#[cfg(test)]
mod tests {
    use std::fs;

    const CRAFTED: &str = r#"load("//:http_pkg_archive.bzl", "copy_symlink_targets")

def _impl(rctx):
    rctx.file("sysroot/include/real.h", "real")
    rctx.file("outside/keep")
    if rctx.attr.leads_out:
        rctx.symlink("outside", "sysroot/link")
    else:
        rctx.file("sysroot/link/keep")
    copy_symlink_targets(rctx, rctx.path("sysroot"), {"link/copy.h": "../include/real.h"}, [])
    rctx.file("BUILD.bazel", "exports_files(glob([\"**/*.h\"]))\n")

crafted = repository_rule(implementation = _impl, attrs = {"leads_out": attr.bool()})
"#;

    const MODULE: &str = r#"module(name = "containment")

bazel_dep(name = "bazel_lib")
local_path_override(
    module_name = "bazel_lib",
    path = "bazel_lib",
)

crafted = use_repo_rule("//:crafted.bzl", "crafted")

crafted(name = "inside")

crafted(
    name = "outside",
    leads_out = True,
)
"#;

    #[test]
    fn a_copy_through_a_link_out_of_the_sdk_is_refused() {
        let source = dx_testing::env_file_ending("DX_HTTP_PKG_ARCHIVE", "/http_pkg_archive.bzl");
        let rule = fs::read_to_string(&source)
            .unwrap_or_else(|error| panic!("{}: {error}", source.display()));
        let case = dx_nested_core::case("macos_sdk_containment");
        case.write("MODULE.bazel", MODULE);
        case.write("BUILD.bazel", "");
        case.write("http_pkg_archive.bzl", &rule);
        case.write("crafted.bzl", CRAFTED);
        case.write("bazel_lib/MODULE.bazel", "module(name = \"bazel_lib\")\n");
        case.write("bazel_lib/lib/BUILD.bazel", "");
        case.write("bazel_lib/lib/repo_utils.bzl", "repo_utils = struct()\n");
        let query = |repo: &str| {
            let target = format!("@{repo}//:sysroot/link/copy.h");
            case.bazel(&["query", "--color=no", "--curses=no", &target])
        };

        let inside = query("inside");
        assert!(inside.status.success(), "{}", inside.combined());

        let outside = query("outside");
        let output = outside.combined();
        assert!(!outside.status.success(), "{output}");
        assert!(output.contains("leads out of"), "{output}");
    }
}
