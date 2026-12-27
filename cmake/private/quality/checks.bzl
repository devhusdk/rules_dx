"""The check rules of cmake_library."""

load("//cmake/private:library.bzl", "CMAKE")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":cmake.bzl", _CMAKE_MEMBER = "MEMBER")

visibility(["//cmake/private"])

_CMAKE_SPECS = [(CMAKE,)]

_CMAKE_MEMBERS = [_CMAKE_MEMBER, _TEXT_MEMBER]

_cmake_format_aspect = dx_check_aspect("format", _CMAKE_MEMBERS, _CMAKE_SPECS)
_cmake_lint_aspect = dx_check_aspect("lint", _CMAKE_MEMBERS, _CMAKE_SPECS)
_cmake_typecheck_aspect = dx_check_aspect("typecheck", _CMAKE_MEMBERS, _CMAKE_SPECS)

_cmake_format_check = dx_check_rule("format", _cmake_format_aspect)
_cmake_lint_check = dx_check_rule("lint", _cmake_lint_aspect)
_cmake_typecheck_check = dx_check_rule("typecheck", _cmake_typecheck_aspect)

CMAKE_CHECKS = {
    "format": _cmake_format_check,
    "lint": _cmake_lint_check,
    "typecheck": _cmake_typecheck_check,
}
