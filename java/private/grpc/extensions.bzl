"""The module extension of the prebuilt grpc-java protoc plugin that java_grpc_library runs."""

load("@dx_pins_data//:pins_data.bzl", "DATA", "PINS")
load("//core:cell_archive.bzl", "cell_repo")
load("//core:exec_alias_hub.bzl", "exec_alias_hub")
load("//core:jammy_runtime.bzl", "jammy_packages")
load("//core:repo.bzl", "hub_repo")
load("//core/modules:platforms.bzl", "emulated_cells")
load(":repo.bzl", "grpc_java_plugin_repo")

visibility(["//core/tests"])

NAME = "dx_grpc_java_plugin"

CLOSURE_PACKAGES = ["gcc-12-base", "libgcc-s1", "libstdc++6"]

def _grpc_java_plugin_impl(mctx):
    cells = PINS[NAME]["cells"]
    for cell, pin in cells.items():
        linux = cell.startswith("linux_")
        grpc_java_plugin_repo(
            name = cell_repo(NAME, cell),
            packages = json.encode(jammy_packages(cell, CLOSURE_PACKAGES) if linux else []),
            patchelf = json.encode(DATA["dx_patchelf"]["cells"] if linux else {}),
            pin = json.encode(pin),
        )
    hub_repo(name = NAME, files = {"BUILD.bazel": exec_alias_hub(NAME, cells.keys(), ["plugin"], "java", served_by = emulated_cells(cells.keys()))})
    return mctx.extension_metadata(reproducible = True)

grpc_java_plugin = module_extension(
    implementation = _grpc_java_plugin_impl,
    doc = "Creates @dx_grpc_java_plugin, whose :plugin selects the exec platform's prebuilt protoc-gen-grpc-java; Windows on Arm runs the x86_64 build.",
)
