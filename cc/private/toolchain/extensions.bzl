"""The cc extension: the pinned GCC repositories and the dx_cc_toolchains and dx_msvc hubs."""

load("@dx_gcc_toolchain//toolchain:defs.bzl", "gcc_declare_toolchain")
load("//cc/private/toolchain/msvc:extensions.bzl", "msvc_hub")
load(":hub.bzl", "cc_hub_files")
load(":hub_repo.bzl", "cc_hub")
load(":pins.bzl", "GCC_GLIBC", "GCC_LINUX_AARCH64", "GCC_LINUX_AARCH64_TO_X86_64", "GCC_LINUX_X86_64", "GCC_LINUX_X86_64_TO_AARCH64", "GCC_RUNTIME_COPYING3", "GCC_RUNTIME_EXCEPTION", "GCC_VERSION")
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

_UNUSED_FILES = [
    "bin/{binary_prefix}lto-dump",
    "share/info",
    "share/locale",
    "share/man/man1",
    "sysroot/usr/share/doc",
    "sysroot/usr/share/i18n",
    "sysroot/usr/share/info",
    "sysroot/usr/share/locale",
    "sysroot/usr/share/man",
]

_GPROFNG_TOOLS = ["gprofng", "gprofng-gmon"] + [
    name + "-" + view
    for view in ["archive", "collect-app", "display-html", "display-src", "display-text"]
    for name in ["gp", "gprofng"]
]

_GPROFNG_FILES = ["bin/{binary_prefix}" + tool for tool in _GPROFNG_TOOLS] + [
    "lib/gprofng",
    "lib/libgprofng.a",
    "lib/libgprofng.la",
]

def _declare_gcc(name, target_arch, pin, unused_files):
    gcc_declare_toolchain(
        name = name,
        target_arch = target_arch,
        enable_fortran = False,
        extra_enabled_features = _EXTRA_ENABLED,
        extra_known_features = _EXTRA_KNOWN,
        extra_ldflags = _LDFLAGS,
        gcc_toolchain_workspace_name = "dx_gcc_toolchain",
        gcc_version = GCC_VERSION,
        gcc_versions = json.encode({GCC_VERSION: {target_arch: pin}}),
        target_libc = GCC_GLIBC,
        unused_files = unused_files,
    )

def _cc_impl(mctx):
    _declare_gcc("dx_gcc_linux_x86_64", "x86_64", GCC_LINUX_X86_64, _UNUSED_FILES + _GPROFNG_FILES)
    _declare_gcc("dx_gcc_linux_x86_64_cross", "x86_64", GCC_LINUX_AARCH64_TO_X86_64, _UNUSED_FILES)
    _declare_gcc("dx_gcc_linux_aarch64_cross", "aarch64", GCC_LINUX_X86_64_TO_AARCH64, _UNUSED_FILES + _GPROFNG_FILES)
    _declare_gcc("dx_gcc_linux_aarch64", "aarch64", GCC_LINUX_AARCH64, _UNUSED_FILES)
    gcc_runtime_notice(
        name = "dx_gcc_runtime_notice",
        exception_sha256 = GCC_RUNTIME_EXCEPTION["sha256"],
        exception_urls = [GCC_RUNTIME_EXCEPTION["url"]],
        license_sha256 = GCC_RUNTIME_COPYING3["sha256"],
        license_urls = [GCC_RUNTIME_COPYING3["url"]],
    )
    msvc_hub(mctx)
    cc_hub(name = "dx_cc_toolchains", files = cc_hub_files(mctx.getenv("DX_CC_TOOLCHAINS")))
    return mctx.extension_metadata(reproducible = True)

cc = module_extension(
    implementation = _cc_impl,
    doc = "Declares the pinned GCC Linux repositories and the dx_cc_toolchains and dx_msvc hubs.",
)
