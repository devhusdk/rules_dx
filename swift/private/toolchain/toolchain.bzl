"""Declares the rules_swift toolchains for Linux targets, native and cross, with the sysroot's link libraries."""

load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_swift//swift:providers.bzl", "SwiftToolchainInfo")
load("@rules_swift//swift/internal:action_names.bzl", "SWIFT_ACTION_DUMP_AST", "SWIFT_ACTION_PRECOMPILE_C_MODULE", "SWIFT_ACTION_SYMBOL_GRAPH_EXTRACT", "all_compile_action_names")
load("@rules_swift//swift/toolchains:swift_toolchain.bzl", "swift_toolchain")
load("@rules_swift//swift/toolchains:swift_tools.bzl", "swift_tools")
load("@rules_swift//swift/toolchains/config:action_config.bzl", "ActionConfigInfo", "add_arg")
load("//core/modules:versions.bzl", "SWIFT_VERSION")
load(":repos.bzl", "SWIFT_LINUX_CPUS", "SWIFT_MACOS_CELL", "swift_toolchain_pair")

visibility("public")

def _with_link_libs_impl(ctx):
    info = ctx.attr.toolchain[SwiftToolchainInfo]
    fields = {name: getattr(info, name) for name in dir(info) if name not in ("to_json", "to_proto")}
    if ctx.attr.runtime:
        runtime = ctx.attr.runtime[SwiftToolchainInfo]
        fields["dynamic_runtime_cc_info"] = runtime.dynamic_runtime_cc_info
        fields["static_runtime_cc_info"] = runtime.static_runtime_cc_info
    if ctx.attr.resource_dir:
        fields["action_configs"] = info.action_configs + [ActionConfigInfo(
            actions = all_compile_action_names() + [
                SWIFT_ACTION_DUMP_AST,
                SWIFT_ACTION_PRECOMPILE_C_MODULE,
                SWIFT_ACTION_SYMBOL_GRAPH_EXTRACT,
            ],
            configurators = [add_arg("-Xwrapped-swift=-resource-dir=" + ctx.attr.resource_dir)],
        )]
    extra = ctx.attr.link_libs[CcInfo]
    for name in ("dynamic_runtime_cc_info", "static_runtime_cc_info"):
        if fields[name]:
            fields[name] = cc_common.merge_cc_infos(cc_infos = [fields[name], extra])
    merged = SwiftToolchainInfo(**fields)
    return [
        platform_common.ToolchainInfo(swift_toolchain = merged),
        merged,
    ]

_with_link_libs = rule(
    implementation = _with_link_libs_impl,
    attrs = {
        "link_libs": attr.label(mandatory = True, providers = [CcInfo]),
        "resource_dir": attr.string(doc = "The Swift resource directory of the target cpu, relative to the execroot."),
        "runtime": attr.label(
            doc = "The toolchain whose Swift runtime the target links, when the tools run on another platform.",
            providers = [SwiftToolchainInfo],
        ),
        "toolchain": attr.label(mandatory = True, providers = [SwiftToolchainInfo]),
    },
)

_LINUX = ["@platforms//os:linux"]

def _exec_tools(exec_cell):
    """Returns the repository of the Swift tools that run on a cell and the files they read there."""
    if exec_cell == SWIFT_MACOS_CELL:
        repo = "@dx_swift_macos_aarch64"
        return struct(repo = repo, inputs = [repo + "//:swift_sdk_compiler_inputs"])
    cpu = SWIFT_LINUX_CPUS[exec_cell]
    repo = "@dx_swift_linux_" + cpu
    libs = "@dx_swift_libs_linux_" + cpu
    return struct(repo = repo, inputs = [repo + "//:swift_tool_inputs", libs + "//:host_libs", libs + "//:sysroot"])

def _swift_cross_toolchain(name, exec_cell, target_cpu):
    """Declares the Swift toolchain whose tools run on one cell and build for a Linux cpu."""
    tools = _exec_tools(exec_cell)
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
        os = "linux",
        parsed_version = SWIFT_VERSION,
        sdkroot = Label("@dx_swift_sysroot_linux_" + target_cpu + "//:files").repo_root,
        static_runtime = [target_repo + "//:linux_static_runtime"],
        swift_tools = name + "_tools",
        version_file = target_repo + "//:.swift-version",
    )

def swift_linux_toolchain(name, exec_cell, target_cell):
    """Declares a Swift toolchain that runs on a cell and builds for a Linux cell."""
    pair = swift_toolchain_pair(exec_cell, target_cell)
    target_cpu = SWIFT_LINUX_CPUS[target_cell]
    libs = "@dx_swift_libs_linux_" + target_cpu

    cc_library(
        name = "linux_link_libs_" + pair,
        target_compatible_with = _LINUX,
        additional_linker_inputs = [
            libs + "//:link_libs/libcurl.so",
            libs + "//:link_libs/libgcc_eh.a",
            libs + "//:link_libs/libxml2.so",
        ],
        linkopts = [
            "-L" + Label(libs + "//:host_libs").repo_root + "/link_libs",
            "-lgcc_eh",
        ],
        srcs = [
            libs + "//:link_libs/libstdc++.a",
        ],
    )

    _swift_cross_toolchain("swift_cross_" + pair, exec_cell, target_cpu)
    runtime = None if exec_cell == target_cell else ":swift_cross_" + target_cell

    resource_dir = Label("@dx_swift_linux_" + target_cpu + "//:files").repo_root + "/usr/lib/swift"

    _with_link_libs(
        name = name,
        target_compatible_with = _LINUX,
        link_libs = ":linux_link_libs_" + pair,
        resource_dir = resource_dir,
        runtime = runtime,
        toolchain = ":swift_cross_" + pair,
    )
