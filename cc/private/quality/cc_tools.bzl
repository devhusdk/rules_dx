"""Quality tool rows for the cc family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

_OBJC_UNSUPPORTED = {key: "objc_library builds only with an Apple toolchain" for key in ["linux_arm64", "linux_x86_64", "windows_arm64", "windows_x86_64"]}

_CUDA_WINDOWS = LANGS["cuda"]["limits"]["cuda_windows"]["platforms"]

TOOLS = [
    tool(
        id = "clang_format",
        suppressions = unguarded(["clang-format off"], LAYOUT_ONLY),
        adapters = {"format": ["c", "cpp", "cuda", "objc", "objcpp"]},
        config = config(
            suffixes = [".clang-format", "_clang-format"],
            files = [".clang-format", "_clang-format"],
            ext = "clang-format",
            comment = "#",
            ships_config = True,
            nearest = True,
        ),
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
        suppressions = markers([
            ignore(
                ["#pragma GCC diagnostic ignored"],
                [".c", ".cc", ".cpp", ".cu", ".cuh", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inl", ".ipp", ".m", ".mm", ".tcc"],
                pattern = "^#\\s*pragma\\s+GCC\\s+diagnostic\\s+ignored",
                reason = "[^/\\n]*/[/*]",
                template = "#pragma GCC diagnostic ignored \"{rules}\" // {reason}",
            ),
            ignore(
                ["#pragma clang diagnostic ignored"],
                [".c", ".cc", ".cpp", ".cu", ".cuh", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inl", ".ipp", ".m", ".mm", ".tcc"],
                pattern = "^#\\s*pragma\\s+clang\\s+diagnostic\\s+ignored",
                reason = "[^/\\n]*/[/*]",
                template = "#pragma clang diagnostic ignored \"{rules}\" // {reason}",
            ),
            ignore(
                ["#pragma warning"],
                [".c", ".cc", ".cpp", ".cu", ".cuh", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inl", ".ipp", ".tcc"],
                pattern = "^#\\s*pragma\\s+warning\\s*\\([^\\n]*\\b(disable|suppress)\\s*:",
                reason = "[^/\\n]*/[/*]",
                template = "#pragma warning(disable : {rules}) // {reason}",
            ),
        ]),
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
        suppressions = markers([
            ignore(
                ["NOLINT"],
                [".c", ".cc", ".cpp", ".cu", ".cuh", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inl", ".ipp", ".m", ".mm", ".tcc"],
                pattern = "NOLINTNEXTLINE",
                reason = "\\([^)\\n]*\\w[^)\\n]*\\):?",
                template = "// NOLINTNEXTLINE({rules}): {reason}",
            ),
            ignore(
                ["NOLINT"],
                [".c", ".cc", ".cpp", ".cu", ".cuh", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inl", ".ipp", ".m", ".mm", ".tcc"],
                pattern = "NOLINTBEGIN",
                reason = "\\([^)\\n]*\\w[^)\\n]*\\):?",
                template = "// NOLINTBEGIN({rules}): {reason}",
            ),
            ignore(
                ["NOLINT"],
                [".c", ".cc", ".cpp", ".cu", ".cuh", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inl", ".ipp", ".m", ".mm", ".tcc"],
                pattern = "NOLINT(NEXTLINE|BEGIN)?([0-9_]|\\b)",
                reason = "\\([^)\\n]*\\w[^)\\n]*\\):?",
                template = "// NOLINT({rules}): {reason}",
            ),
        ]),
        adapters = {"lint": ["c", "cpp", "cuda", "objc", "objcpp"]},
        config = config(
            suffixes = [".clang-tidy"],
            files = [".clang-tidy"],
            ext = "clang-tidy",
            comment = "#",
            ships_config = True,
            refused = {"yaml:InheritParentConfig": "dx runs a file on one config and does not read the ones above it, so copy the checks you need from the parent config"},
            nearest = True,
        ),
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
                unsupported = LANGS["cuda"]["unsupported"] | {key: "clang-tidy does not support nvcc with an MSVC host compiler, the only one nvcc has on Windows" for key in _CUDA_WINDOWS},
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
        suppressions = markers([
            ignore(
                ["#pragma nv_diag_suppress"],
                [".cu", ".cuh"],
                pattern = "^#\\s*pragma\\s+nv_diag_suppress",
                reason = "[^/\\n]*/[/*]",
                template = "#pragma nv_diag_suppress {rules} // {reason}",
            ),
        ]),
        adapters = {"typecheck": ["cuda"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["cuda"],
                context = "target_coupled",
                family = "cuda",
                fix = "check_only",
                platforms = LANGS["cuda"]["platforms"],
                unsupported = LANGS["cuda"]["unsupported"],
            ),
        ],
    ),
]
