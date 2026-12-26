"""The check rules of the public JavaScript, TypeScript, Svelte, Vue, Astro and MDX macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/core.bzl", "BIOME_MEMBER", "LINT_MEMBER", "SCHEMA_CHECK_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//javascript/private:source_specs.bzl", "JS_LIBRARY_SOURCE_SPECS")
load(":js.bzl", _JS_MEMBER = "MEMBER")

visibility(["//javascript/private", "//typescript/private"])

_WEB_MEMBERS = [_JS_MEMBER, BIOME_MEMBER, LINT_MEMBER, SCHEMA_CHECK_MEMBER, _TEXT_MEMBER]

_web_format_aspect = dx_check_aspect("format", _WEB_MEMBERS)
_web_lint_aspect = dx_check_aspect("lint", _WEB_MEMBERS)
_web_typecheck_aspect = dx_check_aspect("typecheck", _WEB_MEMBERS)

_web_format_check = dx_check_rule("format", _web_format_aspect)
_web_lint_check = dx_check_rule("lint", _web_lint_aspect)
_web_typecheck_check = dx_check_rule("typecheck", _web_typecheck_aspect)

_javascript_format_aspect = dx_check_aspect("format", _WEB_MEMBERS, JS_LIBRARY_SOURCE_SPECS)
_javascript_lint_aspect = dx_check_aspect("lint", _WEB_MEMBERS, JS_LIBRARY_SOURCE_SPECS)
_javascript_typecheck_aspect = dx_check_aspect("typecheck", _WEB_MEMBERS, JS_LIBRARY_SOURCE_SPECS)

_javascript_format_check = dx_check_rule("format", _javascript_format_aspect)
_javascript_lint_check = dx_check_rule("lint", _javascript_lint_aspect)
_javascript_typecheck_check = dx_check_rule("typecheck", _javascript_typecheck_aspect)

JAVASCRIPT_CHECKS = {
    "format": _javascript_format_check,
    "lint": _javascript_lint_check,
    "typecheck": _javascript_typecheck_check,
}

WEB_CHECKS = {
    "format": _web_format_check,
    "lint": _web_lint_check,
    "typecheck": _web_typecheck_check,
}
