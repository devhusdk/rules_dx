"""The swift extension: the Swift archives, rules_swift's macOS and Windows toolchains and the Swift toolchains."""

load("@dx_pins_data//:pins_data.bzl", "DATA", "PINS")
load("@rules_swift//swift/internal/extensions:standalone_toolchain.bzl", "standalone_toolchain")
load("//core:host.bzl", "host_cell")
load("//core:repo.bzl", "hub_repo")
load(":archives.bzl", "swift_linux_repo")
load(":repos.bzl", "SWIFT_LINUX_CPUS", "SWIFT_MACOS_CELL", "SWIFT_MACOS_UNUSED", "swift_libs_linux_repo", "swift_linux_stub_build", "swift_macos_stub_repo", "swift_toolchain_pair")
load(":windows.bzl", "SWIFT_WINDOWS", "swift_windows_stub_build")

visibility("private")

_TOOLCHAIN_REPO = "dx_swift_toolchain_impl"

_LINUX_TOOLCHAIN = """swift_linux_toolchain(
    name = "swift_toolchain_{pair}",
    exec_cell = "{exec_cell}",
    target_cell = "{target_cell}",
)
"""

def swift_toolchain_build():
    """Returns the BUILD file of the repository that declares the tools of the Xcode toolchains and the toolchains for Linux targets that //toolchains/swift registers."""
    return "\n".join([
        'load("{}", "swift_apple_tools", "swift_linux_toolchain")'.format(Label(":toolchain.bzl")),
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
        'swift_apple_tools(name = "swift_apple_tools")',
        "",
    ] + [
        _LINUX_TOOLCHAIN.format(
            exec_cell = exec_cell,
            pair = swift_toolchain_pair(exec_cell, target_cell),
            target_cell = target_cell,
        )
        for exec_cell in SWIFT_LINUX_CPUS.keys() + [SWIFT_MACOS_CELL]
        for target_cell in SWIFT_LINUX_CPUS
    ])

def _swift_impl(module_ctx):
    pins = PINS["dx_swift_format"]
    host = host_cell(module_ctx)
    linux = pins["swift_linux"]
    patchelf = DATA["dx_patchelf"]["cells"]
    for cell, cpu in SWIFT_LINUX_CPUS.items():
        swift_libs_linux_repo(
            name = "dx_swift_libs_linux_" + cpu,
            patchelf = json.encode(patchelf),
            sysroot = Label("@dx_swift_sysroot_linux_%s//:files" % cpu),
            triple = cpu + "-linux-gnu",
        )
        if host in patchelf:
            swift_linux_repo(
                name = "dx_swift_linux_" + cpu,
                cell = cell,
                libs = "@dx_swift_libs_linux_%s//:BUILD.bazel" % cpu,
                sha256 = linux["cells"][cell]["sha256"],
                target_only = host != cell,
                urls = linux["cells"][cell]["urls"],
                version = linux["version"],
            )
        else:
            hub_repo(name = "dx_swift_linux_" + cpu, files = {".swift-version": linux["version"] + "\n", "BUILD.bazel": swift_linux_stub_build(cpu)})
    macos = pins["swift_macos"]
    if host in macos["cells"]:
        standalone_toolchain(
            name = "dx_swift_macos_aarch64",
            exclude = SWIFT_MACOS_UNUSED,
            platform = "xcode",
            sha256 = macos["cells"][host]["sha256"],
            swift_version = macos["version"],
        )
    else:
        swift_macos_stub_repo(name = "dx_swift_macos_aarch64", swift_version = macos["version"])
    for cpu, windows in SWIFT_WINDOWS.items():
        if host == windows.cell:
            standalone_toolchain(
                name = "dx_swift_windows_" + cpu,
                platform = windows.platform,
                sha256 = pins["swift_windows"]["cells"][windows.cell]["sha256"],
                swift_version = pins["swift_windows"]["version"],
            )
        else:
            hub_repo(name = "dx_swift_windows_" + cpu, files = {"BUILD.bazel": swift_windows_stub_build(cpu, pins["swift_windows"]["version"])})
    hub_repo(name = _TOOLCHAIN_REPO, files = {"BUILD.bazel": swift_toolchain_build()})
    return module_ctx.extension_metadata(reproducible = True)

swift = module_extension(
    implementation = _swift_impl,
    doc = "Declares the Swift archives, rules_swift's macOS or Windows toolchain on the matching host and the Swift toolchains.",
)
