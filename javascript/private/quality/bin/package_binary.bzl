"""A binary over an entry point of an npm package, without loading a file of the package's repository.

The `package_json.bzl` files of the npm hub load from the package they are for, so a `BUILD.bazel` that loads them fetches every package it names, whichever target is built.
"""

load("@aspect_rules_js//js:defs.bzl", "js_binary")
load("@bazel_lib//lib:directory_path.bzl", "directory_path")

visibility("private")

def package_binary(name, package, entry_point, **kwargs):
    """Declares a binary that runs a file of an npm package of the tool hub.

    Args:
        name: The name of the binary.
        package: The npm package that has the entry point.
        entry_point: The file to run, relative to the package.
        **kwargs: Passed on to `js_binary`.
    """
    linked = "//javascript/private/quality:node_modules/" + package
    directory_path(
        name = name + "_entry_point",
        directory = linked + "/dir",
        path = entry_point,
        tags = ["manual"],
    )
    js_binary(
        name = name,
        data = [linked],
        entry_point = ":" + name + "_entry_point",
        **kwargs,
    )
