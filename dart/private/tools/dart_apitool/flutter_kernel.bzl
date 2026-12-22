"""Compiles a Dart program to a kernel that the pinned Flutter SDK's Dart loads."""

load("@rules_dart//dart:providers.bzl", "DartInfo", "DartKernelSdkInfo")
load("@rules_dart//dart:utils.bzl", "EXEC_TOOLS_TOOLCHAIN", "KERNEL_TOOL_ATTR", "PORTABLE", "collect_packages", "collect_transitive_srcs", "dart_kernel_runtime", "dart_whole_program_kernel_action")

visibility("private")

_FLUTTER_EXEC_TOOLS = "@rules_flutter//flutter:exec_tools_toolchain_type"

_RUNTIME = "product"

def _sdk_file(files, path):
    found = [file for file in files if file.path.endswith("/" + path)]
    if len(found) != 1:
        fail("the Dart SDK of Flutter has " + str(len(found)) + " files at " + path + ", want 1")
    return found[0]

def _flutter_dart_kernel_impl(ctx):
    toolchain = ctx.exec_groups[PORTABLE].toolchains[_FLUTTER_EXEC_TOOLS]
    if not toolchain:
        return [DefaultInfo()]
    flutter = toolchain.flutter_exec_tools_info
    files = flutter.sdk_files.kernel.to_list()
    kernel = ctx.actions.declare_file(ctx.label.name + ".dill")
    dart_whole_program_kernel_action(
        ctx,
        kernel_sdk = DartKernelSdkInfo(
            target = "vm",
            aot_runtime = flutter.dartaotruntime,
            kernel_worker = None,
            frontend_server = _sdk_file(files, "bin/snapshots/frontend_server_aot.dart.snapshot"),
            runtimes = {
                _RUNTIME: dart_kernel_runtime(
                    _sdk_file(files, "lib/_internal/vm_platform_product.dill"),
                    defines = ["dart.vm.product=true"],
                ),
            },
            module_runtime = _RUNTIME,
            libraries_spec = None,
            libraries_target = "vm",
            tool_files = depset(),
            outline_tool = None,
        ),
        runtime = _RUNTIME,
        main = ctx.file.main,
        srcs = collect_transitive_srcs(ctx.attr.deps),
        packages = collect_packages(ctx.attr.deps),
        output_dill = kernel,
    )
    return [DefaultInfo(files = depset([kernel]))]

flutter_dart_kernel = rule(
    implementation = _flutter_dart_kernel_impl,
    doc = "Kernel of a Dart program for the Dart SDK inside the pinned Flutter SDK, no file where Flutter has no SDK. A kernel loads only in the Dart version that compiled it.",
    exec_groups = {
        PORTABLE: exec_group(toolchains = [
            EXEC_TOOLS_TOOLCHAIN,
            config_common.toolchain_type(_FLUTTER_EXEC_TOOLS, mandatory = False),
        ]),
    },
    attrs = KERNEL_TOOL_ATTR | {
        "main": attr.label(
            doc = "The program's entrypoint.",
            allow_single_file = [".dart"],
            mandatory = True,
        ),
        "deps": attr.label_list(
            doc = "Libraries the program imports.",
            providers = [DartInfo],
        ),
    },
)
