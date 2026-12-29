"""Analysis tests on the crates that dx builds."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_common")

visibility(["//cli/cli", "//cli/os_sys", "//cli/process", "//cli/process_core"])

def _crate_srcs(target):
    if rust_common.test_crate_info in target:
        crate = target[rust_common.test_crate_info].crate
    else:
        crate = target[rust_common.crate_info]
    return crate.name, [src.short_path for src in crate.srcs.to_list()]

def _test_srcs_split_impl(ctx):
    env = analysistest.begin(ctx)
    test_name, test_srcs = _crate_srcs(analysistest.target_under_test(env))
    lib_name, lib_srcs = _crate_srcs(ctx.attr.lib)
    asserts.equals(env, lib_name, test_name)
    asserts.false(env, ctx.attr.test_src in lib_srcs, "{} is in the library srcs".format(ctx.attr.test_src))
    asserts.true(env, ctx.attr.test_src in test_srcs, "{} is missing from the test srcs".format(ctx.attr.test_src))
    for src in lib_srcs:
        asserts.true(env, src in test_srcs, "{} is missing from the test srcs".format(src))
    return analysistest.end(env)

_test_srcs_split_test = analysistest.make(
    _test_srcs_split_impl,
    attrs = {
        "lib": attr.label(mandatory = True),
        "test_src": attr.string(mandatory = True),
    },
)

def rust_test_srcs_split_tests(name, lib, test, test_src, size = "small"):
    """Asserts a test_srcs-only file builds only into the unit test."""
    _test_srcs_split_test(
        name = name,
        size = size,
        target_under_test = test,
        lib = lib,
        test_src = test_src,
    )

def _msvc_opt_pdb_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    pdbs = [f.basename for f in target[OutputGroupInfo].pdb_file.to_list()]
    asserts.equals(env, [ctx.attr.expected], pdbs)
    return analysistest.end(env)

_msvc_opt_pdb_test = analysistest.make(
    _msvc_opt_pdb_impl,
    attrs = {"expected": attr.string()},
    config_settings = {"//command_line_option:compilation_mode": "opt"},
)

def rust_msvc_opt_pdb_tests(name, target, expected):
    """Asserts an MSVC opt rust_binary declares exactly its own PDB."""
    _msvc_opt_pdb_test(
        name = name,
        size = "small",
        expected = expected,
        # Why: only the MSVC linker writes PDB files.
        target_compatible_with = ["@platforms//os:windows"],
        target_under_test = target,
    )
