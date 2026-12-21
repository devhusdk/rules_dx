"""Shows that prebuilt_reproducible_test fails on a recipe whose bytes depend on its output path and passes otherwise."""

load("//rust:defs.bzl", "rust_test")
load(":reproducible.bzl", "prebuilt_reproducible_test")

visibility("private")

def _toy_build_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, out.path if ctx.attr.path_dependent else "the same bytes everywhere\n")
    return [DefaultInfo(files = depset([out]))]

_toy_build = rule(
    implementation = _toy_build_impl,
    doc = "Writes one file: its own output path, or a fixed text.",
    attrs = {"path_dependent": attr.bool(doc = "Write the output path.")},
)

def _toy_recipe_impl(ctx):
    return [ctx.attr.build[DefaultInfo]]

_toy_recipe = rule(
    implementation = _toy_recipe_impl,
    doc = "Builds build in the exec configuration, as a prebuilt recipe does.",
    attrs = {"build": attr.label(mandatory = True, cfg = "exec")},
)

def prebuilt_reproducible_behaviour_test(name):
    """Declares a toy recipe that writes its output path and one that writes a fixed text, each with a manual prebuilt_reproducible_test, and the test name that runs both.

    Args:
        name: Name of the test.
    """
    env = {}
    data = []
    for toy, path_dependent in [("path_dependent", True), ("fixed", False)]:
        recipe = name + "_" + toy
        _toy_build(name = recipe + "_build", path_dependent = path_dependent, tags = ["manual"])
        _toy_recipe(name = recipe, build = ":" + recipe + "_build", tags = ["manual"])
        prebuilt_reproducible_test(name = recipe + "_test", recipe = ":" + recipe, tags = ["manual"])
        native.filegroup(
            name = recipe + "_files",
            testonly = True,
            srcs = [":" + recipe + "_test"],
            output_group = "rebuilt_identical_files",
            tags = ["manual"],
        )
        data += [":" + recipe + "_test", ":" + recipe + "_files"]
        env["DX_" + toy.upper() + "_TEST"] = "$(rlocationpath :{}_test)".format(recipe)
        env["DX_" + toy.upper() + "_FILES"] = "$(rlocationpath :{}_files)".format(recipe)
        env["DX_" + toy.upper() + "_OUTPUT"] = "{}/{}_build.txt".format(native.package_name(), recipe)
    rust_test(
        name = name,
        size = "small",
        srcs = ["reproducible_test.rs"],
        crate_name = "reproducible_test",
        data = data,
        env = env,
        deps = [
            "//cli/test_scratch:dx_test_scratch",
            "//tools/testing:dx_testing",
        ],
    )
