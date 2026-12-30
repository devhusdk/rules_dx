"""Repository rule that fetches one pinned Android NDK."""

load(":archive.bzl", "ARCHIVE_ATTRS", "acquire_archive")

visibility(["//android/private/toolchain", "//android/tests"])

ANDROID_NDK_CLANG_VERSION = "18"

NDK_TRIPLES = ["aarch64-linux-android", "x86_64-linux-android"]

NDK_RUNTIME_LIBS = {
    "linux_arm64": ["bin/llvm"],
    "linux_x86_64": ["lib/libxml2.so.2"],
    "macos_arm64": ["lib/libc++.dylib", "lib/libxml2.2.dylib"],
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

def _ndk_build(anchor, host, prebuilt, suffix):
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

def _replace_with_llvm(ctx):
    """Swaps the archive's x86_64 compiler programs and builtin headers for LLVM's, keeping its sysroot and clang runtimes."""
    ctx.watch(ctx.attr.llvm)
    prebuilt = "extracted/" + ctx.attr.prebuilt
    llvm = str(ctx.path(ctx.attr.llvm))
    ctx.download(url = "file:///" + llvm.removeprefix("/"), output = prebuilt + "/bin/llvm", executable = True)
    for tool in _NDK_TOOLS.values():
        ctx.delete(prebuilt + "/bin/" + tool)
        ctx.symlink(prebuilt + "/bin/llvm", prebuilt + "/bin/" + tool)
    versions = ctx.path(ctx.attr.llvm).dirname.dirname.get_child("lib").get_child("clang").readdir()
    if len(versions) != 1:
        fail("android: the LLVM archive holds %d clang versions, not one" % len(versions))
    headers = "%s/lib/clang/%s/include" % (prebuilt, ANDROID_NDK_CLANG_VERSION)
    ctx.delete(headers)
    ctx.symlink(versions[0].get_child("include"), headers)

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

def _android_ndk_repo_impl(ctx):
    acquire_archive(ctx, lambda anchor: _ndk_build(anchor, ctx.attr.host, ctx.attr.prebuilt, ctx.attr.exe_suffix))
    if ctx.attr.llvm:
        _replace_with_llvm(ctx)
    _delete_unused_ndk(ctx)
    return ctx.repo_metadata(reproducible = True)

android_ndk_repo = repository_rule(
    implementation = _android_ndk_repo_impl,
    attrs = ARCHIVE_ATTRS | {
        "host": attr.string(
            doc = "Execution platform the NDK archive is built for.",
            mandatory = True,
            values = sorted(NDK_RUNTIME_LIBS.keys()),
        ),
        "llvm": attr.label(doc = "LLVM multicall binary replacing the archive's programs and builtin headers, for a host Google ships no NDK for."),
        "prebuilt": attr.string(doc = "Directory of the host's LLVM prebuilt inside the NDK.", mandatory = True),
    },
)
