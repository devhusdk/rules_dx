"""The repository rule that downloads one cell of the prebuilt grpc-java protoc plugin pinned in java/pins.json."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pin")
load("//core/patchelf:patchelf.bzl", "with_patchelf")

visibility("private")

_CLOSURE_DIR = "closure"

_CLOSURE_LIB = _CLOSURE_DIR + "/lib"

_BUILD = """load("@rules_dx//java/private/grpc:plugin.bzl", "prebuilt_plugin")

prebuilt_plugin(
    name = "plugin",
    binary = "{binary}",
    lib_dir = "{lib}",
    libs = glob(["{lib}/*"], allow_empty = True),
    visibility = ["//visibility:public"],
)

filegroup(
    name = "licenses",
    srcs = glob(["{closure}/licenses/*"], allow_empty = True),
    visibility = ["//visibility:public"],
)
"""

def _grpc_java_plugin_impl(rctx):
    pin = json.decode(rctx.attr.pin)
    binary = pin["binary"]
    fetch_pin(rctx, pin, download_as = binary, executable = True)
    packages = [struct(**package) for package in json.decode(rctx.attr.packages)]
    if packages:
        with_patchelf(rctx, json.decode(rctx.attr.patchelf), [["--force-rpath", "--set-rpath", "$ORIGIN/" + _CLOSURE_LIB, binary]])
        deb_closure(rctx, lambda package: package.urls, packages, _CLOSURE_DIR)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _BUILD.format(binary = binary, closure = _CLOSURE_DIR, lib = _CLOSURE_LIB))
    return rctx.repo_metadata(reproducible = True)

grpc_java_plugin_repo = repository_rule(
    implementation = _grpc_java_plugin_impl,
    doc = "Downloads the prebuilt protoc-gen-grpc-java of one cell; on Linux it also unpacks the pinned Ubuntu libstdc++ and libgcc_s and points the binary's RPATH, which also serves libstdc++'s own lookup of libgcc_s, at them.",
    attrs = {
        "packages": attr.string(mandatory = True, doc = "JSON list of the .deb packages the binary loads libraries from."),
        "patchelf": attr.string(mandatory = True, doc = "JSON of the patchelf pins by host cell."),
        "pin": attr.string(mandatory = True, doc = "JSON object of the cell's binary, urls and sha256."),
    },
)
