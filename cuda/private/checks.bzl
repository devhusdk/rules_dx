"""The check rules of the public CUDA macros."""

load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")

visibility(["//cuda/private"])

CUDA_SOURCE_SPECS = [
    ("cuda", ["cu", "cuh"]),
    ("c", ["h"]),
    ("cpp", ["hh", "hpp", "hxx"]),
]

_MEMBERS = [_CC_MEMBER, _TEXT_MEMBER]

_cuda_format_aspect = dx_check_aspect("format", _MEMBERS, CUDA_SOURCE_SPECS)
_cuda_lint_aspect = dx_check_aspect("lint", _MEMBERS, CUDA_SOURCE_SPECS)
_cuda_typecheck_aspect = dx_check_aspect("typecheck", _MEMBERS, CUDA_SOURCE_SPECS)

_cuda_format_check = dx_check_rule("format", _cuda_format_aspect)
_cuda_lint_check = dx_check_rule("lint", _cuda_lint_aspect)
_cuda_typecheck_check = dx_check_rule("typecheck", _cuda_typecheck_aspect)

CUDA_CHECKS = {
    "format": _cuda_format_check,
    "lint": _cuda_lint_check,
    "typecheck": _cuda_typecheck_check,
}
