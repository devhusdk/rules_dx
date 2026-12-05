"""The cc extension: the pinned GCC repositories and the dx_cc_toolchains and dx_msvc hubs."""

load("//cc/private/toolchain/gcc_repo:defs.bzl", "gcc_declare_toolchain")
load("//cc/private/toolchain/msvc:extensions.bzl", "msvc_hub")
load(":hub.bzl", "cc_hub_files")
load(":pins.bzl", "GCC_GLIBC", "GCC_LINUX_AARCH64", "GCC_LINUX_AARCH64_TO_X86_64", "GCC_LINUX_X86_64", "GCC_LINUX_X86_64_TO_AARCH64", "GCC_RUNTIME_COPYING3", "GCC_RUNTIME_EXCEPTION", "GCC_VERSION")
load(":runtime_notice.bzl", "gcc_runtime_notice")

_LDFLAGS = ["-static-libasan", "-static-libtsan", "-static-libubsan", "-lm"]

_EXTRA_ENABLED = [str(Label("//cc/private/toolchain/gcc_features:dx_static_cxx_runtime"))]

_EXTRA_KNOWN = [
    str(Label("//cc/private/toolchain/gcc_features:dynamic_libstdcxx")),
    str(Label("//cc/private/toolchain/gcc_features:static_link_cpp_runtimes")),
    str(Label("//cc/private/toolchain/gcc_features:static_linking_mode")),
    str(Label("//cc/private/toolchain/gcc_features:dynamic_linking_mode")),
]

def _hub_impl(rctx):
    for path, content in rctx.attr.files.items():
        rctx.file(path, content)
    return rctx.repo_metadata(reproducible = True)

_hub = repository_rule(
    implementation = _hub_impl,
    doc = "Writes the BUILD files of the C and C++ toolchain hub.",
    attrs = {"files": attr.string_dict(mandatory = True, doc = "BUILD file content of the hub by path.")},
)

def _cc_impl(mctx):
    gcc_declare_toolchain(
        name = "dx_gcc_linux_x86_64",
        target_arch = "x86_64",
        gcc_version = GCC_VERSION,
        gcc_versions = json.encode({GCC_VERSION: {"x86_64": GCC_LINUX_X86_64}}),
        target_libc = GCC_GLIBC,
        extra_ldflags = _LDFLAGS,
        extra_enabled_features = _EXTRA_ENABLED,
        extra_known_features = _EXTRA_KNOWN,
    )
    gcc_declare_toolchain(
        name = "dx_gcc_linux_x86_64_cross",
        target_arch = "x86_64",
        gcc_version = GCC_VERSION,
        gcc_versions = json.encode({GCC_VERSION: {"x86_64": GCC_LINUX_AARCH64_TO_X86_64}}),
        target_libc = GCC_GLIBC,
        extra_ldflags = _LDFLAGS,
        extra_enabled_features = _EXTRA_ENABLED,
        extra_known_features = _EXTRA_KNOWN,
    )
    gcc_declare_toolchain(
        name = "dx_gcc_linux_aarch64_cross",
        target_arch = "aarch64",
        gcc_version = GCC_VERSION,
        gcc_versions = json.encode({GCC_VERSION: {"aarch64": GCC_LINUX_X86_64_TO_AARCH64}}),
        target_libc = GCC_GLIBC,
        extra_ldflags = _LDFLAGS,
        extra_enabled_features = _EXTRA_ENABLED,
        extra_known_features = _EXTRA_KNOWN,
    )
    gcc_declare_toolchain(
        name = "dx_gcc_linux_aarch64",
        target_arch = "aarch64",
        gcc_version = GCC_VERSION,
        gcc_versions = json.encode({GCC_VERSION: {"aarch64": GCC_LINUX_AARCH64}}),
        target_libc = GCC_GLIBC,
        extra_ldflags = _LDFLAGS,
        extra_enabled_features = _EXTRA_ENABLED,
        extra_known_features = _EXTRA_KNOWN,
    )
    gcc_runtime_notice(
        name = "dx_gcc_runtime_notice",
        exception_sha256 = GCC_RUNTIME_EXCEPTION["sha256"],
        exception_urls = [GCC_RUNTIME_EXCEPTION["url"]],
        license_sha256 = GCC_RUNTIME_COPYING3["sha256"],
        license_urls = [GCC_RUNTIME_COPYING3["url"]],
    )
    msvc_hub(mctx)
    _hub(name = "dx_cc_toolchains", files = cc_hub_files(mctx.getenv("DX_CC_TOOLCHAINS")))
    return mctx.extension_metadata(reproducible = True)

cc = module_extension(
    implementation = _cc_impl,
    doc = "Declares the pinned GCC Linux repositories and the dx_cc_toolchains and dx_msvc hubs.",
)
