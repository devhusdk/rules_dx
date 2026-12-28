"""Wheels from a uv.lock, patched for rules_dx."""

load("@bazel_tools//tools/build_defs/repo:http.bzl", "http_archive")
load("@toml.bzl", "toml")

visibility("private")

_BUILD = """
load("@rules_py//py:defs.bzl", "py_library")

py_library(
    name = "install",
    srcs = glob(["site-packages/**/*.py"]),
    data = glob(["site-packages/*.dist-info/**"]),
    imports = ["site-packages"],
    visibility = ["//visibility:public"],
)
"""

def _wheel(ctx, lock, package):
    for entry in toml.decode(ctx.read(lock))["package"]:
        if entry["name"] == package:
            return entry["wheels"][0]
    fail("{} has no package {}".format(lock, package))

def _dx_wheels_impl(ctx):
    for module in ctx.modules:
        for tag in module.tags.patched:
            wheel = _wheel(ctx, tag.lock, tag.package)
            http_archive(
                name = "dx_wheel_" + tag.package,
                add_prefix = "site-packages",
                build_file_content = _BUILD,
                patch_args = ["-p1"],
                patches = tag.patches,
                sha256 = wheel["hash"].removeprefix("sha256:"),
                type = "zip",
                url = wheel["url"],
            )
    return ctx.extension_metadata(reproducible = True)

dx_wheels = module_extension(
    implementation = _dx_wheels_impl,
    tag_classes = {"patched": tag_class(attrs = {
        "lock": attr.label(mandatory = True, doc = "uv.lock naming the wheel."),
        "package": attr.string(mandatory = True, doc = "Package in the lock."),
        "patches": attr.label_list(mandatory = True, doc = "Patches with site-packages/ paths."),
    })},
)
