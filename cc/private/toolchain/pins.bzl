"""Pinned compiler releases for the C and C++ toolchains; the GCC archive data is in pins.json."""

load("@dx_pins_data//:dx_cc_gcc.bzl", "DATA")
load("//core/modules:platforms.bzl", "GLIBC_FLOOR")

visibility(["//cc/private/toolchain/msvc", "//cc/tests", "//cc/tests/gcc_linux_x86_64", "//cc/tests/msvc_x86_64", "//qt/private/toolchain", "//qt/tests", "//tools/docs/support_matrix", "//tools/testing/hermetic"])

LLVM_CLANG_VERSION = "23.1.8"

_GCC = DATA

GCC_VERSION = _GCC["version"]

MSVC_TOOLSET_VERSION = "14.50.35717"

WINDOWS_SDK_INCLUDE_VERSION = "10.0.26100.0"

VC_REDIST_VERSION = "14.50.35710"

MSVC_CL_BUILD = "35728"

CC_COMPILER_VERSIONS = {"gcc": GCC_VERSION, "llvm": LLVM_CLANG_VERSION, "msvc": MSVC_CL_BUILD}

GCC_GLIBC = "glibc_" + GLIBC_FLOOR

def _archive(name):
    archive = _GCC["archives"][name]
    return {"sha256": archive["sha256"], "url": archive["urls"][0]}

GCC_LINUX_X86_64 = _archive("gcc_linux_x86_64")

GCC_LINUX_X86_64_TO_AARCH64 = _archive("gcc_linux_x86_64_to_aarch64")

GCC_LINUX_AARCH64 = _archive("gcc_linux_aarch64")

GCC_LINUX_AARCH64_TO_X86_64 = _archive("gcc_linux_aarch64_to_x86_64")

GCC_RUNTIME_COPYING3 = _archive("gcc_runtime_copying3")

GCC_RUNTIME_EXCEPTION = _archive("gcc_runtime_exception")
