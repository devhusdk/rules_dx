"""The generation test every Gazelle language package declares."""

load("@gazelle//:def.bzl", "gazelle_generation_test")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:wrapper.bzl", "dx_symlink_default_info")

visibility(["//gazelle/..."])

def _gazelle_without_coverage_impl(ctx):
    return [dx_symlink_default_info(ctx, "gazelle_without_coverage")]

gazelle_without_coverage = rule(
    implementation = _gazelle_without_coverage_impl,
    doc = "Runs a Gazelle binary built without coverage: a Go program with coverage warns on stderr when no test collects it, and the generation tests compare stderr.",
    executable = True,
    attrs = {
        "upstream": attr.label(doc = "The Gazelle binary.", cfg = no_coverage_transition, executable = True, mandatory = True),
    },
)

def language_generation_test(name, size = "small", testdata_visibility = None):
    """Declares the generation_testdata filegroup and the test that runs the repository's Gazelle binary on it."""
    native.filegroup(
        name = "generation_testdata",
        srcs = native.glob(["testdata/**"]),
        visibility = testdata_visibility,
    )
    gazelle_generation_test(
        name = name,
        size = size,
        gazelle_binary = "//gazelle:gazelle_without_coverage",
        tags = ["no-coverage"],
        test_data = [":generation_testdata"],
    )

def _second_run_testdata_impl(ctx):
    golden = {src.dirname: True for src in ctx.files.srcs if src.basename == "BUILD.out"}
    package = ctx.label.package + "/"
    copies = []
    for src in ctx.files.srcs:
        if src.basename == "BUILD.in" and src.dirname in golden:
            continue
        names = ["BUILD.in", "BUILD.out"] if src.basename == "BUILD.out" else [src.basename]
        for name in names:
            path = src.short_path.removeprefix(package).removesuffix(src.basename) + name
            copy = ctx.actions.declare_file(ctx.label.name + "/" + path)
            ctx.actions.symlink(output = copy, target_file = src)
            copies.append(copy)
    return [DefaultInfo(files = depset(copies))]

_second_run_testdata = rule(
    implementation = _second_run_testdata_impl,
    doc = "Copies golden cases so that each starts from the BUILD files the first run leaves.",
    attrs = {"srcs": attr.label_list(allow_files = True, mandatory = True)},
)

def second_run_test(name, testdata, size = "small", env = {}):
    """Declares the test that a second Gazelle run changes nothing in any golden case of testdata."""
    _second_run_testdata(
        name = name + "_testdata",
        srcs = [testdata],
        testonly = True,
    )
    gazelle_generation_test(
        name = name,
        size = size,
        env = env,
        gazelle_binary = "//gazelle:gazelle_without_coverage",
        tags = ["no-coverage"],
        test_data = [":" + name + "_testdata"],
    )
