"""In-graph compiler fixtures: the starter sources built by one selected C++ toolchain."""

load("//cc:defs.bzl", "cc_binary", "cc_library", "cc_test")
load("//cc/private/toolchain:select.bzl", "cc_toolchain_test", "toolchain_transition")
load("//rust:defs.bzl", "rust_test")
load(":compile_log.bzl", "compile_failures_test")
load(":defs.bzl", "COMPILER_PRODUCERS")

visibility("private")

_STARTERS = "consumers/cc_fixture/"

def _renamed_impl(ctx):
    ctx.actions.symlink(output = ctx.outputs.out, target_file = ctx.file.src)
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

_renamed = rule(
    implementation = _renamed_impl,
    doc = "Gives one file another name.",
    attrs = {
        "out": attr.output(doc = "The new name.", mandatory = True),
        "src": attr.label(doc = "File to rename.", allow_single_file = True, mandatory = True),
    },
)

def _built_with_impl(ctx):
    files = depset(transitive = [src[DefaultInfo].files for src in ctx.attr.srcs])
    return [DefaultInfo(files = files, runfiles = ctx.runfiles(transitive_files = files))]

_built_with = rule(
    implementation = _built_with_impl,
    doc = "Exposes the outputs of targets built with the selected compiler for the target platform.",
    attrs = {
        "compiler": attr.string(doc = "Compiler flag value to build with.", mandatory = True),
        "srcs": attr.label_list(doc = "Targets to build.", cfg = toolchain_transition),
    },
)

def starter_sources(name, language, files):
    """Declares the starter library, binary and test of a language, and its two probe libraries."""
    for file in [files["lib"], files["hdr"], files["main"], files["test"]]:
        _renamed(
            name = "%s_%s" % (name, file.replace(".", "_")),
            testonly = True,
            src = "%s%s/%s.fixture" % (_STARTERS, language, file),
            out = "%s/%s" % (name, file),
        )
    cc_library(
        name = name + "_lib",
        testonly = True,
        srcs = ["%s/%s" % (name, files["lib"])],
        hdrs = ["%s/%s" % (name, files["hdr"])],
    )
    cc_binary(
        name = name + "_bin",
        testonly = True,
        srcs = ["%s/%s" % (name, files["main"])],
        deps = [name + "_lib"],
    )
    cc_test(
        name = name + "_test",
        srcs = ["%s/%s" % (name, files["test"])],
        deps = [name + "_lib"],
    )
    cc_library(
        name = name + "_accepted",
        testonly = True,
        srcs = ["consumers/cc_fixture/" + files["accepted"]],
    )

    cc_library(
        name = name + "_rejected",
        testonly = True,
        srcs = ["consumers/cc_fixture/" + files["rejected"]],
        tags = ["manual"],
    )

def compiler_fixture(name, sources, compiler, rejected, target_compatible_with, producer = None):
    """Declares the in-graph fixture of one compiler over one starter_sources."""
    cc_toolchain_test(
        name = name + "_starter_test",
        size = "small",
        compiler = compiler,
        target_compatible_with = target_compatible_with,
        test = sources + "_test",
    )
    _built_with(
        name = name + "_artifacts",
        testonly = True,
        srcs = [sources + "_accepted", sources + "_bin", sources + "_lib", sources + "_test"],
        compiler = compiler,
        target_compatible_with = target_compatible_with,
    )
    compile_failures_test(
        name = name + "_rejected_test",
        cases = {sources + "_rejected": ("CppCompile", rejected)},
        compiler = compiler,
        target_compatible_with = target_compatible_with,
    )
    rust_test(
        name = name + "_test",
        size = "small",
        srcs = ["//tools/testing/hermetic:compiler_fixture_test.rs"],
        crate_root = "//tools/testing/hermetic:compiler_fixture_test.rs",
        data = [name + "_artifacts"],
        env = {
            "DX_ARTIFACTS": "$(rootpaths %s_artifacts)" % name,
            "DX_PRODUCER": producer or COMPILER_PRODUCERS[compiler],
        },
        target_compatible_with = target_compatible_with,
        deps = [
            "//cli/binfmt:dx_binfmt",
            "//tools/testing:dx_testing",
        ],
    )
