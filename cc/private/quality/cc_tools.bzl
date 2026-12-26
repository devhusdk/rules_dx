"""Quality tool rows for the cc family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

_OBJC_UNSUPPORTED = {key: "objc_library builds only with an Apple toolchain" for key in ["linux_arm64", "linux_x86_64", "windows_arm64", "windows_x86_64"]}

_CUDA_WINDOWS = LANGS["cuda"]["limits"]["cuda_windows"]["platforms"]

def _cuda_unsupported(windows_reason):
    return LANGS["cuda"]["unsupported"] | {key: windows_reason for key in _CUDA_WINDOWS}

TOOLS = [
    tool(
        id = "clang_format",
        adapters = {"format": ["c", "cpp", "cuda", "objc", "objcpp"]},
        config = config(suffixes = [".clang-format"], files = [".clang-format"], ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["c", "cpp"],
                family = "cc",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["cuda"],
                family = "cuda",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["objc", "objcpp"],
                family = "objc",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "clang_syntax",
        adapters = {"typecheck": ["c", "cpp", "objc", "objcpp"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["c", "cpp"],
                context = "target_coupled",
                family = "cc",
                fix = "check_only",
            ),
            row(
                capability = "typecheck",
                classes = ["objc", "objcpp"],
                context = "target_coupled",
                family = "objc",
                fix = "check_only",
                platforms = ["macos_arm64"],
                unsupported = _OBJC_UNSUPPORTED,
            ),
        ],
    ),
    tool(
        id = "clang_tidy",
        adapters = {"lint": ["c", "cpp", "cuda", "objc", "objcpp"]},
        config = config(suffixes = [".clang-tidy"], ships_config = True),
        severity = severity(categories = {
            "bugprone-": "warning",
            "cert-": "warning",
            "clang-analyzer-": "warning",
            "clang-diagnostic-": "warning",
            "clang-diagnostic-error": "error",
            "cppcoreguidelines-": "warning",
            "misc-": "warning",
            "modernize-": "warning",
            "performance-": "warning",
            "readability-": "warning",
        }),
        support = [
            row(
                capability = "lint",
                classes = ["c", "cpp"],
                context = "target_coupled",
                family = "cc",
                fix = "check_only",
            ),
            row(
                capability = "lint",
                classes = ["cuda"],
                context = "target_coupled",
                family = "cuda",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64"],
                unsupported = _cuda_unsupported("clang-tidy does not support nvcc with an MSVC host compiler, the only one nvcc has on Windows"),
            ),
            row(
                capability = "lint",
                classes = ["objc", "objcpp"],
                context = "target_coupled",
                family = "objc",
                fix = "check_only",
                platforms = ["macos_arm64"],
                unsupported = _OBJC_UNSUPPORTED,
            ),
        ],
    ),
    tool(
        id = "nvcc_syntax",
        adapters = {"typecheck": ["cuda"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["cuda"],
                context = "target_coupled",
                family = "cuda",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64"],
                unsupported = _cuda_unsupported("nvcc_syntax replays only the commands of a program named nvcc, and on Windows it is nvcc.exe"),
            ),
        ],
    ),
]
