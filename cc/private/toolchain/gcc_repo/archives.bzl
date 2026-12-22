# Copyright (c) Joby Aviation 2022
# Original authors: Thulio Ferraz Assis (thulio@aspect.dev), Aspect.dev
#
# Copyright (c) Thulio Ferraz Assis 2024
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# Vendored from gcc_toolchain 0.13.0 with patches/gcc_toolchain/*.patch applied.

"""The repository rule that downloads one pinned GCC toolchain and renders its cc_toolchain."""

load("@bazel_skylib//lib:paths.bzl", "paths")
load("@bazel_tools//tools/build_defs/repo:utils.bzl", "read_user_netrc", "use_netrc")
load("//core:drop.bzl", "drop_paths")
load("//core:fetch.bzl", "fetch_pinned")

visibility("private")

AUTO_BINARY_PREFIX = "auto"

TRIPLE_BINARY_PREFIXES = {
    "aarch64": "aarch64-linux-",
    "x86_64": "x86_64-linux-",
}

def _detect_binary_prefix(rctx, target_arch):
    """Resolves the prefix that `bin/` binaries carry in the extracted toolchain."""
    triple_prefix = TRIPLE_BINARY_PREFIXES[target_arch]
    if rctx.path("bin/{}as".format(triple_prefix)).exists:
        return triple_prefix
    return ""

_UNUSED_TOOLS = {
    "aarch64": ["lto-dump"],
    "x86_64": ["gprofng", "gprofng-gmon", "lto-dump"] + [
        name + "-" + view
        for view in ["archive", "collect-app", "display-html", "display-src", "display-text"]
        for name in ["gp", "gprofng"]
    ],
}

_UNUSED_LIBRARIES = {
    "aarch64": [],
    "x86_64": ["lib/gprofng", "lib/libgprofng.a", "lib/libgprofng.la"],
}

_UNUSED_DIRECTORIES = [
    "share/info",
    "share/locale",
    "share/man/man1",
    "sysroot/usr/share/doc",
    "sysroot/usr/share/i18n",
    "sysroot/usr/share/info",
    "sysroot/usr/share/locale",
    "sysroot/usr/share/man",
]

def _delete_unused(rctx, binary_prefix):
    """Deletes the gprofng profiler, which only the archives for x86_64 hosts hold, the LTO dump tool, the manuals and the translations."""
    host_arch = rctx.attr.host_arch
    tools = ["bin/" + binary_prefix + tool for tool in _UNUSED_TOOLS[host_arch]]
    drop_paths(rctx, tools + _UNUSED_LIBRARIES[host_arch] + _UNUSED_DIRECTORIES)

_GLIBC_LINKER_SCRIPTS = ["sysroot/usr/lib/libc.so", "sysroot/usr/lib/libm.so"]

def _sysroot_relative_linker_scripts(rctx):
    """Prefixes absolute paths in the glibc linker scripts with the sysroot marker."""
    for name in _GLIBC_LINKER_SCRIPTS:
        script = rctx.path(name)
        if not script.exists:
            continue
        content = rctx.read(script)
        if not content.startswith("/* GNU ld script"):
            continue
        rctx.delete(script)
        rctx.file(
            name,
            content.replace(" /lib/", " =/lib/").replace(" /usr/lib/", " =/usr/lib/"),
            executable = False,
        )

def _gcc_toolchain_impl(rctx):
    versions = json.decode(rctx.attr.gcc_versions)
    url = versions[rctx.attr.gcc_version][rctx.attr.target_arch]["url"]
    sha256 = versions[rctx.attr.gcc_version][rctx.attr.target_arch]["sha256"]
    fetch_pinned(
        rctx,
        urls = [url],
        sha256 = sha256,
        auth = use_netrc(read_user_netrc(rctx), [url], {}),
    )
    _sysroot_relative_linker_scripts(rctx)

    absolute_toolchain_root = str(rctx.path("."))
    execroot = paths.normalize(paths.join(absolute_toolchain_root, "..", ".."))
    toolchain_root = paths.relativize(absolute_toolchain_root, execroot)

    def _format_flags(flags):
        return [
            flag.replace("%workspace%", toolchain_root)
            for flag in flags
        ]

    def _format_builtins(builtins):
        return [d.replace("%workspace%", toolchain_root) for d in builtins]

    target_arch = rctx.attr.target_arch

    binary_prefix = rctx.attr.binary_prefix
    if binary_prefix == AUTO_BINARY_PREFIX:
        binary_prefix = _detect_binary_prefix(rctx, target_arch)
    _delete_unused(rctx, binary_prefix)
    tool_paths, path_env = _render_tool_paths(rctx, toolchain_root, binary_prefix)
    rctx.file("tool_paths.bzl", "tool_paths = {}".format(str(tool_paths)))

    include_prefix = None
    if target_arch == ARCHS.aarch64:
        include_prefix = "aarch64-linux/"
    elif target_arch == ARCHS.x86_64:
        include_prefix = "x86_64-linux/"

    c_builtin_includes = [
        include.format(
            gcc_version = rctx.attr.gcc_version,
            include_prefix = include_prefix,
        )
        for include in [
            "%workspace%/lib/gcc/{include_prefix}{gcc_version}/include",
            "%workspace%/lib/gcc/{include_prefix}{gcc_version}/include-fixed",
        ] + ([
            "%workspace%/{include_prefix}include",
        ] if target_arch != ARCHS.x86_64 else []) + [
            "%workspace%/sysroot/usr/include",
        ]
    ]

    cxx_builtin_includes = []
    if not rctx.path("{}include/c++".format(include_prefix)).exists:
        cxx_builtin_includes.extend([
            include.format(
                gcc_version = rctx.attr.gcc_version,
                include_prefix = include_prefix,
            )
            for include in [
                "%workspace%/include/c++/{gcc_version}",
                "%workspace%/include/c++/{gcc_version}/{include_prefix}",
            ]
        ])
    else:
        cxx_builtin_includes.extend([
            include.format(
                gcc_version = rctx.attr.gcc_version,
                include_prefix = include_prefix,
            )
            for include in [
                "%workspace%/{include_prefix}include/c++/{gcc_version}",
                "%workspace%/{include_prefix}include/c++/{gcc_version}/{include_prefix}",
            ]
        ])

    builtin_include_directories = []
    builtin_include_directories.extend(c_builtin_includes)
    builtin_include_directories.extend(cxx_builtin_includes)
    builtin_include_directories.extend(rctx.attr.includes)

    extra_cflags = [
        "-nostdinc",
        "-B%workspace%/bin",
        "-B%workspace%/xbin",
    ]
    extra_cflags.extend([
        "-isystem{}".format(include)
        for include in c_builtin_includes
    ])
    extra_cflags.extend([
        "-I{}".format(include)
        for include in rctx.attr.includes
    ])
    extra_cflags.extend(rctx.attr.extra_cflags)

    extra_cxxflags = [
        "-nostdinc",
        "-nostdinc++",
        "-B%workspace%/bin",
        "-B%workspace%/xbin",
    ]
    extra_cxxflags.extend([
        "-isystem{}".format(include)
        for include in cxx_builtin_includes
    ])
    extra_cxxflags.extend([
        "-isystem{}".format(include)
        for include in c_builtin_includes
    ])
    extra_cxxflags.extend([
        "-I{}".format(include)
        for include in rctx.attr.includes
    ])
    extra_cxxflags.extend(rctx.attr.extra_cxxflags)

    extra_ldflags = [
        lib.format(
            include_prefix = include_prefix,
        )
        for lib in [
            "-B%workspace%/bin",
            "-B%workspace%/xbin",
            "-B%workspace%/lib",
            "-B%workspace%/{include_prefix}lib",
            "-B%workspace%/lib64",
            "-B%workspace%/{include_prefix}lib64",
            "-L%workspace%/lib",
            "-L%workspace%/{include_prefix}lib",
            "-L%workspace%/lib64",
            "-L%workspace%/{include_prefix}lib64",
        ]
    ]
    extra_ldflags.extend(rctx.attr.extra_ldflags)

    extra_asmflags = []
    extra_asmflags.extend([
        "-isystem{}".format(include)
        for include in c_builtin_includes
    ])
    extra_asmflags.extend([
        "-I{}".format(include)
        for include in rctx.attr.includes
    ])
    extra_asmflags.extend(rctx.attr.extra_asmflags)

    rctx.file("BUILD.bazel", _TOOLCHAIN_BUILD_FILE_CONTENT.format(
        cc_toolchain_config_bzl = str(Label("//cc/private/toolchain/gcc_repo:cc_toolchain_config.bzl")),
        binary_prefix = binary_prefix,
        include_prefix = include_prefix,
        cxx_builtin_include_directories = _format_builtins(builtin_include_directories),
        extra_cflags = _format_flags(extra_cflags),
        extra_cxxflags = _format_flags(extra_cxxflags),
        extra_ldflags = _format_flags(extra_ldflags),
        extra_asmflags = _format_flags(extra_asmflags),
        extra_enabled_features = [str(feature_label) for feature_label in rctx.attr.extra_enabled_features],
        extra_known_features = [str(feature_label) for feature_label in rctx.attr.extra_known_features],
        path_env = path_env,
        supports_param_files = 1 if rctx.attr.supports_param_files else 0,
        target_libc = rctx.attr.target_libc,
        target_system_name = "{}-linux-gnu".format(rctx.attr.target_arch),
    ))
    return rctx.repo_metadata(reproducible = True)

_FEATURE_ATTRS = {
    "binary_prefix": attr.string(
        doc = "An explicit prefix used by each binary in bin/. Defaults to detecting the prefix from the extracted toolchain.",
        default = AUTO_BINARY_PREFIX,
    ),
    "extra_cflags": attr.string_list(
        doc = "Extra flags for compiling C.",
        default = [],
    ),
    "extra_cxxflags": attr.string_list(
        doc = "Extra flags for compiling C++.",
        default = [],
    ),
    "extra_ldflags": attr.string_list(
        doc = "Extra flags for linking." +
              " %workspace% is rendered to the toolchain root path." +
              " See https://github.com/bazelbuild/bazel/blob/a48e246e/src/main/java/com/google/devtools/build/lib/rules/cpp/CcToolchainProviderHelper.java#L234-L254.",
        default = [],
    ),
    "extra_asmflags": attr.string_list(
        doc = "Extra flags for the assembly preprocessor.",
        default = [],
    ),
    "extra_enabled_features": attr.label_list(
        doc = ("Extra `cc_feature` features to add to this toolchain in an initially " +
               "enabled state. This attribute has limited integration with `cc_feature`, " +
               "and does not run additional correctness checks or handle things like `data` " +
               "files. This is only offered as a migration bridge for projects transitioning " +
               "to rule-based toolchain configurations, or sharing of simple argument sets " +
               "with older toolchains."),
        default = [],
    ),
    "extra_known_features": attr.label_list(
        doc = ("Extra `cc_feature` features to add to this toolchain in an initially " +
               "disabled state. This attribute has limited integration with `cc_feature`, " +
               "and does not run additional correctness checks or handle things like `data` " +
               "files. This is only offered as a migration bridge for projects transitioning " +
               "to rule-based toolchain configurations, or sharing of simple argument sets " +
               "with older toolchains."),
        default = [],
    ),
    "supports_param_files": attr.bool(
        doc = "Set `supports_param_files = 1` on the generated `cc_toolchain`," +
              " which lets Bazel pass linker arguments via an `@params` file." +
              " Enable this when link command lines for large targets overflow `ARG_MAX`" +
              " (e.g. `collect2: posix_spawn: Argument list too long`)." +
              " Off by default to preserve historical behavior.",
        default = False,
    ),
    "gcc_version": attr.string(
        doc = "The version of GCC.",
        mandatory = True,
    ),
    "gcc_versions": attr.string(
        mandatory = True,
        doc = "A JSON dictionary of GCC versions to their download URLs and SHA256 hashes." +
              " The structure is {<gcc_version>: {<target_arch>: {url: <url>, sha256: <sha256>}}}.",
    ),
    "host_arch": attr.string(
        doc = "The architecture the programs of the archive run on. E.g. x86_64.",
        mandatory = True,
        values = ["aarch64", "x86_64"],
    ),
    "includes": attr.string_list(
        doc = "Extra includes for compiling C and C++." +
              " %workspace% is rendered to the toolchain root path." +
              " See https://github.com/bazelbuild/bazel/blob/a48e246e/src/main/java/com/google/devtools/build/lib/rules/cpp/CcToolchainProviderHelper.java#L234-L254.",
        default = [],
    ),
    "target_arch": attr.string(
        doc = "The target architecture this toolchain produces. E.g. x86_64.",
        mandatory = True,
    ),
    "target_libc": attr.string(
        doc = "The libc name and version reported in the cc toolchain identity. E.g. glibc_2.28.",
        default = "local",
    ),
}

gcc_toolchain = repository_rule(
    _gcc_toolchain_impl,
    attrs = _FEATURE_ATTRS,
)

def _render_tool_paths(rctx, toolchain_root, binary_prefix):
    tool_paths = {}
    for name in ["ar", "as", "cpp", "g++", "gcc", "gcov", "ld", "nm", "objcopy", "objdump", "strip"]:
        link = paths.join("xbin", name)
        rctx.symlink("bin/{}{}".format(binary_prefix, name), link)
        tool_paths[name] = link
    path_env = "{root}/xbin:{root}/bin".format(root = toolchain_root)
    return tool_paths, path_env

ARCHS = struct(
    aarch64 = "aarch64",
    x86_64 = "x86_64",
)

_TOOLCHAIN_BUILD_FILE_CONTENT = """\
load("@rules_cc//cc:defs.bzl", "cc_toolchain", "cc_library")
load("//:tool_paths.bzl", "tool_paths")
load("{cc_toolchain_config_bzl}", "cc_toolchain_config")

package(default_visibility = ["//visibility:public"])

cc_toolchain(
    name = "_cc_toolchain",
    all_files = ":all_files",
    ar_files = ":ar_files",
    as_files = ":as_files",
    compiler_files = ":compiler_files",
    dwp_files = ":dwp_files",
    linker_files = ":linker_files",
    objcopy_files = ":objcopy_files",
    strip_files = ":strip_files",
    coverage_files = ":coverage_files",
    supports_param_files = {supports_param_files},
    dynamic_runtime_lib = ":dx_dynamic_runtime_lib",
    static_runtime_lib = ":dx_static_runtime_lib",
    toolchain_config = ":cc_toolchain_config",
    toolchain_identifier = "gcc-toolchain",
)

cc_toolchain_config(
    name = "cc_toolchain_config",
    cxx_builtin_include_directories = {cxx_builtin_include_directories},
    extra_cflags = {extra_cflags},
    extra_cxxflags = {extra_cxxflags},
    extra_ldflags = {extra_ldflags},
    extra_asmflags = {extra_asmflags},
    target_libc = "{target_libc}",
    target_system_name = "{target_system_name}",
    extra_enabled_features = {extra_enabled_features},
    extra_known_features = {extra_known_features},
    tool_paths = tool_paths,
    path_env = "{path_env}",
)

filegroup(
    name = "dx_dynamic_runtime_lib",
    srcs = glob(
        include = [
            "lib64/libstdc++.so.6",
            "lib64/libgcc_s.so.1",
            "*/lib64/libstdc++.so.6",
            "*/lib64/libgcc_s.so.1",
        ],
        allow_empty = True,
    ),
)

filegroup(
    name = "dx_static_runtime_lib",
    srcs = [],
)

filegroup(
    name = "all_files",
    srcs = [
        ":ar_files",
        ":as_files",
        ":compiler_files",
        ":coverage_files",
        ":dwp_files",
        ":linker_files",
        ":objcopy_files",
        ":strip_files",
    ],
)

filegroup(
    name = "compiler_files",
    srcs = [
        ":as_files",
        ":gcc",
        ":include",
    ],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "linker_files",
    srcs = [
        ":ar",
        ":gcc",
        ":lib",
        ":ld_files",
        ":lld_files",
    ],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "ld_files",
    srcs = [
        ":ld",
        ":ld.bfd",
        "xbin/ld",
    ],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "lld_files",
    srcs = glob(["**/lld", "**/ld.lld"], allow_empty = True),
    visibility = ["//visibility:public"],
)

filegroup(
    name = "include",
    srcs = glob([
        "lib/gcc/{include_prefix}*/include/**",
        "lib/gcc/{include_prefix}*/include-fixed/**",
        "{include_prefix}include/**",
        "sysroot/usr/include/**",

        "{include_prefix}include/c++/*/**",
        "include/c++/*/**",
    ], allow_empty=True),
    visibility = ["//visibility:public"],
)

filegroup(
    name = "lib",
    srcs = glob(
        include = [
            "**/*.so",
            "**/*.so.*",
            "**/*.a",
            "**/*.la",
            "**/*.o",
            "**/*.lo",
            "**/lib*/libsanitizer.spec",
        ],
        exclude = ["lib*/**/*python*/**"],
        allow_empty = True,
    ),
    visibility = ["//visibility:public"],
)

filegroup(
    name = "gcc",
    srcs = [
        "bin/{binary_prefix}cpp",
        "bin/{binary_prefix}g++",
        "bin/{binary_prefix}gcc",
        "xbin/cpp",
        "xbin/g++",
        "xbin/gcc",
    ] + glob([
        "**/libexec/gcc/**/cc1plus",
        "**/libexec/gcc/**/cc1",
        "**/libexec/gcc/**/collect2",
        "**/libexec/gcc/**/lto-wrapper",
        "**/libexec/gcc/**/lto1",
        "lib/libgmp.so*",
        "lib/libmpc.so*",
        "lib/libmpfr.so*",
    ], allow_empty=True),
    visibility = ["//visibility:public"],
)

# Binutils

filegroup(
    name = "ar_files",
    srcs = [
        ":ar",
        "xbin/ar",
    ],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "as_files",
    srcs = [
        ":as",
        "xbin/as",
        ":gcc",
        "xbin/gcc",
    ],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "dwp_files",
    srcs = [],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "objcopy_files",
    srcs = [
        ":objcopy",
        "xbin/objcopy",
    ],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "strip_files",
    srcs = [
        ":strip",
        "xbin/strip",
    ],
    visibility = ["//visibility:public"],
)

filegroup(
    name = "coverage_files",
    srcs = [
        ":gcov",
        "xbin/gcov",
    ],
    visibility = ["//visibility:public"],
)

[
    filegroup(
        name = bin,
        srcs = [
            "bin/{binary_prefix}" + bin,
        ],
        visibility = ["//visibility:public"],
    )
    for bin in [
        "ar",
        "as",
        "gcov",
        "ld",
        "ld.bfd",
        "nm",
        "objcopy",
        "objdump",
        "ranlib",
        "readelf",
        "strip",
    ]
]

cc_library(
    name = "libstdcxx",
    srcs = glob(
        include = ["**/libstdc++.so*"],
        exclude = ["**/*.py"],
    ),
    visibility = ["//visibility:public"],
)

cc_library(
    name = "libstdcxx_static",
    srcs = glob(["**/libstdc++.a"]),
    visibility = ["//visibility:public"],
)

filegroup(
    name = "libasan",
    srcs = glob([
        "**/lib*/libasan.so",
    ], allow_empty=True),
    visibility = ["//visibility:public"],
)

filegroup(
    name = "liblsan",
    srcs = glob([
        "**/lib*/liblsan.so",
    ], allow_empty=True),
    visibility = ["//visibility:public"],
)

filegroup(
    name = "libtsan",
    srcs = glob([
        "**/lib*/libtsan.so",
    ], allow_empty=True),
    visibility = ["//visibility:public"],
)

filegroup(
    name = "libubsan",
    srcs = glob([
        "**/lib*/libubsan.so",
    ], allow_empty=True),
    visibility = ["//visibility:public"],
)
"""
