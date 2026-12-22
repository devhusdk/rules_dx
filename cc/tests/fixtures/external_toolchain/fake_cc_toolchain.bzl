"""A fake rules_cc toolchain that never compiles."""

load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:cc_toolchain_config_lib.bzl", "action_config", "tool", "tool_path")
load("@rules_cc//cc:defs.bzl", "cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")

visibility(["//core/tests/target_toolchains"])

def _impl(ctx):
    return cc_common.create_cc_toolchain_config_info(
        ctx = ctx,
        toolchain_identifier = "fake-" + ctx.attr.compiler,
        host_system_name = "local",
        target_system_name = ctx.attr.target,
        target_cpu = "fake",
        target_libc = "fake",
        compiler = ctx.attr.compiler,
        abi_version = "fake",
        abi_libc_version = "fake",
        tool_paths = [tool_path(name = name, path = ctx.attr.tool) for name in ["gcc", "ld", "ar", "cpp", "gcov", "nm", "objdump", "strip"]],
        action_configs = [
            action_config(action_name = action_name, enabled = True, tools = [tool(tool = ctx.file.tool_file)])
            for action_name in [ACTION_NAMES.c_compile, ACTION_NAMES.cpp_compile, ACTION_NAMES.cpp_link_static_library]
        ] if ctx.file.tool_file else [],
    )

_fake_cc_toolchain_config = rule(
    implementation = _impl,
    doc = "Toolchain configuration reporting the given compiler and target.",
    attrs = {
        "compiler": attr.string(doc = "Compiler string to report.", mandatory = True),
        "target": attr.string(doc = "Target system name to report.", mandatory = True),
        "tool": attr.string(doc = "Path reported for every tool.", mandatory = True),
        "tool_file": attr.label(doc = "A built file reported as the C, C++ and archiver tool instead.", allow_single_file = True, cfg = "exec"),
    },
)

def fake_cc_toolchain(name, compiler, target, tool = "/bin/false", tool_file = None):
    """Declares a cc_toolchain reporting the given compiler and target, with tool as the path of every tool, or tool_file as the C, C++ and archiver tool."""
    _fake_cc_toolchain_config(
        name = name + "_config",
        compiler = compiler,
        target = target,
        tool = tool,
        tool_file = tool_file,
    )
    native.filegroup(name = name + "_empty")
    tool_files = tool_file or name + "_empty"
    cc_toolchain(
        name = name,
        all_files = tool_files,
        ar_files = tool_files,
        compiler_files = tool_files,
        dwp_files = name + "_empty",
        linker_files = name + "_empty",
        objcopy_files = name + "_empty",
        strip_files = name + "_empty",
        supports_param_files = False,
        toolchain_config = name + "_config",
    )
