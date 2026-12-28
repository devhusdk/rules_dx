"""Wheels from a uv.lock, patched for rules_dx."""

load("@bazel_tools//tools/build_defs/repo:http.bzl", "http_archive")
load("@package_metadata//purl:purl.bzl", "purl")
load("@toml.bzl", "toml")

visibility("private")

_BUILD = """
load("@package_metadata//rules:package_metadata.bzl", "package_metadata")
load("@rules_py//py:defs.bzl", "py_library")

package(default_package_metadata = [":package_metadata"])

package_metadata(
    name = "package_metadata",
    purl = {purl},
    visibility = ["//visibility:public"],
)

py_library(
    name = "install",
    srcs = glob(["site-packages/**/*.py"]),
    data = glob(["site-packages/*.dist-info/**"]),
    imports = ["site-packages"],
    visibility = ["//visibility:public"],
)
"""

def _locked(ctx, lock, package):
    for entry in toml.decode(ctx.read(lock))["package"]:
        if entry["name"] == package:
            return entry
    fail("{} has no package {}".format(lock, package))

def _dx_wheels_impl(ctx):
    for module in ctx.modules:
        for tag in module.tags.patched:
            entry = _locked(ctx, tag.lock, tag.package)
            wheel = entry["wheels"][0]
            sha256 = wheel["hash"].removeprefix("sha256:")
            package_url = purl.builder().type("pypi").name(tag.package).version(entry["version"]).add_qualifier("checksum", "sha256:" + sha256).build()
            http_archive(
                name = "dx_wheel_" + tag.package,
                add_prefix = "site-packages",
                build_file_content = _BUILD.format(purl = repr(package_url)),
                patch_args = ["-p1"],
                patches = tag.patches,
                sha256 = sha256,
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
