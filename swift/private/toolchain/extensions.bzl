"""The swift extension: the Swift archives, rules_swift's Windows toolchain and the Swift toolchains."""

load("@rules_swift//swift/internal/extensions:standalone_toolchain.bzl", "standalone_toolchain")
load("//core:host.bzl", "host_cell")
load("//core:pins_data.bzl", "DATA", "PINS")
load("//core:repo.bzl", "hub_repo")
load(":archives.bzl", "swift_linux_repo")
load(":repos.bzl", "SWIFT_LINUX_CPUS", "swift_libs_linux_repo", "swift_linux_stub_build")
load(":windows.bzl", "SWIFT_WINDOWS", "swift_windows_stub_build")

visibility(["//swift"])

_TOOLCHAIN_REPO = "dx_swift_toolchain_impl"

_LINUX_TOOLCHAIN = """swift_linux_toolchain(
    name = "swift_toolchain_{exec_cpu}_{target_cpu}",
    exec_cpu = "{exec_cpu}",
    target_cpu = "{target_cpu}",
)
"""

def swift_toolchain_build():
    """Returns the BUILD file of the repository that declares the Linux toolchains //toolchains/swift registers."""
    return "\n".join([
        'load("{}", "swift_linux_toolchain")'.format(Label(":toolchain.bzl")),
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
    ] + [
        _LINUX_TOOLCHAIN.format(exec_cpu = exec_cpu, target_cpu = target_cpu)
        for exec_cpu in SWIFT_LINUX_CPUS
        for target_cpu in SWIFT_LINUX_CPUS
    ])

def _swift_impl(module_ctx):
    pins = PINS["dx_swift_format"]
    for cpu, cell in [("x86_64", "linux_x86_64"), ("aarch64", "linux_arm64")]:
        linux = pins["swift_linux"]
        swift_libs_linux_repo(
            name = "dx_swift_libs_linux_" + cpu,
            patchelf = json.encode(DATA["dx_patchelf"]["cells"]),
            sysroot = Label("@dx_swift_sysroot_linux_%s//:files" % cpu),
            triple = cpu + "-linux-gnu",
        )
        if host_cell(module_ctx).startswith("linux_"):
            swift_linux_repo(
                name = "dx_swift_linux_" + cpu,
                cell = cell,
                libs = "@dx_swift_libs_linux_%s//:BUILD.bazel" % cpu,
                sha256 = linux["cells"][cell]["sha256"],
                target_only = host_cell(module_ctx) != cell,
                urls = linux["cells"][cell]["urls"],
                version = linux["version"],
            )
        else:
            hub_repo(name = "dx_swift_linux_" + cpu, files = {".swift-version": linux["version"] + "\n", "BUILD.bazel": swift_linux_stub_build(cpu)})
    for cpu, windows in SWIFT_WINDOWS.items():
        if host_cell(module_ctx) == windows.cell:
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
    doc = "Declares the Swift archives, rules_swift's Windows toolchain on the matching Windows host and the Swift toolchains.",
)
