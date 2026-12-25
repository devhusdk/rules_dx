"""clang-cl cc_toolchains for MSVC targets whose link actions carry the hermetic LIB search path."""

load("@llvm//platforms:common.bzl", "MSVC_TARGET_STAGE0_SUPPORTED_EXECS")
load("@llvm//toolchain:cc_toolchain.bzl", "cc_toolchain")
load("@llvm//toolchain:merged_resource_directory.bzl", "merged_resource_directory")
load("@llvm//toolchain:selects.bzl", "platform_cc_tool_map", "platform_module_map", "platform_resource_dir", "platform_resource_include_dir")
load("@llvm//toolchain/args:resource_directory_args.bzl", "resource_directory_args")
load("@rules_cc//cc/toolchains:tool.bzl", "cc_tool")
load("@rules_cc//cc/toolchains:tool_map.bzl", "cc_tool_map")
load("//core:platform_key.bzl", "exe_suffix", "only_on")

visibility("private")

def _compatible(exec_os, exec_cpu):
    """Windows targets and the exec platform of the tools, so other hosts skip the tool repos."""
    return only_on(["@llvm//platforms/config:%s_%s" % (exec_os, exec_cpu), "@platforms//os:windows"])

def _tool_map(prefix, exec_os, exec_cpu):
    suffix = exe_suffix(exec_os == "windows")
    resource_dir = platform_resource_dir(exec_os, exec_cpu)

    def binary(name):
        return resource_dir.same_package_label("bin/" + name + suffix)

    clang_cl = prefix + "_clang_cl"
    path_mapped_clang_cl = prefix + "_path_mapped_clang_cl"
    for name, tags in {
        clang_cl: [],
        path_mapped_clang_cl: ["supports-path-mapping"],
    }.items():
        cc_tool(
            name = name,
            target_compatible_with = _compatible(exec_os, exec_cpu),
            src = binary("clang-cl"),
            data = [
                resource_dir,
                binary("lld-link"),
            ],
            capabilities = [
                "@rules_cc//cc/toolchains/capabilities:has_configured_linker_path",
                "@rules_cc//cc/toolchains/capabilities:supports_dynamic_linker",
                "@rules_cc//cc/toolchains/capabilities:supports_interface_shared_libraries",
            ],
            allowlist_include_directories = [
                resource_dir,
                resource_dir.same_package_label("builtin_resource_include_dir"),
            ],
            tags = tags,
        )

    cc_tool(
        name = prefix + "_llvm_lib",
        target_compatible_with = _compatible(exec_os, exec_cpu),
        src = binary("llvm-lib"),
        env = {"LIB": "__hermetic_llvm_empty_lib__"},
        tags = ["supports-path-mapping"],
    )

    cc_tool(
        name = prefix + "_llvm_strip",
        target_compatible_with = _compatible(exec_os, exec_cpu),
        src = binary("llvm-strip"),
        data = select({
            "@llvm//toolchain:runtimes_all": ["@llvm//tools/internal:static-library-validator"],
            "//conditions:default": [],
        }) + [binary(tool) for tool in ["c++filt", "llvm-nm", "gcov", "llvm-cov", "llvm-profdata"]],
    )

    cc_tool(
        name = prefix + "_def_file_generator",
        target_compatible_with = _compatible(exec_os, exec_cpu),
        src = "@llvm//tools/def_file_generator",
        data = [binary("llvm-nm")],
        env = {"LLVM_NM": "{llvm_nm}"},
        format = {"llvm_nm": binary("llvm-nm")},
    )

    cc_tool(
        name = prefix + "_static_library_validator",
        target_compatible_with = _compatible(exec_os, exec_cpu),
        src = "@llvm//tools/internal:static-library-validator",
        data = [binary("c++filt"), binary("llvm-nm")],
        env = {
            "LLVM_CXXFILT": "{cxxfilt}",
            "LLVM_NM": "{llvm_nm}",
        },
        format = {
            "cxxfilt": binary("c++filt"),
            "llvm_nm": binary("llvm-nm"),
        },
    )

    for tool in ["gcov", "llvm-cov", "llvm-profdata"]:
        cc_tool(
            name = prefix + "_" + tool.replace("-", "_"),
            target_compatible_with = _compatible(exec_os, exec_cpu),
            src = binary(tool),
        )

    construction_tools = {
        "@rules_cc//cc/toolchains/actions:" + action: ":" + path_mapped_clang_cl
        for action in [
            "assemble",
            "c_compile",
            "cpp_compile",
            "preprocess_assemble",
            "cpp_header_parsing",
        ]
    } | {
        "@rules_cc//cc/toolchains/actions:" + action: ":" + clang_cl
        for action in [
            "linkstamp_compile",
            "lto_backend",
            "cpp_link_executable",
            "cpp_link_dynamic_library",
            "cpp_link_nodeps_dynamic_library",
            "objc_executable",
            "lto_index_for_executable",
            "lto_index_for_dynamic_library",
            "lto_index_for_nodeps_dynamic_library",
        ]
    } | {
        "@rules_cc//cc/toolchains/actions:ar_actions": ":" + prefix + "_llvm_lib",
        "@rules_cc//cc/toolchains/actions:strip": ":" + prefix + "_llvm_strip",
        "@rules_cc//cc/toolchains/actions:gcov": ":" + prefix + "_gcov",
        "@rules_cc//cc/toolchains/actions:llvm_cov": ":" + prefix + "_llvm_cov",
        "@rules_cc//cc/toolchains/actions:llvm_profdata": ":" + prefix + "_llvm_profdata",
    }
    validator = {
        "@rules_cc//cc/toolchains/actions:validate_static_library": ":" + prefix + "_static_library_validator",
    }

    cc_tool_map(
        name = prefix + "_complete_tools",
        tools = construction_tools | validator | {
            "@rules_cc//cc/toolchains/actions:generate_def_file": ":" + prefix + "_def_file_generator",
        },
    )

    cc_tool_map(
        name = prefix + "_construction_tools",
        tools = construction_tools,
    )

    native.alias(
        name = prefix + "_tools",
        actual = select({
            "@llvm//toolchain:runtimes_all": ":" + prefix + "_complete_tools",
            "//conditions:default": ":" + prefix + "_construction_tools",
        }),
    )
    return ":" + prefix + "_tools"

def clang_cl_toolchains(name):
    """Declares one clang-cl cc_toolchain per LLVM execution platform for MSVC targets."""
    for (exec_os, exec_cpu) in MSVC_TARGET_STAGE0_SUPPORTED_EXECS:
        prefix = exec_os + "_" + exec_cpu
        case_overlays = [] if exec_os == "windows" else [":case_overlays"]
        msvc_args = [
            ":normalized_default_libs_for_runtime",
            ":normalized_sdk_compile_args",
            ":link_lib_env",
        ] + case_overlays

        native.alias(
            name = prefix + "_compile_resource_directory",
            actual = platform_resource_dir(exec_os, exec_cpu),
            target_compatible_with = _compatible(exec_os, exec_cpu),
        )
        native.alias(
            name = prefix + "_compile_resource_include_directory",
            actual = platform_resource_include_dir(exec_os, exec_cpu),
            target_compatible_with = _compatible(exec_os, exec_cpu),
        )
        merged_resource_directory(
            name = prefix + "_resource_directory",
            parent = ":" + prefix + "_compile_resource_directory",
            srcs = ["@llvm//runtimes:resource_directory"],
        )
        resource_directory_args(
            name = prefix + "_resource_directory_args",
            compile_directory = ":" + prefix + "_compile_resource_directory",
            compile_include_directory = ":" + prefix + "_compile_resource_include_directory",
            link_directory = ":" + prefix + "_resource_directory",
        )

        native.alias(
            name = prefix + "_llvm_tools",
            actual = platform_cc_tool_map(exec_os, exec_cpu),
            target_compatible_with = _compatible(exec_os, exec_cpu),
        )
        native.alias(
            name = prefix + "_module_map",
            actual = platform_module_map(exec_os, exec_cpu),
            target_compatible_with = _compatible(exec_os, exec_cpu),
        )

        cc_toolchain(
            name = prefix + "_cc_toolchain",
            tool_map = select({
                "@llvm//constraints/windows/abi:msvc": _tool_map(prefix, exec_os, exec_cpu),
                "//conditions:default": ":" + prefix + "_llvm_tools",
            }),
            module_map = select({
                "@llvm//constraints/windows/abi:msvc": None,
                "//conditions:default": ":" + prefix + "_module_map",
            }),
            supports_gnu_param_file_quoting = exec_os in ["linux", "macos"],
            extra_args = [":" + prefix + "_resource_directory_args"] + select({
                "@llvm//platforms/config:windows_aarch64_msvc": msvc_args,
                "@llvm//platforms/config:windows_x86_64_msvc": msvc_args,
                "//conditions:default": [],
            }),
        )
