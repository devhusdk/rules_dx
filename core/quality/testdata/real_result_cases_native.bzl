"""Real-result cases for C, C++, Objective-C, CUDA, D, Zig, Fortran, CMake, Swift and QML tools."""

load("//core:platform_key.bzl", "platform_constraints")
load(":real_result_case_kinds.bzl", "EVERY_PLATFORM", "gated_lint_case", "split_case", "typecheck_case")

visibility("private")

# Why: Objective-C needs the Apple SDK.
_MACOS_ONLY = ["@platforms//os:macos"]

_NOT_WINDOWS = {"windows_arm64": False, "windows_x86_64": False}

def _gcc_case(tool, capability, name, target, contains, absent, config = "default"):
    return {
        "name": "real_result_" + tool + "_cc_gcc_" + name,
        "target": "//core/quality/testdata/clang_syntax:" + target,
        "config": config + "_gcc",
        "tool": tool,
        "capability": capability,
        "class": "c",
        "contains": contains,
        "absent": absent,
    }

def _msvc_case(name, target, contains, absent, tool = "clang_syntax", capability = "typecheck", config = "default"):
    case = _gcc_case(tool, capability, name, target, contains, absent, config)
    case["name"] = "real_result_" + tool + "_cc_msvc_" + name
    case["config"] = config + "_msvc"
    case["target_compatible_with"] = platform_constraints("windows_x86_64")
    return case | {"linux_x86_64": False, "windows_x86_64": True}

def _cc_case(tool, capability, name, target, contains, absent, config = "default", cls = "c"):
    return {
        "name": "real_result_" + tool + "_cc_" + name,
        "target": "//core/quality/testdata/clang_syntax:" + target,
        "config": config,
        "tool": tool,
        "capability": capability,
        "class": cls,
        "contains": contains,
        "absent": absent,
        "linux_arm64": True,
        "macos_arm64": True,
        "windows_x86_64": True,
        "windows_arm64": True,
    }

def _objc_case(name, contains, absent):
    return {
        "name": "real_result_clang_syntax_objc_" + name,
        "target": "//core/quality/testdata/clang_syntax:" + name + "_objc",
        "config": "default",
        "tool": "clang_syntax",
        "capability": "typecheck",
        "class": "objc",
        "contains": contains,
        "absent": absent,
        "target_compatible_with": _MACOS_ONLY,
        "linux_x86_64": False,
        "macos_arm64": True,
    }

def _objc_tidy_case(name, target, contains, absent):
    return {
        "name": "real_result_clang_tidy_objc_" + name,
        "target": "//core/quality/testdata/clang_syntax:" + target,
        "config": "default",
        "tool": "clang_tidy",
        "capability": "lint",
        "class": "objc",
        "contains": contains,
        "absent": absent,
        "target_compatible_with": _MACOS_ONLY,
        "linux_x86_64": False,
        "macos_arm64": True,
    }

def _nvcc_case(name, contains, absent):
    return {
        "name": "real_result_nvcc_syntax_" + name,
        "target": "//core/quality/testdata/nvcc_syntax:" + name,
        "config": "default",
        "tool": "nvcc_syntax",
        "capability": "typecheck",
        "class": "cuda",
        "contains": contains,
        "absent": absent,
        "linux_arm64": True,
    }

def _nvcc_msvc_case(name, contains, absent):
    return _nvcc_case(name, contains, absent) | {
        "name": "real_result_nvcc_syntax_msvc_" + name,
        "config": "default_msvc",
        "target_compatible_with": ["@platforms//os:windows"],
        "linux_x86_64": False,
        "linux_arm64": False,
        "windows_x86_64": True,
        "windows_arm64": True,
    }

def _cuda_tidy_case(name, target, contains, absent):
    return {
        "name": "real_result_clang_tidy_cuda_" + name,
        "target": "//core/quality/testdata/nvcc_syntax:" + target,
        "config": "default",
        "tool": "clang_tidy",
        "capability": "lint",
        "class": "cuda",
        "contains": contains,
        "absent": absent,
        "linux_arm64": True,
    }

NATIVE_CASES = [
    _cc_case("clang_syntax", "typecheck", "clean", "clean", ["core/quality/testdata/clang_syntax/clean.c"], ["undeclared_name", "Fatal error"]),
    _cc_case("clang_syntax", "typecheck", "dirty", "dirty", ["undeclared identifier 'undeclared_name'"], []),
    _cc_case("clang_syntax", "typecheck", "ignored", "ignored", ["unused variable 'reported_value'"], ["hushed_value"]),
    _cc_case("clang_tidy", "lint", "ignored", "tidy_ignored", ["core/quality/testdata/clang_syntax/tidy_ignored.c"], ["readability-else-after-return", "Error"], "cc_tidy"),
    _cc_case("clang_syntax", "typecheck", "two_sources", "two_sources", ["core/quality/testdata/clang_syntax/clean.c", "undeclared identifier 'undeclared_name'"], []),
    _cc_case("clang_tidy", "lint", "clean", "clean", ["core/quality/testdata/clang_syntax/clean.c"], ["readability-else-after-return", "Error"], "cc_tidy") | {"clean": [{"tool": "clang_tidy", "path": "core/quality/testdata/clang_syntax/clean.c"}]},
    _cc_case("clang_tidy", "lint", "dirty", "tidy_dirty", ["readability-else-after-return"], [], "cc_tidy"),
    _cc_case("clang_tidy", "lint", "header", "tidy_header", ["core/quality/testdata/clang_syntax/tidy_header.h", "readability-else-after-return"], ["clang-diagnostic-error"], "cc_tidy"),
    _cc_case("clang_tidy", "lint", "pragma_once", "tidy_pragma_once", ["core/quality/testdata/clang_syntax/tidy_pragma_once.h", "portability-avoid-pragma-once"], ["clang-diagnostic-error"], cls = "cpp"),
    _cc_case("clang_tidy", "lint", "size_clean", "tidy_size_clean", [], ["readability-function-size"]),
    _cc_case("clang_tidy", "lint", "size_dirty", "tidy_size_dirty", ["'many' exceeds recommended size/complexity thresholds", "'grown' exceeds recommended size/complexity thresholds", "readability-function-size"], []),
    _cc_case("clang_syntax", "typecheck", "parse_headers_clean", "parse_headers_clean", ["core/quality/testdata/clang_syntax/dep.h"], ["Fatal error"]) | _NOT_WINDOWS,
    _cc_case("clang_syntax", "typecheck", "parse_headers_c_only", "parse_headers_c_only", ["core/quality/testdata/clang_syntax/c_only.c"], ["incompatible", "Fatal error"]) | _NOT_WINDOWS,
    _cc_case("clang_tidy", "lint", "parse_headers_clean", "parse_headers_clean", ["core/quality/testdata/clang_syntax/dep.h"], ["modernize-redundant-void-arg", "clang-diagnostic-error"], "default") | _NOT_WINDOWS,
    _cc_case("clang_syntax", "typecheck", "parse_headers_dirty", "parse_headers_dirty", ["dirty_header.h", "undeclared identifier 'undeclared_name'"], []) | _NOT_WINDOWS,
    _cc_case("clang_syntax", "typecheck", "cpp_dirty", "dirty_cpp", ["dirty.cc", "undeclared identifier 'undeclared_name'"], [], cls = "cpp"),
    _cc_case("clang_tidy", "lint", "cpp_dirty", "tidy_dirty_cpp", ["tidy_dirty.cc", "readability-else-after-return"], [], "cc_tidy", cls = "cpp"),
    _cc_case("clang_syntax", "typecheck", "included", "includes", ["includes.cc"], ["unknown type name", "Fatal error"], cls = "cpp"),
    _cc_case("clang_format", "format", "textual_dirty", "textual_dirty", ["textual_dirty.inl", "file is not formatted"], [], cls = "cpp"),
    _gcc_case("clang_syntax", "typecheck", "clean", "clean", ["core/quality/testdata/clang_syntax/clean.c"], ["undeclared_name", "Fatal error"]),
    _gcc_case("clang_syntax", "typecheck", "dirty", "dirty", [], []) | {
        "diagnostics": [{"path": "core/quality/testdata/clang_syntax/dirty.c", "start_byte": 98, "tool": "clang_syntax"}],
    },
    _msvc_case("clean", "clean", ["clean.c"], ["undeclared_name", "C2065"]),
    _msvc_case("dirty", "dirty", ["C2065", "undeclared_name"], []),
    _msvc_case("crt", "tidy_crt", ["tidy_crt.c"], ["C1083", "Cannot open include file"]),
    _msvc_case("clean", "clean", ["clean.c"], ["readability-else-after-return", "file not found", "clang-diagnostic-error"], "clang_tidy", "lint", "cc_tidy"),
    _msvc_case("dirty", "tidy_dirty", ["readability-else-after-return"], ["file not found", "clang-diagnostic-error", "TIDY_DEFINE"], "clang_tidy", "lint", "cc_tidy"),
    _msvc_case("crt", "tidy_crt", ["tidy_crt.c"], ["file not found", "clang-diagnostic-error"], "clang_tidy", "lint", "cc_tidy"),
    gated_lint_case("clang_tidy", "c", "cc_gated", "//core/quality/testdata/clang_syntax:tidy_gated", ["core/quality/testdata/clang_syntax/tidy_gated.c"], ["readability-else-after-return", "clang-diagnostic-error"], "cc_tidy"),
    gated_lint_case("clang_tidy", "c", "cc_gated_windows", "//core/quality/testdata/clang_syntax:tidy_gated_windows", ["core/quality/testdata/clang_syntax/tidy_gated.c", "readability-else-after-return"], ["clang-diagnostic-error"], "cc_tidy"),
    _gcc_case("clang_tidy", "lint", "clean", "clean", ["core/quality/testdata/clang_syntax/clean.c"], ["readability-else-after-return", "Error"], "cc_tidy"),
    _objc_case("clean", ["clean.m"], ["undeclared_name", "Fatal error"]),
    _objc_case("dirty", ["undeclared identifier 'undeclared_name'"], []),
    _objc_tidy_case("clean", "clean_objc", ["clean.m"], ["readability-else-after-return", "clang-diagnostic-error", "file not found"]),
    _objc_case("cpp_dirty", ["dirty.mm", "undeclared identifier 'undeclared_name'"], []) | {"class": "objcpp", "target": "//core/quality/testdata/clang_syntax:dirty_objcpp"},
    _objc_tidy_case("cpp_dirty", "tidy_dirty_objcpp", ["tidy_dirty.mm", "readability-else-after-return"], ["file not found"]) | {"class": "objcpp"},
    _objc_tidy_case("dirty", "tidy_dirty_objc", ["readability-else-after-return"], ["file not found"]),
    _nvcc_case("clean", ["nvcc_syntax/clean.cu"], ["__host__", "undefined", "declared but never", "launch_bounds"]),
    _nvcc_case("dirty", ["nvcc_syntax/dirty.cu", "__host__ function"], []),
    _nvcc_case("two_archs", ["nvcc_syntax/two_archs.cu", "177-D"], []),
    _nvcc_case("unreachable", ["nvcc_syntax/unreachable.cu", "128-D"], ["xutility"]),
    _nvcc_case("ignored", ["nvcc_syntax/ignored.cu", "variable \"reported_value\" was declared"], ["variable \"hushed_value\" was declared"]),
    _nvcc_msvc_case("clean", ["nvcc_syntax/clean.cu"], ["__host__", "undefined", "declared but never", "launch_bounds"]),
    _nvcc_msvc_case("dirty", ["nvcc_syntax/dirty.cu", "__host__ function"], []),
    _nvcc_msvc_case("two_archs", ["nvcc_syntax/two_archs.cu", "177-D"], []),
    _nvcc_msvc_case("unreachable", ["nvcc_syntax/unreachable.cu", "128-D"], ["xutility"]),
    _cuda_tidy_case("clean", "clean", ["nvcc_syntax/clean.cu"], ["readability-else-after-return", "clang-diagnostic-error"]),
    _cuda_tidy_case("dirty", "tidy_dirty", ["nvcc_syntax/tidy_dirty.cu", "readability-else-after-return"], ["clang-diagnostic-error"]),
    _cuda_tidy_case("unchecked_malloc", "unchecked_malloc", ["nvcc_syntax/unchecked_malloc.cu", "bugprone-unused-return-value"], ["clang-diagnostic-error"]),
    _cuda_tidy_case("header_only", "pragma_once_header", ["nvcc_syntax/pragma_once.cuh"], ["clang-diagnostic-error", "clang-diagnostic-pragma-once-outside-header"]),
    {
        "name": "real_result_ldc_clean",
        "target": "//core/quality/testdata/d_owned:clean",
        "config": "shared",
        "tool": "ldc",
        "capability": "typecheck",
        "class": "d",
        "contains": ["core/quality/testdata/d_owned/clean.d"],
        "absent": ["undeclared_name", "Fatal error"],
    } | EVERY_PLATFORM,
    {
        "name": "real_result_ldc_dirty",
        "target": "//core/quality/testdata/d_owned:dirty",
        "config": "shared",
        "tool": "ldc",
        "capability": "typecheck",
        "class": "d",
        "contains": ["core/quality/testdata/d_owned/dirty.d", "undeclared_name"],
        "absent": [],
    } | EVERY_PLATFORM,
    {
        "name": "real_result_zig_typecheck_clean",
        "target": "//core/quality/testdata/zig_owned:clean_bin",
        "config": "shared",
        "tool": "zig",
        "capability": "typecheck",
        "class": "zig",
        "contains": ["core/quality/testdata/zig_owned/clean_main.zig"],
        "absent": ["undeclared_name", "Fatal error"],
    } | EVERY_PLATFORM,
    {
        "name": "real_result_zig_typecheck_dirty",
        "target": "//core/quality/testdata/zig_owned:dirty_bin",
        "config": "shared",
        "tool": "zig",
        "capability": "typecheck",
        "class": "zig",
        "contains": ["core/quality/testdata/zig_owned/dirty_main.zig", "undeclared_name"],
        "absent": [],
    } | EVERY_PLATFORM,
    typecheck_case("clang_syntax", "c", "zig_csrcs_clean", "//core/quality/testdata/zig_owned:c_clean_bin", ["core/quality/testdata/zig_owned/twice.c"], ["undeclared identifier", "Fatal error"], config = "default"),
    typecheck_case("clang_syntax", "c", "zig_csrcs_dirty", "//core/quality/testdata/zig_owned:c_dirty_bin", ["core/quality/testdata/zig_owned/dirty_twice.c", "undeclared identifier 'undeclared_name'"], [], config = "default"),
    split_case("swift_lint", "lint", "swift", "clean", "//swift/tests/conformance:conformance", "swift/tests/conformance/Greet.swift", "DoNotUseSemicolons"),
    split_case("swift_lint", "lint", "swift", "dirty", "//swift/tests/conformance:lint_dirty", "swift/tests/conformance/LintDirty.swift", "DoNotUseSemicolons"),
    split_case("swiftlint", "lint", "swift", "clean", "//swift/tests/conformance:conformance", "swift/tests/conformance/Greet.swift", "identical_operands"),
    split_case("swiftlint", "lint", "swift", "dirty", "//swift/tests/conformance:lint_dirty", "swift/tests/conformance/LintDirty.swift", "identical_operands"),
    split_case("cmakelint", "lint", "cmake", "clean", "//cmake/tests/conformance:conformance", "cmake/tests/conformance/clean/CMakeLists.txt", "Do not mix upper and lower case commands"),
    split_case("cmakelint", "lint", "cmake", "dirty", "//cmake/tests/conformance:lint_dirty", "cmake/tests/conformance/lint_dirty/CMakeLists.txt", "Do not mix upper and lower case commands"),
    split_case("zig_ast_check", "lint", "zig", "clean", "//zig/tests/conformance:conformance", "zig/tests/conformance/greet.zig", "unused local constant") | EVERY_PLATFORM,
    split_case("zig_ast_check", "lint", "zig", "dirty", "//zig/tests/conformance:lint_dirty", "zig/tests/conformance/lint_dirty.zig", "unused local constant") | EVERY_PLATFORM,
    split_case("zig_fmt", "format", "zig", "clean", "//zig/tests/conformance:conformance", "zig/tests/conformance/greet.zig", "file is not formatted"),
    split_case("zig_fmt", "format", "zig", "unformatted", "//zig/tests/conformance:format_dirty", "zig/tests/conformance/format_dirty.zig", "file is not formatted"),
    split_case("qmlformat", "format", "qml", "clean", "//core/quality/testdata:qml_clean", "core/quality/testdata/Clean.qml", "file is not formatted", config = "default"),
    split_case("qmlformat", "format", "qml", "unformatted", "//core/quality/testdata:qml_unformatted", "core/quality/testdata/Unformatted.qml", "file is not formatted", config = "default"),
    split_case("qmllint", "lint", "qml", "clean", "//core/quality/testdata:qml_clean", "core/quality/testdata/Clean.qml", "unqualified", config = "default"),
    split_case("qmllint", "lint", "qml", "dirty", "//core/quality/testdata:qml_dirty", "core/quality/testdata/Dirty.qml", "unqualified", config = "default"),
    split_case("qmllint", "typecheck", "qml", "type_dirty", "//core/quality/testdata:qml_type_dirty", "core/quality/testdata/TypeDirty.qml", "incompatible-type", config = "default"),
    split_case("qmllint", "lint", "qml", "void_dirty", "//core/quality/testdata:qml_void", "core/quality/testdata/VoidDirty.qml", "void", config = "default"),
    split_case("fortitude", "lint", "fortran", "clean", "//fortran/tests/conformance:greet", "fortran/tests/conformance/greet.f90", "C001"),
    split_case("fortitude", "lint", "fortran", "dirty", "//fortran/tests/conformance:lint_dirty", "fortran/tests/conformance/lint_dirty.f90", "C001"),
    split_case("swift_format", "format", "swift", "clean", "//swift/tests/conformance:conformance", "swift/tests/conformance/Greet.swift", "file is not formatted"),
    split_case("swift_format", "format", "swift", "unformatted", "//swift/tests/conformance:format_dirty", "swift/tests/conformance/FormatDirty.swift", "file is not formatted"),
    split_case("swift_format", "format", "swift", "upstream_unformatted", "//swift/tests/conformance:upstream_format_dirty", "swift/tests/conformance/FormatDirty.swift", "file is not formatted"),
    split_case("swift_lint", "lint", "swift", "upstream_dirty", "//swift/tests/conformance:upstream_lint_dirty", "swift/tests/conformance/LintDirty.swift", "DoNotUseSemicolons"),
    split_case("swiftc", "typecheck", "swift", "clean", "//swift/tests/conformance:conformance", "swift/tests/conformance/Greet.swift", "cannot find", config = "default") | EVERY_PLATFORM,
    split_case("swiftc", "typecheck", "swift", "dirty", "//swift/tests/conformance:type_dirty", "swift/tests/conformance/TypeDirty.swift", "cannot find", config = "default") | EVERY_PLATFORM,
    typecheck_case("swiftc", "swift", "ignored", "//swift/tests/conformance:ignored_warnings", ["'oldReported()' is deprecated"], ["'oldHushed()' is deprecated", "Fatal error"], config = "default") | EVERY_PLATFORM,
    typecheck_case("flang", "fortran", "clean", "//fortran/tests/conformance:greet", ["fortran/tests/conformance/greet.f90"], ["undeclared_name", "Fatal error"]) | EVERY_PLATFORM,
    typecheck_case("flang", "fortran", "dirty", "//core/quality/testdata/fortran_owned:dirty", ["core/quality/testdata/fortran_owned/dirty.f90", "undeclared_name"], ["Fatal error"]) | EVERY_PLATFORM,
]
