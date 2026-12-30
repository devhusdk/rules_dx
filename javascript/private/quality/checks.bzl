"""The check rules of the public JavaScript, TypeScript, Svelte, Vue, Astro and MDX macros."""

load("//core/quality:checks.bzl", "dx_check_aspects", "dx_check_rules")
load("//core/quality:families/core.bzl", "BIOME_MEMBER", "LINT_MEMBER", "SCHEMA_CHECK_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//javascript/private:source_specs.bzl", "JSON_SPECS", "JS_LIBRARY_SOURCE_SPECS", "JS_SOURCE_EXTS", "JS_SOURCE_SPECS", "TS_SOURCE_SPECS", "WEB_APP_HTML_SPEC", "WEB_APP_TEXT_SPEC")
load(":js.bzl", _JS_MEMBER = "MEMBER")
load(":tsc.bzl", "FRAMEWORKS")

visibility(["//core/quality/testdata/config_files", "//javascript/private", "//javascript/private/deno", "//typescript/private"])

_MEMBERS = [_JS_MEMBER, BIOME_MEMBER, LINT_MEMBER, SCHEMA_CHECK_MEMBER, _TEXT_MEMBER]

def _classes(specs):
    return [spec[0] for spec in specs]

_javascript_format_aspect, _javascript_lint_aspect, _javascript_typecheck_aspect = dx_check_aspects(_MEMBERS, _classes(JS_SOURCE_SPECS))
_javascript_format_check, _javascript_lint_check, _javascript_typecheck_check = dx_check_rules([_javascript_format_aspect, _javascript_lint_aspect, _javascript_typecheck_aspect])

_javascript_library_format_aspect, _javascript_library_lint_aspect, _javascript_library_typecheck_aspect = dx_check_aspects(_MEMBERS, _classes(JS_LIBRARY_SOURCE_SPECS + TS_SOURCE_SPECS))
_javascript_library_format_check, _javascript_library_lint_check, _javascript_library_typecheck_check = dx_check_rules([_javascript_library_format_aspect, _javascript_library_lint_aspect, _javascript_library_typecheck_aspect])

_typescript_format_aspect, _typescript_lint_aspect, _typescript_typecheck_aspect = dx_check_aspects(_MEMBERS, _classes(TS_SOURCE_SPECS))
_typescript_format_check, _typescript_lint_check, _typescript_typecheck_check = dx_check_rules([_typescript_format_aspect, _typescript_lint_aspect, _typescript_typecheck_aspect])

_typescript_config_format_aspect, _typescript_config_lint_aspect, _typescript_config_typecheck_aspect = dx_check_aspects(_MEMBERS, _classes(JSON_SPECS))
_typescript_config_format_check, _typescript_config_lint_check, _typescript_config_typecheck_check = dx_check_rules([_typescript_config_format_aspect, _typescript_config_lint_aspect, _typescript_config_typecheck_aspect])

_web_app_format_aspect, _web_app_lint_aspect, _web_app_typecheck_aspect = dx_check_aspects(_MEMBERS, _classes([WEB_APP_HTML_SPEC, WEB_APP_TEXT_SPEC]))
_web_app_format_check, _web_app_lint_check, _web_app_typecheck_check = dx_check_rules([_web_app_format_aspect, _web_app_lint_aspect, _web_app_typecheck_aspect])

_astro_format_aspect, _astro_lint_aspect, _astro_typecheck_aspect = dx_check_aspects(_MEMBERS, ["astro"])
_astro_format_check, _astro_lint_check, _astro_typecheck_check = dx_check_rules([_astro_format_aspect, _astro_lint_aspect, _astro_typecheck_aspect])

_mdx_format_aspect, _mdx_lint_aspect, _mdx_typecheck_aspect = dx_check_aspects(_MEMBERS, ["mdx"])
_mdx_format_check, _mdx_lint_check, _mdx_typecheck_check = dx_check_rules([_mdx_format_aspect, _mdx_lint_aspect, _mdx_typecheck_aspect])

_svelte_format_aspect, _svelte_lint_aspect, _svelte_typecheck_aspect = dx_check_aspects(_MEMBERS, ["svelte"])
_svelte_format_check, _svelte_lint_check, _svelte_typecheck_check = dx_check_rules([_svelte_format_aspect, _svelte_lint_aspect, _svelte_typecheck_aspect])

_vue_format_aspect, _vue_lint_aspect, _vue_typecheck_aspect = dx_check_aspects(_MEMBERS, ["vue"])
_vue_format_check, _vue_lint_check, _vue_typecheck_check = dx_check_rules([_vue_format_aspect, _vue_lint_aspect, _vue_typecheck_aspect])

_typed_framework_format_aspect, _typed_framework_lint_aspect, _typed_framework_typecheck_aspect = dx_check_aspects(_MEMBERS, FRAMEWORKS + _classes(TS_SOURCE_SPECS))
_typed_framework_format_check, _typed_framework_lint_check, _typed_framework_typecheck_check = dx_check_rules([_typed_framework_format_aspect, _typed_framework_lint_aspect, _typed_framework_typecheck_aspect])

JAVASCRIPT_CHECKS = {
    "format": _javascript_format_check,
    "lint": _javascript_lint_check,
    "typecheck": _javascript_typecheck_check,
}

_JAVASCRIPT_LIBRARY_CHECKS = {
    "format": _javascript_library_format_check,
    "lint": _javascript_library_lint_check,
    "typecheck": _javascript_library_typecheck_check,
}

TYPESCRIPT_CHECKS = {
    "format": _typescript_format_check,
    "lint": _typescript_lint_check,
    "typecheck": _typescript_typecheck_check,
}

TYPESCRIPT_CONFIG_CHECKS = {
    "format": _typescript_config_format_check,
    "lint": _typescript_config_lint_check,
    "typecheck": _typescript_config_typecheck_check,
}

WEB_APP_CHECKS = {
    "format": _web_app_format_check,
    "lint": _web_app_lint_check,
    "typecheck": _web_app_typecheck_check,
}

_FRAMEWORK_CHECKS = {
    "astro": {
        "format": _astro_format_check,
        "lint": _astro_lint_check,
        "typecheck": _astro_typecheck_check,
    },
    "mdx": {
        "format": _mdx_format_check,
        "lint": _mdx_lint_check,
        "typecheck": _mdx_typecheck_check,
    },
    "svelte": {
        "format": _svelte_format_check,
        "lint": _svelte_lint_check,
        "typecheck": _svelte_typecheck_check,
    },
    "vue": {
        "format": _vue_format_check,
        "lint": _vue_lint_check,
        "typecheck": _vue_typecheck_check,
    },
}

_TYPED_FRAMEWORK_CHECKS = {
    "format": _typed_framework_format_check,
    "lint": _typed_framework_lint_check,
    "typecheck": _typed_framework_typecheck_check,
}

def _only(srcs, types, extensions):
    """Reports whether a target without types has only sources that end in one of these extensions."""
    return not types and type(srcs) == "list" and all([type(src) == "string" and src.endswith(tuple(extensions)) for src in srcs])

def framework_checks(language, srcs, types):
    """Returns the check rule of each kind for a library of this framework with these srcs and types, with the tools of TypeScript unless every file is one of the framework."""
    return _FRAMEWORK_CHECKS[language] if _only(srcs, types, ["." + language]) else _TYPED_FRAMEWORK_CHECKS

def javascript_checks(srcs, types = None):
    """Returns the check rule of each kind for a target with these srcs and types, with the tools of declarations, stylesheets, HTML, GraphQL and JSON unless every file is a JavaScript file."""
    return JAVASCRIPT_CHECKS if _only(srcs, types, JS_SOURCE_EXTS) else _JAVASCRIPT_LIBRARY_CHECKS
