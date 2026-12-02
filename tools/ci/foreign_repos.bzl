"""Packages whose linux analysis must not reach the toolchain repos of macOS or Windows."""

load("@llvm//platforms:common.bzl", "SUPPORTED_EXECS")
load("@llvm//toolchain:selects.bzl", "platform_resource_dir")
load("@rules_perl//perl:platforms.bzl", PERL_PLATFORMS = "PLATFORMS")
load("//cc/private/toolchain/msvc:repos.bzl", MSVC_HUB = "HUB_NAME", MSVC_RUNTIME = "RUNTIME_NAME", WINDOWS_SDK = "SDK_NAME")
load("//core/modules:platforms.bzl", "PLATFORMS")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS", "LDC_CROSS_CELLS")
load("//d/private/toolchain:repos.bzl", "ldc_repository_name")
load("//deploy/private/release:signing.bzl", "SIGNING_COSIGN_PLATFORMS")

_HOST_OS = "linux"

FOREIGN_PATTERNS = [
    "//cc/private/toolchain/clang_cl:all",
    "//deploy/private/release:all",
]

def _repo_name(apparent):
    return Label("@" + apparent + "//:BUILD.bazel").repo_name

def _foreign(os):
    return os != _HOST_OS

def _perl_os(platform):
    oses = [Label(c).name for c in platform.target_compatible_with if Label(c).package == "os"]
    if len(oses) != 1:
        fail("rules_perl platform %s must carry exactly one @platforms//os constraint, got %s" % (platform.name, platform.target_compatible_with))
    return oses[0]

FOREIGN_REPOS = sorted(
    [platform_resource_dir(os, cpu).repo_name for os, cpu in SUPPORTED_EXECS if _foreign(os)] +
    [_repo_name("cosign_" + key) for key, pin in SIGNING_COSIGN_PLATFORMS.items() if _foreign(pin["os"])] +
    [_repo_name(ldc_repository_name(cell)) for cell in LDC_CELLS if _foreign(PLATFORMS[cell]["os"])] +
    [_repo_name(ldc_repository_name(name)) for name, cross in LDC_CROSS_CELLS.items() if _foreign(PLATFORMS[cross.host]["os"])] +
    [_repo_name("perl_" + p.name) for p in PERL_PLATFORMS if _foreign(_perl_os(p))] +
    [_repo_name(name) for name in [MSVC_HUB, MSVC_RUNTIME, WINDOWS_SDK]],
)
