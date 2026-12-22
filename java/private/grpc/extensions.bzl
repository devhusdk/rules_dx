"""The module extension of the prebuilt grpc-java protoc plugin that java_grpc_library runs."""

load("//core:cell_archive.bzl", "cell_repo")
load("//core:exec_alias_hub.bzl", "exec_alias_hub")
load("//core:jammy_runtime.bzl", "jammy_packages")
load("//core:pins_data.bzl", "DATA", "PINS")
load("//core:repo.bzl", "hub_repo")
load(":repo.bzl", "grpc_java_plugin_repo")

visibility(["//tools/host_glibc"])

NAME = "dx_grpc_java_plugin"

_CLOSURE_PACKAGES = ["gcc-12-base", "libgcc-s1", "libstdc++6"]

def grpc_java_plugin_runtime(cell):
    """Returns the .deb packages the plugin of one cell loads, none outside Linux."""
    return jammy_packages(cell, _CLOSURE_PACKAGES if cell.startswith("linux_") else [])

def _grpc_java_plugin_impl(mctx):
    cells = PINS[NAME]["cells"]
    for cell, pin in cells.items():
        linux = cell.startswith("linux_")
        grpc_java_plugin_repo(
            name = cell_repo(NAME, cell),
            packages = json.encode(grpc_java_plugin_runtime(cell)),
            patchelf = json.encode(DATA["dx_patchelf"]["cells"] if linux else {}),
            pin = json.encode(pin),
        )
    hub_repo(name = NAME, files = {"BUILD.bazel": exec_alias_hub(NAME, cells.keys(), ["plugin"], "java", served_by = {"windows_arm64": "windows_x86_64"})})
    return mctx.extension_metadata(reproducible = True)

grpc_java_plugin = module_extension(
    implementation = _grpc_java_plugin_impl,
    doc = "Creates @dx_grpc_java_plugin, whose :plugin selects the exec platform's prebuilt protoc-gen-grpc-java; Windows on Arm runs the x86_64 build.",
)
