"""Repository rules for the libraries of the Swift Linux toolchain, and the stubs of the Swift archives a host does not unpack."""

load("//core:host.bzl", "host_cell")
load("//core/patchelf:patchelf.bzl", "with_patchelf")
load(":archives.bzl", "SWIFT_HOST_LIBS", "SWIFT_LINUX_TOOLS")

visibility("private")

SWIFT_LINUX_CPUS = {"linux_arm64": "aarch64", "linux_x86_64": "x86_64"}

SWIFT_MACOS_CELL = "macos_arm64"

def swift_toolchain_pair(exec_cell, target_cell):
    """Returns the name of an exec and target cell in the toolchain labels of swift/lang.json."""
    return exec_cell if exec_cell == target_cell else exec_cell + "_to_" + target_cell

_TOOL_ONLY_LIBS = [
    "libgcc_s.so.1",
    "libstdc++.so.6",
]

_LINK_LIBS = {
    "libcurl.so": "usr/lib/{triple}/libcurl.so.4",
    "libgcc_eh.a": "usr/lib/gcc/{triple}/11/libgcc_eh.a",
    "libstdc++.a": "usr/lib/gcc/{triple}/11/libstdc++.a",
    "libxml2.so": "usr/lib/{triple}/libxml2.so.2",
    "libz.a": "usr/lib/{triple}/libz.a",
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
    host_libs = ["host_libs/" + lib for lib in SWIFT_HOST_LIBS]
    build = _SWIFT_LIBS_BUILD.format(
        files = repr(host_libs + ["link_libs/" + name for name in sorted(_LINK_LIBS)]),
        host_libs = repr(host_libs),
        runtime_libs = repr(["host_libs/" + lib for lib in SWIFT_HOST_LIBS if lib not in _TOOL_ONLY_LIBS]),
    )
    if sysroot == None:
        return build + _SYSROOT_STUB
    return build + _SYSROOT_ALIAS.format(actual = repr(str(sysroot)))

def _swift_libs_linux_impl(repository_ctx):
    patchelf_pins = json.decode(repository_ctx.attr.patchelf)
    if host_cell(repository_ctx) not in patchelf_pins:
        repository_ctx.file("BUILD.bazel", swift_libs_build(None))
        return repository_ctx.repo_metadata(reproducible = True)
    triple = repository_ctx.attr.triple
    sysroot = repository_ctx.path(repository_ctx.attr.sysroot.same_package_label("REPO.bazel")).dirname
    commands = []
    for lib in SWIFT_HOST_LIBS:
        candidates = [sysroot.get_child(d).get_child(lib) for d in ["lib/" + triple, "usr/lib/" + triple]]
        found = [c for c in candidates if c.exists]
        if not found:
            fail("{} is in neither lib/{} nor usr/lib/{} of the sysroot".format(lib, triple, triple))
        out = "host_libs/" + lib
        repository_ctx.file(out, "")
        commands.append(["--set-rpath", "$ORIGIN", "--output", repository_ctx.path(out), found[0].realpath])
    with_patchelf(repository_ctx, patchelf_pins, commands)
    for name, path in _LINK_LIBS.items():
        repository_ctx.copy(sysroot.get_child(path.format(triple = triple)), "link_libs/" + name, executable = False)
    repository_ctx.file("BUILD.bazel", swift_libs_build(repository_ctx.attr.sysroot))
    return repository_ctx.repo_metadata(reproducible = True)

swift_libs_linux_repo = repository_rule(
    implementation = _swift_libs_linux_impl,
    attrs = {
        "sysroot": attr.label(mandatory = True, doc = "The files of the Ubuntu sysroot the libraries come from."),
        "patchelf": attr.string(mandatory = True, doc = "JSON of the patchelf pins by host cell; the repository downloads its own patchelf."),
        "triple": attr.string(mandatory = True, values = ["aarch64-linux-gnu", "x86_64-linux-gnu"]),
    },
    doc = "The sysroot libraries the Swift tools load and Swift binaries link, stubbed on a host without a patchelf pin.",
)

_SWIFT_LINUX_STUB_RUNTIMES = ["asan", "asan_static", "fuzzer", "profile"]

def swift_linux_stub_filegroups(cpu):
    """Returns the sources of each filegroup of the Linux toolchain repository on a host that does not unpack it."""
    files = [".swift-version"] + ["usr/bin/" + tool for tool in SWIFT_LINUX_TOOLS] + [
        "usr/lib/clang/21/lib/linux/libclang_rt.{}-{}.a".format(runtime, cpu)
        for runtime in _SWIFT_LINUX_STUB_RUNTIMES
    ]
    return {
        "files": files,
        "linux_dynamic_runtime": [],
        "linux_static_runtime": files,
        "swift_target_inputs": [],
        "swift_tool_inputs": files,
    }

def swift_linux_stub_build(cpu):
    """Returns the BUILD file of the Linux toolchain repository on a host that does not unpack it."""
    filegroups = swift_linux_stub_filegroups(cpu)
    return "\n".join(
        ['package(default_visibility = ["//visibility:public"])', "", "exports_files({})".format(repr(filegroups["files"]))] + [
            "\nfilegroup(\n    name = {},\n    srcs = {},\n)".format(repr(name), repr(srcs))
            for name, srcs in filegroups.items()
        ],
    ) + "\n"

# Why: the package unpacks to 5 GB, which took an Intel runner over ten minutes. No action and no `swift` command for Apple platforms reads LLDB, the editor servers, the embedded standard library, the linkers for other systems, the LLVM tools Xcode has too, or the `._` copies of code signatures.
SWIFT_MACOS_UNUSED = [
    "._*",
    "Developer",
    "System",
    "usr/bin/clangd",
    "usr/bin/ld.lld",
    "usr/bin/ld64.lld",
    "usr/bin/lld",
    "usr/bin/lld-link",
    "usr/bin/lldb*",
    "usr/bin/llvm-ar",
    "usr/bin/llvm-nm",
    "usr/bin/llvm-objcopy",
    "usr/bin/llvm-objdump",
    "usr/bin/llvm-profdata",
    "usr/bin/llvm-ranlib",
    "usr/bin/llvm-symbolizer",
    "usr/bin/sourcekit-lsp",
    "usr/bin/wasm-ld",
    "usr/bin/wasmkit",
    "usr/lib/libLTO.dylib",
    "usr/lib/libSwiftSourceKit*",
    "usr/lib/sourcekitd*",
    "usr/lib/swift/FrameworkABIBaseline",
    "usr/lib/swift/embedded",
    "usr/lib/swift_static/embedded",
    "usr/share/sourcekit-lsp",
]

# Why: the BUILD file of rules_swift loads only if every pattern of its strict globs finds a file.
_SWIFT_MACOS_STUB_FILES = [
    "usr/bin/clang",
    "usr/bin/swift-synthesize-interface",
    "usr/lib/clang/21/include/stddef.h",
    "usr/lib/swift/macosx/libswiftCore.dylib",
    "usr/lib/swift/macosx/testing/libTesting.dylib",
]

def _swift_macos_stub_impl(repository_ctx):
    for path in _SWIFT_MACOS_STUB_FILES:
        repository_ctx.file(path, "")
    repository_ctx.file(".swift-version", repository_ctx.attr.swift_version)
    repository_ctx.template(
        "BUILD.bazel",
        repository_ctx.attr._build_template,
        substitutions = {
            "{linux_sysroot_version}": "22.04",
            "{swift_version}": repository_ctx.attr.swift_version,
        },
    )
    return repository_ctx.repo_metadata(reproducible = True)

swift_macos_stub_repo = repository_rule(
    implementation = _swift_macos_stub_impl,
    attrs = {
        "swift_version": attr.string(mandatory = True, doc = "The Swift version of the package."),
        "_build_template": attr.label(default = "@rules_swift//swift/internal/extensions:toolchain.BUILD"),
    },
    doc = "The macOS toolchain repository on any other host: the BUILD file of rules_swift's repository with empty files, so analysis finds a label the real repository does not export.",
)
