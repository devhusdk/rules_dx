"""The targets of one language's lock tool package."""

load("//cli/launcher:defs.bzl", "dx_subcommand")
load("//cli/launcher:subcommand_binary.bzl", "subcommand_binary")
load("//core/quality:fixtures.bzl", "real_source_target")
load("//rust:defs.bzl", "rust_library", "rust_test")
load("//tools/testing:module_srcs.bzl", "module_srcs")

visibility("//...")

_DEPS = [
    Label("//cli/families:dx_families"),
    Label("//cli/lock:dx_lock"),
]

_TEST_ROOT = "resolve_test.rs"

def lock_tool(name, all_crate_deps = None, deps = [], test_compatible_with = [], test_deps = [], test_files = {}, **kwargs):
    """Declares the crate `name` in src/resolve.rs, the binary and the launcher `lock` that run it as `dx <name>`, resolve_test, and the package's corpus and module_srcs targets. kwargs are more attributes of the crate; test_files maps the variables resolve_test reads to files."""
    lib = name + "_lib"
    rust_library(
        name = lib,
        srcs = native.glob(["src/**/*.rs"]),
        crate_name = name,
        crate_root = "src/resolve.rs",
        visibility = ["//cli/lock_tools:__pkg__"],
        deps = _DEPS + deps + (all_crate_deps(normal = True) if all_crate_deps else []),
        **kwargs
    )
    subcommand_binary(
        name = name,
        entry = name + "::run_process",
        lib = ":" + lib,
    )
    dx_subcommand(
        name = "lock",
        subcommand = name,
        visibility = ["//:__subpackages__"],
    )
    rust_test(
        name = "resolve_test",
        size = "small",
        srcs = [_TEST_ROOT],
        crate_name = "resolve_test",
        crate_root = _TEST_ROOT,
        data = test_files.values(),
        env = {variable: "$(rootpath {})".format(file) for variable, file in test_files.items()},
        tags = ["block-network"],
        target_compatible_with = test_compatible_with,
        deps = _DEPS + [
            ":" + lib,
            Label("//cli/lock:dx_lock_testing"),
        ] + test_deps + (all_crate_deps(
            normal = True,
            normal_dev = True,
        ) if all_crate_deps else []),
    )
    real_source_target(
        name = "corpus_starlark",
        starlark_srcs = ["BUILD.bazel"],
        tags = ["corpus"],
    )
    manifest = native.glob(["Cargo.toml"], allow_empty = True)
    if manifest:
        real_source_target(
            name = "corpus_toml",
            tags = ["corpus"],
            toml_srcs = manifest,
        )
    module_srcs(name = "module_srcs")
