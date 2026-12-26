"""The check rules of the public Qt macros."""

load("//cc/private/quality:cc.bzl", _QT_MEMBER = "QT_MEMBER")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")

visibility(["//qt/private"])

_MEMBERS = [_QT_MEMBER, _TEXT_MEMBER]

_qt_format_aspect = dx_check_aspect("format", _MEMBERS)
_qt_lint_aspect = dx_check_aspect("lint", _MEMBERS)
_qt_typecheck_aspect = dx_check_aspect("typecheck", _MEMBERS)

_qt_format_check = dx_check_rule("format", _qt_format_aspect)
_qt_lint_check = dx_check_rule("lint", _qt_lint_aspect)
_qt_typecheck_check = dx_check_rule("typecheck", _qt_typecheck_aspect)

QT_CHECKS = {
    "format": _qt_format_check,
    "lint": _qt_lint_check,
    "typecheck": _qt_typecheck_check,
}
