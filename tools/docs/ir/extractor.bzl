"""The targets of one docs extractor package."""

load("//cli/launcher:subcommand_binary.bzl", "subcommand_binary")
load("//core/quality:fixtures.bzl", "real_source_target")
load("//rust:defs.bzl", "rust_library", "rust_test")
load("//tools/testing:module_srcs.bzl", "module_srcs")
load("//tools/visibility:visibility.bzl", "VIS_TOOLS_PUBLIC")

visibility(["//tools/docs/..."])

_CRATE_ROOT = "src/lib.rs"

def docs_extractor(name, all_crate_deps = None, deps = [], test_deps = []):
    """Declares the extractor crate `name`, the binary that runs it (`name` without `dx_docs_`), their tests, and the package's corpus and module_srcs targets."""
    subcommand = name.removeprefix("dx_docs_")
    crate_deps = [Label("//tools/docs/ir/ir:documentation_ir")] + deps
    rust_library(
        name = name,
        srcs = native.glob(
            ["src/**/*.rs"],
            exclude = ["src/**/*_tests.rs"],
        ),
        crate_name = name,
        crate_root = _CRATE_ROOT,
        visibility = VIS_TOOLS_PUBLIC + ["//cli/cli:__pkg__"],
        deps = crate_deps + (all_crate_deps(normal = True) if all_crate_deps else []),
    )
    subcommand_binary(
        name = subcommand,
        entry = name + "::run_process",
        lib = ":" + name,
    )
    rust_test(
        name = name + "_test",
        size = "small",
        srcs = native.glob(["src/**/*.rs"]),
        compile_data = native.glob(
            ["testdata/**"],
            allow_empty = True,
        ),
        coverage_lib = ":" + name,
        crate_name = name,
        crate_root = _CRATE_ROOT,
        deps = crate_deps + test_deps + (all_crate_deps(
            normal = True,
            normal_dev = True,
        ) if all_crate_deps else []),
    )
    real_source_target(
        name = "corpus_starlark",
        starlark_srcs = ["BUILD.bazel"],
        tags = ["corpus"],
    )
    real_source_target(
        name = "corpus_toml",
        tags = ["corpus"],
        toml_srcs = ["Cargo.toml"],
    )
    module_srcs(name = "module_srcs")
