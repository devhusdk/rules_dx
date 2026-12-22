"""Repository rules that download and unpack one pinned Android SDK archive."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:host.bzl", "host_cell")

visibility(["//android/private/toolchain", "//android/tests"])

ANDROID_NDK_CLANG_VERSION = "18"

NDK_TRIPLES = ["aarch64-linux-android", "x86_64-linux-android"]

BUILD_TOOLS_LIBS = {
    "linux_x86_64": ["lib64/libc++.so", "lib64/libc++.so.1"],
    "macos_arm64": ["lib64/libc++.dylib"],
    "windows_x86_64": [],
}

PLATFORM_TOOLS_LIBS = {
    "linux_x86_64": [],
    "macos_arm64": [],
    "windows_x86_64": ["AdbWinApi.dll", "AdbWinUsbApi.dll"],
}

NDK_RUNTIME_LIBS = {
    "linux_x86_64": ["lib/libxml2.so.2"],
    "macos_arm64": ["lib/libc++.dylib", "lib/libxml2.2.dylib"],
    "macos_x86_64": ["lib/libc++.dylib", "lib/libxml2.2.dylib"],
    "windows_arm64": ["bin/libwinpthread-1.dll", "bin/libxml2.dll"],
    "windows_x86_64": ["bin/libwinpthread-1.dll", "bin/libxml2.dll"],
}

_NDK_TOOLS = {
    "clang": "clang",
    "ld_lld": "ld.lld",
    "llvm_ar": "llvm-ar",
    "llvm_readelf": "llvm-readelf",
    "llvm_strip": "llvm-strip",
}

def _ndk_tools(prebuilt, suffix):
    return {name: "%s/bin/%s%s" % (prebuilt, tool, suffix) for name, tool in _NDK_TOOLS.items()}

def _ndk_runtime_libs(prebuilt, host):
    return ["%s/%s" % (prebuilt, lib) for lib in NDK_RUNTIME_LIBS[host]]

def _ndk_headers(prebuilt):
    return ["%s/lib/clang/%s/include" % (prebuilt, ANDROID_NDK_CLANG_VERSION), prebuilt + "/sysroot/usr/include"]

def _ndk_sanitizer_lists(prebuilt):
    return "%s/lib/clang/%s/share" % (prebuilt, ANDROID_NDK_CLANG_VERSION)

def _ndk_clang_runtimes(prebuilt):
    return "%s/lib/clang/%s/lib/linux" % (prebuilt, ANDROID_NDK_CLANG_VERSION)

def _ndk_libraries(prebuilt, triple):
    return "%s/sysroot/usr/lib/%s" % (prebuilt, triple)

def ndk_kept(host, prebuilt, suffix, clang_runtimes):
    """Returns the paths under one host's prebuilt that its toolchain reads, given the names in clang's runtime directory."""
    cpus = [triple.split("-")[0] for triple in NDK_TRIPLES]
    return (
        _ndk_tools(prebuilt, suffix).values() +
        _ndk_runtime_libs(prebuilt, host) +
        _ndk_headers(prebuilt) +
        [_ndk_sanitizer_lists(prebuilt)] +
        [_ndk_libraries(prebuilt, triple) for triple in NDK_TRIPLES] +
        [
            _ndk_clang_runtimes(prebuilt) + "/" + name
            for name in clang_runtimes
            if any([name == cpu or "-%s-android" % cpu in name for cpu in cpus])
        ]
    )

def ndk_toolchain_build(root, host, prebuilt, suffix):
    """Returns the filegroups a cc toolchain needs from one host's NDK unpacked under root."""
    prebuilt = root + "/" + prebuilt
    lines = []
    for name, tool in _ndk_tools(prebuilt, suffix).items():
        lines.extend([
            "filegroup(",
            '    name = "%s",' % name,
            '    srcs = ["%s"],' % tool,
            '    data = [":runtime_libs"],',
            '    visibility = ["//visibility:public"],',
            ")",
            "",
        ])
    lines.extend([
        "filegroup(",
        '    name = "runtime_libs",',
        "    srcs = [%s]," % ", ".join(['"%s"' % lib for lib in _ndk_runtime_libs(prebuilt, host)]),
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])
    lines.extend([
        "filegroup(",
        '    name = "compiler_files",',
        "    srcs = glob([",
    ] + ['        "%s/**",' % directory for directory in _ndk_headers(prebuilt) + [_ndk_sanitizer_lists(prebuilt)]] + [
        "    ]),",
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])
    for triple in NDK_TRIPLES:
        lines.extend([
            "filegroup(",
            '    name = "linker_files_%s",' % triple,
            "    srcs = glob([",
            '        "%s/**",' % _ndk_clang_runtimes(prebuilt),
            '        "%s/**",' % _ndk_sanitizer_lists(prebuilt),
            '        "%s/**",' % _ndk_libraries(prebuilt, triple),
            "    ]),",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
        ])
    return "\n".join(lines)

def ndk_build(anchor, host, prebuilt, suffix):
    """Returns the BUILD file exposing one host's acquired NDK anchor."""
    return "\n".join([
        "filegroup(",
        '    name = "ndk",',
        '    srcs = glob(["extracted/**"]),',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "ndk_anchor",',
        '    srcs = ["extracted/%s"],' % anchor,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        ndk_toolchain_build("extracted", host, prebuilt, suffix),
    ])

def _tool_lines(name, path, data):
    """Returns one filegroup exposing a tool and the files it loads."""
    lines = [
        "filegroup(",
        '    name = "%s",' % name,
        '    srcs = ["extracted/%s"],' % path,
    ]
    if len(data) > 0:
        lines.append("    data = [")
        lines.extend(['        "extracted/%s",' % lib for lib in data])
        lines.append("    ],")
    lines.extend([
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])
    return lines

def build_tools_build(anchor, host, suffix):
    """Returns the BUILD file exposing one host's acquired build-tools archive."""
    lines = []
    for name in ["zipalign", "aapt", "dexdump"]:
        lines.extend(_tool_lines(name, name + suffix, BUILD_TOOLS_LIBS[host]))
    lines.extend(_tool_lines("apksigner_jar", "lib/apksigner.jar", []))
    lines.extend(_tool_lines("build_tools_anchor", anchor, []))
    return "\n".join(lines)

def platform_build(anchor):
    """Returns the BUILD file exposing one acquired platform."""
    return "\n".join([
        "filegroup(",
        '    name = "android_jar",',
        '    srcs = ["extracted/android.jar"],',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "platform_anchor",',
        '    srcs = ["extracted/%s"],' % anchor,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

def platform_tools_build(anchor, host, suffix):
    """Returns the BUILD file exposing one host's acquired platform-tools archive."""
    lines = _tool_lines("adb", "adb" + suffix, PLATFORM_TOOLS_LIBS[host])
    lines.extend(_tool_lines("platform_tools_anchor", anchor, []))
    return "\n".join(lines)

def emulator_build(anchor, suffix):
    """Returns the BUILD file exposing one host's acquired emulator archive."""
    return "\n".join([
        "filegroup(",
        '    name = "emulator",',
        '    srcs = ["extracted/emulator%s"],' % suffix,
        '    data = glob(["extracted/**"]),',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "emulator_anchor",',
        '    srcs = ["extracted/%s"],' % anchor,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

def _acquire(ctx, build):
    """Downloads, verifies, and extracts one pinned archive."""
    if ctx.attr.license_error != "":
        fail(ctx.attr.license_error)
    fetch_pinned(
        ctx,
        urls = ctx.attr.url,
        sha256 = ctx.attr.sha256,
        canonical_id = ctx.attr.canonical_id,
        output = "extracted",
        strip_prefix = ctx.attr.directory,
    )
    if not ctx.path("extracted/" + ctx.attr.anchor).exists:
        fail("android: '" + ctx.attr.archive + "' holds no '" + ctx.attr.anchor + "'")
    ctx.file("BUILD.bazel", build(ctx.attr.anchor))
    return ctx.repo_metadata(reproducible = True)

def _parents(paths):
    return {"/".join(parts[:depth]): True for parts in [path.split("/") for path in paths] for depth in range(1, len(parts))}.keys()

def _delete_unused_ndk(ctx):
    prebuilt = "extracted/" + ctx.attr.prebuilt
    runtimes = [entry.basename for entry in ctx.path(_ndk_clang_runtimes(prebuilt)).readdir()]
    link_targets = [
        "%s/bin/%s" % (prebuilt, ctx.path(tool).realpath.basename)
        for tool in _ndk_tools(prebuilt, ctx.attr.exe_suffix).values()
    ]
    notices = ["extracted/NOTICE", "extracted/NOTICE.toolchain"]
    kept = ["extracted/" + ctx.attr.anchor] + notices + link_targets + ndk_kept(ctx.attr.host, prebuilt, ctx.attr.exe_suffix, runtimes)
    parents = _parents(kept)
    for parent in parents:
        for entry in ctx.path(parent).readdir():
            path = parent + "/" + entry.basename
            if path not in kept and path not in parents:
                ctx.delete(path)

def acquire_ndk(ctx):
    """Downloads, verifies, and extracts one pinned NDK archive, and keeps the files its toolchain reads."""
    metadata = _acquire(ctx, lambda anchor: ndk_build(anchor, ctx.attr.host, ctx.attr.prebuilt, ctx.attr.exe_suffix))
    _delete_unused_ndk(ctx)
    return metadata

def acquire_build_tools(ctx):
    """Downloads, verifies, and extracts one pinned build-tools archive."""
    return _acquire(ctx, lambda anchor: build_tools_build(anchor, ctx.attr.host, ctx.attr.exe_suffix))

def acquire_platform(ctx):
    """Downloads, verifies, and extracts one pinned platform archive."""
    return _acquire(ctx, platform_build)

def acquire_platform_tools(ctx):
    """Downloads, verifies, and extracts one pinned platform-tools archive."""
    return _acquire(ctx, lambda anchor: platform_tools_build(anchor, ctx.attr.host, ctx.attr.exe_suffix))

def acquire_emulator(ctx):
    """Downloads, verifies, and extracts one pinned emulator archive."""
    return _acquire(ctx, lambda anchor: emulator_build(anchor, ctx.attr.exe_suffix))

NDK_REPOSITORY_ATTRS = {
    "anchor": attr.string(
        doc = "Path inside the extracted archive that must exist.",
        mandatory = True,
    ),
    "archive": attr.string(
        doc = "Archive file name, reported when the anchor is missing.",
        mandatory = True,
    ),
    "canonical_id": attr.string(
        doc = "Stable cache identity for the downloaded archive.",
        mandatory = True,
    ),
    "directory": attr.string(
        doc = "Top-level directory stripped when extracting the archive.",
        mandatory = True,
    ),
    "exe_suffix": attr.string(doc = "Suffix of the executables in the archive.", values = ["", ".exe"]),
    "license_error": attr.string(doc = "Failure raised when the archive is fetched without its license accepted."),
    "sha256": attr.string(doc = "Expected SHA-256 of the downloaded archive.", mandatory = True),
    "url": attr.string(doc = "Download URL of the archive.", mandatory = True),
}

android_ndk_repo = repository_rule(
    implementation = acquire_ndk,
    attrs = NDK_REPOSITORY_ATTRS | {
        "host": attr.string(
            doc = "Execution platform the NDK archive is built for.",
            mandatory = True,
            values = sorted(NDK_RUNTIME_LIBS.keys()),
        ),
        "prebuilt": attr.string(doc = "Directory of the host's LLVM prebuilt inside the NDK.", mandatory = True),
    },
)

android_build_tools_repo = repository_rule(
    implementation = acquire_build_tools,
    attrs = NDK_REPOSITORY_ATTRS | {
        "host": attr.string(
            doc = "Host the build-tools archive is built for.",
            mandatory = True,
            values = sorted(BUILD_TOOLS_LIBS.keys()),
        ),
    },
)

android_platform_repo = repository_rule(
    implementation = acquire_platform,
    attrs = NDK_REPOSITORY_ATTRS,
)

android_platform_tools_repo = repository_rule(
    implementation = acquire_platform_tools,
    attrs = NDK_REPOSITORY_ATTRS | {
        "host": attr.string(
            doc = "Host the platform-tools archive is built for.",
            mandatory = True,
            values = sorted(PLATFORM_TOOLS_LIBS.keys()),
        ),
    },
)

android_emulator_repo = repository_rule(
    implementation = acquire_emulator,
    attrs = NDK_REPOSITORY_ATTRS | {
        "host": attr.string(
            doc = "Host the emulator archive is built for.",
            mandatory = True,
        ),
    },
)

def _android_app_sdk_repo_impl(ctx):
    dirs = json.decode(ctx.attr.host_dirs.get(host_cell(ctx), "{}"))
    if len(dirs) == 0:
        ctx.template("BUILD.bazel", Label("@rules_android//rules/android_sdk_repository:empty.template.bzl"))
        return ctx.repo_metadata(reproducible = True)
    if ctx.attr.license_error != "":
        fail(ctx.attr.license_error)
    for dest, fields in dirs.items():
        fetch_pinned(
            ctx,
            urls = fields[0],
            sha256 = fields[1],
            canonical_id = fields[2],
            output = dest,
            strip_prefix = fields[3],
        )
    ctx.copy(Label("@rules_android//rules/android_sdk_repository:helper.bzl"), "helper.bzl", executable = False)
    substitutions = dict(ctx.attr.substitutions)
    substitutions["__repository_name__"] = ctx.name
    ctx.template("BUILD.bazel", Label("@rules_android//rules/android_sdk_repository:template.bzl"), substitutions = substitutions)
    return ctx.repo_metadata(reproducible = True)

android_app_sdk_repo = repository_rule(
    implementation = _android_app_sdk_repo_impl,
    attrs = {
        "host_dirs": attr.string_dict(
            doc = "Host cell to a JSON map of directory under the SDK root to [url, sha256, canonical_id, strip_prefix].",
        ),
        "license_error": attr.string(doc = "Failure raised when the SDK is fetched without its license accepted."),
        "substitutions": attr.string_dict(doc = "Keys rules_android's SDK BUILD template takes."),
    },
)
