"""LLVM cc_toolchains for Linux targets that also offer the libraries glibc keeps apart from libc before 2.34."""

load("@llvm//platforms:common.bzl", "SUPPORTED_EXECS")
load("@llvm//toolchain:cc_toolchain.bzl", "cc_toolchain")
load("@llvm//toolchain:merged_resource_directory.bzl", "merged_resource_directory")
load("@llvm//toolchain:selects.bzl", "platform_cc_tool_map", "platform_module_map", "platform_resource_dir", "platform_resource_include_dir")
load("@llvm//toolchain/args:resource_directory_args.bzl", "resource_directory_args")
load("@rules_cc//cc/toolchains:args.bzl", "cc_args")
load("@rules_cc//cc/toolchains/impl:documented_api.bzl", "cc_args_list")

visibility(["//cc/private/toolchain/linux", "@dx_cc_toolchains//linux"])

def linux_resource_directories():
    """Declares the link resource directory of the Linux toolchains per LLVM execution platform."""
    for (exec_os, exec_cpu) in SUPPORTED_EXECS:
        merged_resource_directory(
            name = "%s_%s_resource_directory" % (exec_os, exec_cpu),
            parent = platform_resource_dir(exec_os, exec_cpu),
            srcs = ["@llvm//runtimes:resource_directory"],
            # Why: a wildcard build would download the LLVM archives of every execution platform.
            tags = ["manual"],
            visibility = ["@dx_cc_toolchains//linux:__pkg__"],
        )

def linux_toolchains(name):
    """Declares one cc_toolchain for Linux targets per LLVM execution platform."""

    # Why: a shared library links without naming a library it misses, and then no program that uses it links.
    cc_args(
        name = name + "_used_system_libs",
        actions = ["@rules_cc//cc/toolchains/actions:link_actions"],
        args = ["-Wl,--push-state,--as-needed,-lpthread,-ldl,-lrt,--pop-state"],
    )

    # Why: the C library itself is linked in the earlier stages, before these libraries exist.
    cc_args_list(
        name = name + "_system_libs",
        args = select({
            "@llvm//toolchain:runtimes_all": [name + "_used_system_libs"],
            "//conditions:default": [],
        }),
    )
    for (exec_os, exec_cpu) in SUPPORTED_EXECS:
        prefix = "%s_%s" % (exec_os, exec_cpu)
        resource_directory_args(
            name = prefix + "_resource_directory_args",
            compile_directory = platform_resource_dir(exec_os, exec_cpu),
            compile_include_directory = platform_resource_include_dir(exec_os, exec_cpu),
            link_directory = Label(prefix + "_resource_directory"),
        )
        cc_toolchain(
            name = prefix + "_cc_toolchain",
            tool_map = platform_cc_tool_map(exec_os, exec_cpu),
            module_map = platform_module_map(exec_os, exec_cpu),
            supports_gnu_param_file_quoting = exec_os in ["linux", "macos"],
            requires_compiler_param_files = exec_os == "windows",
            extra_args = [prefix + "_resource_directory_args", name + "_system_libs"],
        )
