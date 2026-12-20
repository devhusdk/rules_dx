"""The repository rule that downloads one cell of the prebuilt grpc-java protoc plugin pinned in java/pins.json."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pin")
load("//core:host.bzl", "host_cell")
load("//core:jammy_runtime.bzl", "JAMMY_RUNTIME", "jammy_deb_urls")

visibility("private")

_CLOSURE_DIR = "closure"

_CLOSURE_LIB = _CLOSURE_DIR + "/lib"

_CLOSURE_PACKAGES = ["gcc-12-base", "libgcc-s1", "libstdc++6"]

_PATCHELF = "_patchelf"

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

def _link_closure(rctx, binary):
    patchelf_pins = json.decode(rctx.attr.patchelf)
    host = host_cell(rctx)
    if host not in patchelf_pins:
        fail("{}: the Linux grpc-java plugin gets its RPATH from patchelf, which is pinned for {} hosts only, not {}".format(rctx.name, ", ".join(sorted(patchelf_pins)), host))
    patchelf_pin = patchelf_pins[host]
    fetch_pin(rctx, patchelf_pin, output = _PATCHELF)
    deb_closure(rctx, jammy_deb_urls, [package for package in JAMMY_RUNTIME[rctx.attr.cell] if package.package in _CLOSURE_PACKAGES], _CLOSURE_DIR)
    result = rctx.execute([rctx.path(_PATCHELF + "/" + patchelf_pin["binary"]), "--force-rpath", "--set-rpath", "$ORIGIN/" + _CLOSURE_LIB, binary])
    if result.return_code != 0:
        fail("{}: patchelf failed ({}):\n{}{}".format(rctx.name, result.return_code, result.stdout, result.stderr))
    rctx.delete(_PATCHELF)

def _grpc_java_plugin_impl(rctx):
    pin = json.decode(rctx.attr.pin)
    binary = pin["binary"]
    fetch_pin(rctx, pin, download_as = binary, executable = True)
    if rctx.attr.cell.startswith("linux_"):
        _link_closure(rctx, binary)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _BUILD.format(binary = binary, closure = _CLOSURE_DIR, lib = _CLOSURE_LIB))
    return rctx.repo_metadata(reproducible = True)

grpc_java_plugin_repo = repository_rule(
    implementation = _grpc_java_plugin_impl,
    doc = "Downloads the prebuilt protoc-gen-grpc-java of one cell; on Linux it also unpacks the pinned Ubuntu libstdc++ and libgcc_s and points the binary's RPATH, which also serves libstdc++'s own lookup of libgcc_s, at them.",
    attrs = {
        "cell": attr.string(mandatory = True, doc = "Platform key of the cell."),
        "patchelf": attr.string(mandatory = True, doc = "JSON of the patchelf pins by host cell."),
        "pin": attr.string(mandatory = True, doc = "JSON object of the cell's binary, urls and sha256."),
    },
)
