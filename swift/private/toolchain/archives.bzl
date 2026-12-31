"""The repository rule that downloads the swift.org Linux toolchain of one cell."""

load("//core:fetch.bzl", "fetch_pinned")

visibility("private")

_SWIFT_LINUX_BUILD = """package(default_visibility = ["//visibility:public"])

exports_files(
    [".swift-version"] + glob(
        [
            "usr/bin/*",
            "usr/lib/clang/*/lib/linux/*.a",
            "usr/lib/swift/linux/*.so*",
        ],
    ),
)

filegroup(
    name = "files",
    srcs = glob(
        include = ["**/*"],
        exclude = ["BUILD.bazel"],
    ),
)

filegroup(
    name = "swift_tool_inputs",
    srcs = glob(
        [
            "usr/lib/swift/**",
            "usr/bin/swift",
            "usr/bin/swift-driver",
            "usr/bin/swift-frontend",
        ],
    ),
)

filegroup(
    name = "swift_target_inputs",
    srcs = glob(
        ["usr/lib/swift/**"],
        exclude = ["usr/lib/swift/host/**"],
    ),
)

filegroup(
    name = "linux_dynamic_runtime",
    srcs = {dynamic_runtime},
)

filegroup(
    name = "linux_static_runtime",
    srcs = glob([
        "usr/lib/swift/linux/*.a",
        "usr/lib/swift_static/linux/*.a",
        "usr/lib/swift_static/linux/*.lnk",
        "usr/lib/swift_static/linux/*/*.o",
    ]),
)
"""

_DYNAMIC_RUNTIME = 'glob(["usr/lib/swift/linux/*.so*"])'

SWIFT_LINUX_CPUS = {"linux_arm64": "aarch64", "linux_x86_64": "x86_64"}

SWIFT_DRIVER_TOOLS = ["swift-autolink-extract", "swift-symbolgraph-extract", "swiftc"]

SWIFT_LINUX_TOOLS = ["ld", "llvm-cov", "llvm-objdump", "llvm-profdata", "swift"] + SWIFT_DRIVER_TOOLS

_TARGET_ONLY_DELETED = ["usr/bin", "usr/include", "usr/lib/swift/host", "usr/libexec", "usr/local", "usr/share"]

_TARGET_LIB_DIRS = ["clang", "swift", "swift_static"]

_EMBEDDED = "usr/lib/swift/embedded"

_UNUSED_PREFIXES = (
    "usr/bin/clangd",
    "usr/bin/lldb",
    "usr/bin/repl_swift",
    "usr/bin/sourcekit-lsp",
    "usr/bin/swift-build-sdk-interfaces",
    "usr/bin/wasmkit",
    "usr/lib/libLTO.",
    "usr/lib/libSwiftSourceKit",
    "usr/lib/liblldb.",
    "usr/lib/libsourcekitd",
    "usr/lib/swift/FrameworkABIBaseline",
    "usr/local/lib/python",
    "usr/share/sourcekit-lsp",
)

def swift_linux_unused(paths):
    """Returns the paths of LLDB, which needs a Python the archive does not hold, of the editor servers, of the Apple-only tools and data, of the WebAssembly runtime, and of the embedded standard library for other systems."""
    return [
        path
        for path in paths
        if path.startswith(_UNUSED_PREFIXES) or (path.startswith(_EMBEDDED + "/") and path.rpartition("/")[2].count("-") > 1 and "-linux-" not in path)
    ]

def _children(repository_ctx, directory):
    return [directory + "/" + entry.basename for entry in repository_ctx.path(directory).readdir()]

def _delete_unused(repository_ctx, target_only):
    embedded = _children(repository_ctx, _EMBEDDED)
    paths = embedded + _children(repository_ctx, "usr/lib/swift") + [
        path
        for module in embedded
        if module.endswith(".swiftmodule")
        for path in _children(repository_ctx, module)
    ]
    if not target_only:
        for directory in ["usr/bin", "usr/lib", "usr/local/lib", "usr/share"]:
            paths.extend(_children(repository_ctx, directory))
    for path in swift_linux_unused(paths):
        repository_ctx.delete(path)

_TARGET_ONLY_STUBS = SWIFT_LINUX_TOOLS + ["swift-driver", "swift-format", "swift-frontend"]

def swift_target_only_stub(tool, cell):
    """Returns the script that stands in for one tool of a target-only repository and names why it cannot run."""
    return "#!/bin/sh\necho '{tool}: the Swift toolchain of {cell} holds only its target runtime on this host, which cannot run its tools; run this action on a {cell} host.' >&2\nexit 1\n".format(
        tool = tool,
        cell = cell,
    )

SWIFT_HOST_LIBS = [
    "libbrotlicommon.so.1",
    "libbrotlidec.so.1",
    "libbsd.so.0",
    "libcom_err.so.2",
    "libcrypto.so.3",
    "libcurl.so.4",
    "libedit.so.2",
    "libffi.so.8",
    "libgcc_s.so.1",
    "libgmp.so.10",
    "libgnutls.so.30",
    "libgssapi_krb5.so.2",
    "libhogweed.so.6",
    "libicudata.so.70",
    "libicuuc.so.70",
    "libidn2.so.0",
    "libk5crypto.so.3",
    "libkeyutils.so.1",
    "libkrb5.so.3",
    "libkrb5support.so.0",
    "liblber-2.5.so.0",
    "libldap-2.5.so.0",
    "liblzma.so.5",
    "libmd.so.0",
    "libncurses.so.6",
    "libnettle.so.8",
    "libnghttp2.so.14",
    "libp11-kit.so.0",
    "libpsl.so.5",
    "librtmp.so.1",
    "libsasl2.so.2",
    "libsqlite3.so.0",
    "libssh.so.4",
    "libssl.so.3",
    "libstdc++.so.6",
    "libtasn1.so.6",
    "libtinfo.so.6",
    "libunistring.so.2",
    "libuuid.so.1",
    "libxml2.so.2",
    "libz.so.1",
    "libzstd.so.1",
]

def swift_linux_impl(repository_ctx):
    """Unpacks the toolchain, whose tools load the host libraries from their own folder. It looks them up first, so a library repository that fails to fetch costs no download or extraction."""
    target_only = repository_ctx.attr.target_only
    host_libs = None
    if not target_only:
        host_libs = repository_ctx.path(repository_ctx.attr.libs.same_package_label("BUILD.bazel")).dirname.get_child("host_libs")
        for lib in SWIFT_HOST_LIBS:
            repository_ctx.watch(host_libs.get_child(lib))
    version = repository_ctx.attr.version
    prefix = "swift-{}-RELEASE-ubuntu22.04{}".format(version, "-aarch64" if repository_ctx.attr.cell == "linux_arm64" else "")
    fetch_pinned(
        repository_ctx,
        urls = repository_ctx.attr.urls,
        sha256 = repository_ctx.attr.sha256,
        strip_prefix = prefix,
        canonical_id = "swift-linux-" + version + "-" + repository_ctx.attr.cell,
    )
    if target_only:
        for path in _TARGET_ONLY_DELETED:
            repository_ctx.delete(path)
        for entry in repository_ctx.path("usr/lib").readdir():
            if entry.basename not in _TARGET_LIB_DIRS:
                repository_ctx.delete(entry)
        for tool in _TARGET_ONLY_STUBS:
            repository_ctx.file("usr/bin/" + tool, swift_target_only_stub(tool, repository_ctx.attr.cell), executable = True)
    elif not repository_ctx.path("usr/bin/llvm-strip").exists:
        repository_ctx.symlink("usr/bin/llvm-objcopy", "usr/bin/llvm-strip")
    _delete_unused(repository_ctx, target_only)
    dynamic_runtime = _DYNAMIC_RUNTIME
    if target_only:
        dynamic_runtime += ' + ["@dx_swift_libs_linux_{}//:host_libs"]'.format(SWIFT_LINUX_CPUS[repository_ctx.attr.cell])
    else:
        for lib in SWIFT_HOST_LIBS:
            repository_ctx.copy(host_libs.get_child(lib), "usr/lib/swift/linux/" + lib, watch_src = "no")
            repository_ctx.symlink("usr/lib/swift/linux/" + lib, "usr/lib/" + lib)
    if not repository_ctx.path("usr/bin/ld").exists:
        repository_ctx.symlink("usr/bin/ld.lld", "usr/bin/ld")
    repository_ctx.file(".swift-version", version + "\n")
    repository_ctx.file("BUILD.bazel", _SWIFT_LINUX_BUILD.format(dynamic_runtime = dynamic_runtime))
    return repository_ctx.repo_metadata(reproducible = True)

swift_linux_repo = repository_rule(
    implementation = swift_linux_impl,
    attrs = {
        "cell": attr.string(mandatory = True, values = ["linux_arm64", "linux_x86_64"]),
        "libs": attr.label(mandatory = True, doc = "A file of the libraries repository whose `host_libs` are copied in for the tools to load, unless the toolchain is target-only."),
        "sha256": attr.string(mandatory = True),
        "target_only": attr.bool(doc = "Keeps only the runtime, modules and clang resources a build for this cell reads, for a host that cannot run the cell's tools; each tool is a script that fails naming that cause."),
        "urls": attr.string_list(mandatory = True),
        "version": attr.string(mandatory = True),
    },
    doc = "The sha256-pinned swift.org Ubuntu 22.04 toolchain, with the host libraries of its sysroot; target-only and without them on a host of another cell.",
)
