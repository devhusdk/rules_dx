"""The repository rule that downloads the swift.org Linux toolchain of one cell."""

load("//core:fetch.bzl", "fetch_pinned")

_SWIFT_LINUX_BUILD = """package(default_visibility = ["//visibility:public"])

exports_files(
    [".swift-version"] + {tools} + glob(
        [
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
    srcs = glob(["usr/lib/swift/**"]) + {driver},
)

filegroup(
    name = "linux_dynamic_runtime",
    srcs = glob(["usr/lib/swift/linux/*.so*"]),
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

SWIFT_LINUX_TOOLS = [
    "ld",
    "llvm-cov",
    "llvm-objdump",
    "llvm-profdata",
    "swift",
    "swift-autolink-extract",
    "swift-symbolgraph-extract",
    "swiftc",
]

_TARGET_ONLY_DELETED = ["usr/bin", "usr/include", "usr/lib/swift/host", "usr/libexec", "usr/local", "usr/share"]

_TARGET_LIB_DIRS = ["clang", "swift", "swift_static"]

def swift_linux_build(target_only):
    """Returns the BUILD file of the Linux toolchain repository; a target-only repository declares its tools without their files."""
    if target_only:
        tools, driver = repr(["usr/bin/" + tool for tool in SWIFT_LINUX_TOOLS]), "[]"
    else:
        tools, driver = 'glob(["usr/bin/*"])', 'glob(["usr/bin/swift", "usr/bin/swift-driver", "usr/bin/swift-frontend"])'
    return _SWIFT_LINUX_BUILD.replace("{tools}", tools).replace("{driver}", driver)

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

def _swift_linux_impl(repository_ctx):
    version = repository_ctx.attr.version
    prefix = "swift-{}-RELEASE-ubuntu22.04{}".format(version, "-aarch64" if repository_ctx.attr.cell == "linux_arm64" else "")
    fetch_pinned(
        repository_ctx,
        urls = repository_ctx.attr.urls,
        sha256 = repository_ctx.attr.sha256,
        strip_prefix = prefix,
        canonical_id = "swift-linux-" + version + "-" + repository_ctx.attr.cell,
    )
    target_only = repository_ctx.attr.target_only
    if target_only:
        for path in _TARGET_ONLY_DELETED:
            repository_ctx.delete(path)
        for entry in repository_ctx.path("usr/lib").readdir():
            if entry.basename not in _TARGET_LIB_DIRS:
                repository_ctx.delete(entry)
    elif not repository_ctx.path("usr/bin/llvm-strip").exists:
        repository_ctx.symlink("usr/bin/llvm-objcopy", "usr/bin/llvm-strip")
    host_libs = repository_ctx.path(repository_ctx.attr.libs.same_package_label("BUILD.bazel")).dirname.get_child("host_libs")
    for lib in SWIFT_HOST_LIBS:
        repository_ctx.copy(host_libs.get_child(lib), "usr/lib/swift/linux/" + lib, watch_src = "yes")
        if not target_only:
            repository_ctx.symlink("usr/lib/swift/linux/" + lib, "usr/lib/" + lib)
    if not target_only and not repository_ctx.path("usr/bin/ld").exists:
        repository_ctx.symlink("usr/bin/ld.lld", "usr/bin/ld")
    repository_ctx.file(".swift-version", version + "\n")
    repository_ctx.file("BUILD.bazel", swift_linux_build(target_only))
    return repository_ctx.repo_metadata(reproducible = True)

swift_linux_repo = repository_rule(
    implementation = _swift_linux_impl,
    attrs = {
        "cell": attr.string(mandatory = True, values = ["linux_arm64", "linux_x86_64"]),
        "libs": attr.label(mandatory = True, doc = "A file of the libraries repository whose `host_libs` are copied in for the tools to load."),
        "sha256": attr.string(mandatory = True),
        "target_only": attr.bool(doc = "Keeps only the runtime, modules and clang resources a build for this cell reads, for a Linux host of the other cpu that cannot run the cell's tools."),
        "urls": attr.string_list(mandatory = True),
        "version": attr.string(mandatory = True),
    },
    doc = "The sha256-pinned swift.org Ubuntu 22.04 toolchain, with the host libraries of its sysroot; target-only on a Linux host of the other cpu.",
)
