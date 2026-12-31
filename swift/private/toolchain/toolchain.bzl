"""Declares the Swift tools for Apple targets and the rules_swift toolchains for Linux targets, native and cross, with the sysroot's link libraries."""

load("@dx_pins_data//:pins_data.bzl", "PINS")
load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@rules_swift//swift/toolchains:swift_toolchain.bzl", "swift_toolchain")
load("@rules_swift//swift/toolchains:swift_tools.bzl", "swift_tools")
load(":archives.bzl", "SWIFT_LINUX_CPUS")
load(":repos.bzl", "SWIFT_MACOS_CELL")

visibility("public")

# Why: these declare the toolchain made of the Linux archives.
_LINUX = ["@platforms//os:linux"]

_MACOS_REPO = "@dx_swift_macos_aarch64"

def swift_apple_tools(name):
    """Declares the Swift tools that build for Apple platforms with the SDKs of Xcode."""
    swift_tools(
        name = name,
        additional_inputs = [_MACOS_REPO + "//:swift_apple_compiler_inputs"],
        swift_autolink_extract = _MACOS_REPO + "//:usr/bin/swift-autolink-extract",
        swift_driver = _MACOS_REPO + "//:usr/bin/swiftc",
        swift_symbolgraph_extract = _MACOS_REPO + "//:usr/bin/swift-symbolgraph-extract",
        swift_synthesize_interface = _MACOS_REPO + "//:usr/bin/swift-synthesize-interface",
        version = PINS["dx_swift_format"]["swift_macos"]["version"],
    )

def _exec_tools(exec_cell):
    """Returns the repository of the Swift tools that run on a cell and the files they read there."""
    if exec_cell == SWIFT_MACOS_CELL:
        return struct(repo = _MACOS_REPO, inputs = [_MACOS_REPO + "//:swift_sdk_compiler_inputs"])
    cpu = SWIFT_LINUX_CPUS[exec_cell]
    repo = "@dx_swift_linux_" + cpu
    libs = "@dx_swift_libs_linux_" + cpu
    return struct(repo = repo, inputs = [repo + "//:swift_tool_inputs", libs + "//:host_libs", libs + "//:sysroot"])

def swift_linux_toolchain(name, exec_cell, target_cell):
    """Declares a Swift toolchain that runs on a cell and builds for a Linux cell."""
    tools = _exec_tools(exec_cell)
    target_cpu = SWIFT_LINUX_CPUS[target_cell]
    target_repo = "@dx_swift_linux_" + target_cpu
    target_libs = "@dx_swift_libs_linux_" + target_cpu

    swift_tools(
        name = name + "_tools",
        additional_inputs = {
            label: True
            for label in tools.inputs + [
                target_repo + "//:swift_target_inputs",
                target_libs + "//:sysroot",
            ]
        }.keys(),
        swift_autolink_extract = tools.repo + "//:usr/bin/swift-autolink-extract",
        swift_driver = tools.repo + "//:usr/bin/swiftc",
        swift_symbolgraph_extract = tools.repo + "//:usr/bin/swift-symbolgraph-extract",
    )

    cc_library(
        name = name + "_link_libs",
        target_compatible_with = _LINUX,
        additional_linker_inputs = [
            target_libs + "//:link_libs/libcurl.so",
            target_libs + "//:link_libs/libgcc_eh.a",
            target_libs + "//:link_libs/libxml2.so",
            target_libs + "//:link_libs/libz.a",
        ],
        linkopts = [
            "-L" + Label(target_libs + "//:host_libs").repo_root + "/link_libs",
            "-lgcc_eh",
        ],
        srcs = [target_libs + "//:link_libs/libstdc++.a"],
    )

    swift_toolchain(
        name = name,
        target_compatible_with = _LINUX,
        arch = target_cpu,
        dynamic_runtime = [target_repo + "//:linux_dynamic_runtime"],
        features = [
            "swift._supports_upcoming_features",
            "swift.no_embed_debug_module",
            "swift.use_autolink_extract",
            "swift.lld_gc_workaround",
            "swift.use_module_wrap",
            "swift.module_map_no_private_headers",
        ],
        link_deps = [name + "_link_libs"],
        os = "linux",
        parsed_version = PINS["dx_swift_format"]["swift_linux"]["version"],
        runtime_root = Label(target_repo + "//:files").repo_root + "/usr",
        sdkroot = Label("@dx_swift_sysroot_linux_" + target_cpu + "//:files").repo_root,
        static_runtime = [target_repo + "//:linux_static_runtime"],
        swift_tools = name + "_tools",
        version_file = target_repo + "//:.swift-version",
    )
