"""The cc extension: the GCC repositories and the dx_cc_toolchains and dx_msvc hubs."""

load("@dx_gcc_toolchain//toolchain:defs.bzl", "gcc_declare_toolchain")
load("//cc/private/toolchain/msvc:extensions.bzl", "msvc_hub")
load("//core:module_tags.bzl", "unique_tags")
load("//core/modules:platforms.bzl", "GLIBC_FLOOR")
load(":gcc_releases.bzl", "GCC_PLATFORMS", "gcc_cell_name", "gcc_identities", "gcc_releases")
load(":hub.bzl", "cc_hub_bootstrap", "cc_hub_linux", cc_hub_build = "cc_hub")
load(":hub_repo.bzl", "cc_hub")
load(":pins.bzl", "GCC_RUNTIME_COPYING3", "GCC_RUNTIME_EXCEPTION")
load(":runtime_notice.bzl", "gcc_runtime_notice")

visibility(["//cc"])

_LDFLAGS = ["-static-libasan", "-static-libtsan", "-static-libubsan", "-lm"]

_EXTRA_ENABLED = [str(Label("//cc/private/toolchain/gcc_features:dx_static_cxx_runtime"))]

_EXTRA_KNOWN = [
    str(Label("//cc/private/toolchain/gcc_features:dynamic_libstdcxx")),
    str(Label("//cc/private/toolchain/gcc_features:static_link_cpp_runtimes")),
    str(Label("//cc/private/toolchain/gcc_features:static_linking_mode")),
    str(Label("//cc/private/toolchain/gcc_features:dynamic_linking_mode")),
]

def _declare_gcc(name, release):
    gcc_declare_toolchain(
        name = name,
        target_arch = release.target_arch,
        enable_fortran = False,
        extra_enabled_features = _EXTRA_ENABLED,
        extra_known_features = _EXTRA_KNOWN,
        extra_ldflags = _LDFLAGS,
        gcc_toolchain_workspace_name = "dx_gcc_toolchain",
        gcc_version = release.version,
        gcc_versions = json.encode({release.version: {release.target_arch: release.pin}}),
        target_libc = release.glibc,
        unused_files = release.unused_files,
    )

def _cc_impl(mctx):
    releases = gcc_releases(unique_tags(mctx.modules, "cc", "gcc", gcc_cell_name))
    for name, release in releases.items():
        _declare_gcc(name, release)
    gcc_runtime_notice(
        name = "dx_gcc_runtime_notice",
        exception_sha256 = GCC_RUNTIME_EXCEPTION["sha256"],
        exception_urls = [GCC_RUNTIME_EXCEPTION["url"]],
        license_sha256 = GCC_RUNTIME_COPYING3["sha256"],
        license_urls = [GCC_RUNTIME_COPYING3["url"]],
    )
    msvc_hub(mctx)
    cc_hub(name = "dx_cc_toolchains", files = {"BUILD.bazel": cc_hub_build(), "bootstrap/BUILD.bazel": cc_hub_bootstrap(), "gcc.bzl": gcc_identities(releases), "linux/BUILD.bazel": cc_hub_linux()})
    return mctx.extension_metadata(reproducible = True)

_gcc = tag_class(
    doc = "Replaces the pinned GCC for one platform with your own build; only the root module's tags count.",
    attrs = {
        "exec_platform": attr.string(doc = "The platform the compiler runs on; `platform` by default.", values = [""] + GCC_PLATFORMS),
        "glibc": attr.string(default = GLIBC_FLOOR, doc = "The glibc version of the sysroot in the archive."),
        "platform": attr.string(default = "linux_x86_64", doc = "The platform the compiler builds for.", values = GCC_PLATFORMS),
        "sha256": attr.string(doc = "The sha256 of the archive.", mandatory = True),
        "url": attr.string(doc = "The URL of the archive.", mandatory = True),
        "version": attr.string(doc = "The GCC version in the archive, such as `16.2.0`.", mandatory = True),
    },
)

cc = module_extension(
    implementation = _cc_impl,
    doc = "Chooses the GCC builds, and declares the GCC repositories and the dx_cc_toolchains and dx_msvc hubs.",
    tag_classes = {"gcc": _gcc},
)
