"""A fake rules_cc toolchain that never compiles."""

load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:cc_toolchain_config_lib.bzl", "action_config", "feature", "tool", "tool_path")
load("@rules_cc//cc:defs.bzl", "cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")

visibility(["//core/tests/target_toolchains"])

def _action_tools(tool_file, cpp_tool_file):
    return {
        ACTION_NAMES.c_compile: tool_file,
        ACTION_NAMES.cpp_compile: cpp_tool_file or tool_file,
        ACTION_NAMES.cpp_header_parsing: tool_file if cpp_tool_file else None,
        ACTION_NAMES.cpp_link_static_library: tool_file,
    }

def _impl(ctx):
    return cc_common.create_cc_toolchain_config_info(
        ctx = ctx,
        toolchain_identifier = "fake-" + ctx.attr.compiler,
        host_system_name = "local",
        target_system_name = ctx.attr.target,
        target_cpu = "fake",
        target_libc = "fake",
        compiler = ctx.attr.compiler,
        cxx_builtin_include_directories = ctx.attr.include_directories,
        abi_version = "fake",
        abi_libc_version = "fake",
        tool_paths = [tool_path(name = name, path = ctx.attr.tool) for name in ["gcc", "ld", "ar", "cpp", "gcov", "nm", "objdump", "strip"]],
        features = [feature(name = "parse_headers")] if ctx.file.cpp_tool_file else [],
        action_configs = [
            action_config(action_name = action_name, enabled = True, tools = [tool(tool = file)])
            for action_name, file in _action_tools(ctx.file.tool_file, ctx.file.cpp_tool_file).items()
            if file
        ],
    )

_fake_cc_toolchain_config = rule(
    implementation = _impl,
    doc = "Toolchain configuration reporting the given compiler and target.",
    attrs = {
        "compiler": attr.string(doc = "Compiler string to report.", mandatory = True),
        "include_directories": attr.string_list(doc = "Builtin include directories to report."),
        "target": attr.string(doc = "Target system name to report.", mandatory = True),
        "tool": attr.string(doc = "Path reported for every tool.", mandatory = True),
        "tool_file": attr.label(doc = "A built file reported as the C, C++ and archiver tool instead.", allow_single_file = True, cfg = "exec"),
        "cpp_tool_file": attr.label(doc = "A built file reported as the C++ tool, which leaves tool_file to parse headers as well as compile C.", allow_single_file = True, cfg = "exec"),
    },
)

def fake_cc_toolchain(name, compiler, target, tool = "/bin/false", tool_file = None, cpp_tool_file = None, include_directories = []):
    """Declares a cc_toolchain reporting the given compiler and target, with tool as the path of every tool, or tool_file as the C, C++ and archiver tool; with cpp_tool_file, tool_file compiles C and parses headers and cpp_tool_file compiles C++, as the Apple toolchain does. include_directories are the builtin include directories it reports."""
    _fake_cc_toolchain_config(
        name = name + "_config",
        compiler = compiler,
        target = target,
        tool = tool,
        tool_file = tool_file,
        cpp_tool_file = cpp_tool_file,
        include_directories = include_directories,
    )
    native.filegroup(name = name + "_empty")
    native.filegroup(name = name + "_tools", srcs = [file for file in [tool_file, cpp_tool_file] if file])
    tool_files = name + "_tools"
    cc_toolchain(
        name = name,
        all_files = tool_files,
        ar_files = tool_files,
        compiler_files = tool_files,
        dwp_files = name + "_empty",
        linker_files = name + "_empty",
        objcopy_files = name + "_empty",
        strip_files = name + "_empty",
        supports_header_parsing = cpp_tool_file != None,
        supports_param_files = False,
        toolchain_config = name + "_config",
    )
