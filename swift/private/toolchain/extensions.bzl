"""The swift extension: the Swift archives, rules_swift's Windows toolchain and the Swift toolchains."""

load("//core/private:pins_data.bzl", "DATA", "PINS")
load("@rules_swift//swift/internal/extensions:standalone_toolchain.bzl", "standalone_toolchain")
load("//core:host.bzl", "host_cell")
load("//core:toolchain.bzl", "toolchain_target")
load(":repos.bzl", "SWIFT_LINUX_CPUS", "SWIFT_WINDOWS", "swift_libs_linux_repo", "swift_linux_repo", "swift_windows_stub_build")

_TOOLCHAIN_TYPE = "@rules_swift//toolchains:toolchain_type"
_TOOLCHAINS_ON = str(Label("//config:toolchains_on"))
_TOOLCHAIN_REPO = "dx_swift_toolchain_impl"

_LINUX_TOOLCHAIN = """swift_linux_toolchain(
    name = "swift_toolchain_{exec_cpu}_{target_cpu}",
    exec_cpu = "{exec_cpu}",
    target_cpu = "{target_cpu}",
)
"""

def _platform(os, cpu):
    return ["@platforms//os:" + os, "@platforms//cpu:" + cpu]

def swift_hub():
    """Returns the swift package of the dx_toolchains hub."""
    linux = [
        toolchain_target(
            name = "toolchain_%s_%s" % (exec_cpu, target_cpu),
            exec_compatible_with = _platform("linux", exec_cpu),
            target_compatible_with = _platform("linux", target_cpu),
            target_settings = [_TOOLCHAINS_ON],
            toolchain = "@%s//:swift_toolchain_%s_%s" % (_TOOLCHAIN_REPO, exec_cpu, target_cpu),
            toolchain_type = _TOOLCHAIN_TYPE,
            visibility = ["//visibility:public"],
        )
        for exec_cpu in SWIFT_LINUX_CPUS
        for target_cpu in SWIFT_LINUX_CPUS
    ]
    windows = [
        toolchain_target(
            name = "toolchain_windows_" + cpu,
            exec_compatible_with = _platform("windows", cpu),
            target_compatible_with = _platform("windows", cpu),
            target_settings = [_TOOLCHAINS_ON],
            toolchain = "@dx_swift_windows_%s//:swift_toolchain_exec" % cpu,
            toolchain_type = _TOOLCHAIN_TYPE,
            visibility = ["//visibility:public"],
        )
        for cpu in sorted(SWIFT_WINDOWS)
    ]
    return "\n".join(sorted(linux + windows))

def swift_toolchain_build():
    """Returns the BUILD file of the repository that declares the Linux toolchains the hub registers."""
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

def _build_file_repo_impl(rctx):
    rctx.file("BUILD.bazel", rctx.attr.build)
    return rctx.repo_metadata(reproducible = True)

_build_file_repo = repository_rule(
    implementation = _build_file_repo_impl,
    doc = "Writes a repository that holds only the given BUILD file.",
    attrs = {"build": attr.string(mandatory = True, doc = "BUILD file content of the repository.")},
)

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
        swift_linux_repo(
            name = "dx_swift_linux_" + cpu,
            cell = cell,
            libs = "@dx_swift_libs_linux_%s//:BUILD.bazel" % cpu,
            sha256 = linux["cells"][cell]["sha256"],
            urls = linux["cells"][cell]["urls"],
            version = linux["version"],
        )
    for cpu, windows in SWIFT_WINDOWS.items():
        if host_cell(module_ctx) == windows.cell:
            standalone_toolchain(
                name = "dx_swift_windows_" + cpu,
                platform = windows.platform,
                sha256 = pins["swift_windows"]["cells"][windows.cell]["sha256"],
                swift_version = pins["swift_windows"]["version"],
            )
        else:
            _build_file_repo(name = "dx_swift_windows_" + cpu, build = swift_windows_stub_build(cpu))
    _build_file_repo(name = _TOOLCHAIN_REPO, build = swift_toolchain_build())
    return module_ctx.extension_metadata(reproducible = True)

swift = module_extension(
    implementation = _swift_impl,
    doc = "Declares the Swift archives, rules_swift's Windows toolchain on the matching Windows host and the Swift toolchains.",
)
