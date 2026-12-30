"""The check rules of the public Qt macros."""

load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER")
load("//core/quality:checks.bzl", "dx_check_aspects", "dx_check_rules")
load("//core/quality:families/core.bzl", "LINT_MEMBER", _CORE_TOOLS = "TOOLS")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_member")
load("//javascript/private/quality:js.bzl", _JS_MEMBER = "MEMBER")
load("//rust/private/quality:checks.bzl", "RUST_CHECK_ASPECTS")
load(":platform.bzl", "QT_PLATFORM_TRANSITION")

visibility(["//qt/private", "//qt/tests"])

_CC_AND_QML_SPECS = [
    ("c", ["c", "h"]),
    ("cpp", ["cc", "cpp", "cxx", "hh", "hpp", "hxx"]),
    ("qml", ["qml"]),
]

_SCRIPT_EXTENSIONS = ["js", "mjs"]

QT_SOURCE_SPECS = _CC_AND_QML_SPECS + [("javascript", _SCRIPT_EXTENSIONS)]

_MEMBERS = [_CC_MEMBER, _TEXT_MEMBER]

_NOT_IN_SCRIPTS = ["noUndeclaredVariables", "noUnusedVariables"]

def _biome_hook(_target, _ctx, _resolved, capability, _what, _shared):
    """Turns off the rules that do not know the globals of the QML engine, or that QML files use the functions of a script."""
    if capability != "lint":
        return real_context()
    return real_context(options = {"args": ["--skip=lint/correctness/" + rule for rule in _NOT_IN_SCRIPTS]})

_BIOME_MEMBER = real_member(real_config(
    tools = {"biome": _CORE_TOOLS["biome"]},
    hook_order = ["biome"],
    context_hooks = {"biome": _biome_hook},
))

_SCRIPT_MEMBERS = [_CC_MEMBER, _JS_MEMBER, _BIOME_MEMBER, LINT_MEMBER, _TEXT_MEMBER]

def _classes(specs):
    return [spec[0] for spec in specs]

_qt_format_aspect, _qt_lint_aspect, _qt_typecheck_aspect = dx_check_aspects(_MEMBERS, _classes(_CC_AND_QML_SPECS))
_qt_format_check, _qt_lint_check, _qt_typecheck_check = dx_check_rules([_qt_format_aspect, _qt_lint_aspect, _qt_typecheck_aspect], QT_PLATFORM_TRANSITION)

_qt_script_format_aspect, _qt_script_lint_aspect, _qt_script_typecheck_aspect = dx_check_aspects(_SCRIPT_MEMBERS, _classes(QT_SOURCE_SPECS))
_qt_script_format_check, _qt_script_lint_check, _qt_script_typecheck_check = dx_check_rules([_qt_script_format_aspect, _qt_script_lint_aspect, _qt_script_typecheck_aspect], QT_PLATFORM_TRANSITION)

_qt_rust_format_check, _qt_rust_lint_check, _qt_rust_typecheck_check = dx_check_rules(RUST_CHECK_ASPECTS, QT_PLATFORM_TRANSITION)

QT_RUST_CHECKS = {
    "format": _qt_rust_format_check,
    "lint": _qt_rust_lint_check,
    "typecheck": _qt_rust_typecheck_check,
}

QT_CHECKS = {
    "format": _qt_format_check,
    "lint": _qt_lint_check,
    "typecheck": _qt_typecheck_check,
}

_QT_SCRIPT_CHECKS = {
    "format": _qt_script_format_check,
    "lint": _qt_script_lint_check,
    "typecheck": _qt_script_typecheck_check,
}

def qt_library_checks(qml_srcs):
    """Returns the check rule of each kind for a library with these qml_srcs, with the JavaScript tools unless every one of them is a QML file."""
    only_qml = type(qml_srcs) == "list" and all([type(src) == "string" and src.endswith(".qml") for src in qml_srcs])
    return QT_CHECKS if only_qml else _QT_SCRIPT_CHECKS
