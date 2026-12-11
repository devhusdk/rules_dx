"""Repository rules for the Swift Linux toolchain and the stub of the Windows one."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:host.bzl", "host_cell")

SWIFT_LINUX_CPUS = ["aarch64", "x86_64"]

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

_HOST_LIBS = [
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

_TOOL_ONLY_LIBS = [
    "libgcc_s.so.1",
    "libstdc++.so.6",
]

_LINK_LIBS = {
    "libcurl.so": "usr/lib/{triple}/libcurl.so.4",
    "libgcc_eh.a": "usr/lib/gcc/{triple}/11/libgcc_eh.a",
    "libstdc++.a": "usr/lib/gcc/{triple}/11/libstdc++.a",
    "libxml2.so": "usr/lib/{triple}/libxml2.so.2",
}

_SWIFT_LIBS_BUILD = """package(default_visibility = ["//visibility:public"])

exports_files({files})

filegroup(
    name = "host_libs",
    srcs = {host_libs},
)

filegroup(
    name = "runtime_libs",
    testonly = True,
    srcs = {runtime_libs},
)
"""

_SYSROOT_ALIAS = """
alias(
    name = "sysroot",
    actual = {actual},
)
"""

_SYSROOT_STUB = """
filegroup(
    name = "sysroot",
    srcs = [],
)
"""

def swift_libs_build(sysroot):
    """Returns the BUILD file of the libraries repository, with a stub sysroot when `sysroot` is None."""
    host_libs = ["host_libs/" + lib for lib in _HOST_LIBS]
    build = _SWIFT_LIBS_BUILD.format(
        files = repr(host_libs + ["link_libs/" + name for name in sorted(_LINK_LIBS)]),
        host_libs = repr(host_libs),
        runtime_libs = repr(["host_libs/" + lib for lib in _HOST_LIBS if lib not in _TOOL_ONLY_LIBS]),
    )
    if sysroot == None:
        return build + _SYSROOT_STUB
    return build + _SYSROOT_ALIAS.format(actual = repr(str(sysroot)))

_PATCHELF = "_patchelf"

def _fetch_pinned_tool(repository_ctx, cells, cell, output):
    """Downloads the cell's pin of a dx_pins tool into output and returns the path of its binary."""
    pin = json.decode(cells)[cell]
    fetch_pinned(repository_ctx, urls = pin["urls"], sha256 = pin["sha256"], output = output, strip_prefix = pin.get("strip_prefix", ""))
    return repository_ctx.path(output + "/" + pin["binary"])

def _linux_host(repository_ctx):
    return host_cell(repository_ctx).startswith("linux_")

def _swift_libs_linux_impl(repository_ctx):
    if not _linux_host(repository_ctx):
        repository_ctx.file("BUILD.bazel", swift_libs_build(None))
        return repository_ctx.repo_metadata(reproducible = True)
    triple = repository_ctx.attr.triple
    sysroot = repository_ctx.path(repository_ctx.attr.sysroot.same_package_label("REPO.bazel")).dirname
    patchelf = _fetch_pinned_tool(repository_ctx, repository_ctx.attr.patchelf, host_cell(repository_ctx), _PATCHELF)
    for lib in _HOST_LIBS:
        candidates = [sysroot.get_child(d).get_child(lib) for d in ["lib/" + triple, "usr/lib/" + triple]]
        found = [c for c in candidates if c.exists]
        if not found:
            fail("{} is in neither lib/{} nor usr/lib/{} of the sysroot".format(lib, triple, triple))
        out = "host_libs/" + lib
        repository_ctx.file(out, "")
        result = repository_ctx.execute([patchelf, "--set-rpath", "$ORIGIN", "--output", repository_ctx.path(out), found[0].realpath])
        if result.return_code != 0:
            fail("patchelf {} failed ({}):\n{}\n{}".format(lib, result.return_code, result.stdout, result.stderr))
    for name, path in _LINK_LIBS.items():
        repository_ctx.copy(sysroot.get_child(path.format(triple = triple)), "link_libs/" + name, executable = False)
    repository_ctx.delete(_PATCHELF)
    repository_ctx.file("BUILD.bazel", swift_libs_build(repository_ctx.attr.sysroot))
    return repository_ctx.repo_metadata(reproducible = True)

swift_libs_linux_repo = repository_rule(
    implementation = _swift_libs_linux_impl,
    attrs = {
        "sysroot": attr.label(mandatory = True, doc = "The files of the Ubuntu sysroot the libraries come from."),
        "patchelf": attr.string(mandatory = True, doc = "JSON of the patchelf pins by host cell; the repository downloads its own patchelf."),
        "triple": attr.string(mandatory = True, values = ["aarch64-linux-gnu", "x86_64-linux-gnu"]),
    },
    doc = "The sysroot libraries the Swift tools load and Swift binaries link, stubbed on non-Linux hosts.",
)

_SWIFT_LINUX_STUB_TOOLS = [
    "ld",
    "llvm-cov",
    "llvm-objdump",
    "llvm-profdata",
    "swift",
    "swift-autolink-extract",
    "swift-symbolgraph-extract",
    "swiftc",
]

_SWIFT_LINUX_STUB_RUNTIMES = ["asan", "asan_static", "fuzzer", "profile"]

def swift_linux_stub_filegroups(cpu):
    """Returns the sources of each filegroup of the Linux toolchain repository on a non-Linux host."""
    files = [".swift-version"] + ["usr/bin/" + tool for tool in _SWIFT_LINUX_STUB_TOOLS] + [
        "usr/lib/clang/21/lib/linux/libclang_rt.{}-{}.a".format(runtime, cpu)
        for runtime in _SWIFT_LINUX_STUB_RUNTIMES
    ]
    return {
        "files": files,
        "linux_dynamic_runtime": [],
        "linux_static_runtime": files,
        "swift_tool_inputs": files,
    }

def swift_linux_stub_build(cpu):
    """Returns the BUILD file of the Linux toolchain repository on a non-Linux host."""
    filegroups = swift_linux_stub_filegroups(cpu)
    return "\n".join(
        ['package(default_visibility = ["//visibility:public"])', "", "exports_files({})".format(repr(filegroups["files"]))] + [
            "\nfilegroup(\n    name = {},\n    srcs = {},\n)".format(repr(name), repr(srcs))
            for name, srcs in filegroups.items()
        ],
    ) + "\n"

def _swift_linux_impl(repository_ctx):
    version = repository_ctx.attr.version
    if not _linux_host(repository_ctx):
        repository_ctx.file(".swift-version", version + "\n")
        repository_ctx.file("BUILD.bazel", swift_linux_stub_build("aarch64" if repository_ctx.attr.cell == "linux_arm64" else "x86_64"))
        return repository_ctx.repo_metadata(reproducible = True)
    prefix = "swift-{}-RELEASE-ubuntu22.04{}".format(version, "-aarch64" if repository_ctx.attr.cell == "linux_arm64" else "")
    fetch_pinned(
        repository_ctx,
        urls = repository_ctx.attr.urls,
        sha256 = repository_ctx.attr.sha256,
        strip_prefix = prefix,
        canonical_id = "swift-linux-" + version + "-" + repository_ctx.attr.cell,
    )
    if not repository_ctx.path("usr/bin/llvm-strip").exists:
        repository_ctx.symlink("usr/bin/llvm-objcopy", "usr/bin/llvm-strip")
    host_libs = repository_ctx.path(repository_ctx.attr.libs.same_package_label("BUILD.bazel")).dirname.get_child("host_libs")
    for lib in _HOST_LIBS:
        repository_ctx.copy(host_libs.get_child(lib), "usr/lib/swift/linux/" + lib, watch_src = "yes")
        repository_ctx.symlink("usr/lib/swift/linux/" + lib, "usr/lib/" + lib)
    if not repository_ctx.path("usr/bin/ld").exists:
        repository_ctx.symlink("usr/bin/ld.lld", "usr/bin/ld")
    repository_ctx.file(".swift-version", version + "\n")
    repository_ctx.file("BUILD.bazel", _SWIFT_LINUX_BUILD)
    return repository_ctx.repo_metadata(reproducible = True)

swift_linux_repo = repository_rule(
    implementation = _swift_linux_impl,
    attrs = {
        "cell": attr.string(mandatory = True, values = ["linux_arm64", "linux_x86_64"]),
        "libs": attr.label(mandatory = True, doc = "A file of the libraries repository whose `host_libs` are copied in for the tools to load."),
        "sha256": attr.string(mandatory = True),
        "urls": attr.string_list(mandatory = True),
        "version": attr.string(mandatory = True),
    },
    doc = "The sha256-pinned swift.org Ubuntu 22.04 toolchain, with the host libraries of its sysroot, stubbed on non-Linux hosts.",
)

SWIFT_WINDOWS = {
    "aarch64": struct(cell = "windows_arm64", platform = "windows10-arm64", triple = "aarch64-unknown-windows-msvc"),
    "x86_64": struct(cell = "windows_x86_64", platform = "windows10", triple = "x86_64-unknown-windows-msvc"),
}

_SWIFT_WINDOWS_STUB_TOOLS = [
    "llvm-cov",
    "llvm-profdata",
    "swift-format",
    "swift-symbolgraph-extract",
    "swiftc",
]

_SWIFT_WINDOWS_STUB_BUILD = """load("{swift_toolchain_bzl}", "swift_toolchain")
load("{swift_tools_bzl}", "swift_tools")

package(default_visibility = ["//visibility:public"])

exports_files({files})

filegroup(
    name = "files",
    srcs = {files},
)

filegroup(
    name = "runtime_dlls",
    srcs = ["Runtimes/usr/bin/swiftCore.dll"],
)

swift_tools(
    name = "tools",
    additional_inputs = {files},
    swift_autolink_extract = "usr/bin/swiftc.exe",
    swift_driver = "usr/bin/swiftc.exe",
    swift_symbolgraph_extract = "usr/bin/swift-symbolgraph-extract.exe",
)

swift_toolchain(
    name = "swift_toolchain_exec",
    arch = "{cpu}",
    env = {{
        "PATH": "external/{repo}/Runtimes/usr/bin",
        "Path": "external/{repo}/Runtimes/usr/bin",
    }},
    os = "windows",
    parsed_version = "{version}",
    sdkroot = "external/{repo}/Platforms/Windows.platform/Developer/SDKs/Windows.sdk",
    swift_testing_version = "{version}",
    swift_tools = ":tools",
    tool_executable_suffix = ".exe",
    version_file = ".swift-version",
    xctest_version = "{version}",
)
"""

def swift_windows_stub_build(cpu, version):
    """Returns the BUILD file that stands in for rules_swift's Windows toolchain repository on any other host."""
    files = [".swift-version"] + ["usr/bin/{}.exe".format(tool) for tool in _SWIFT_WINDOWS_STUB_TOOLS] + [
        "usr/lib/clang/21/lib/{}/clang_rt.profile.lib".format(SWIFT_WINDOWS[cpu].triple),
    ]
    return _SWIFT_WINDOWS_STUB_BUILD.format(
        cpu = cpu,
        files = repr(files),
        repo = "dx_swift_windows_" + cpu,
        swift_toolchain_bzl = Label("@rules_swift//swift/toolchains:swift_toolchain.bzl"),
        swift_tools_bzl = Label("@rules_swift//swift/toolchains:swift_tools.bzl"),
        version = version,
    )
