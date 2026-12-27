"""The check rules of the public JavaScript, TypeScript, Svelte, Vue, Astro and MDX macros."""

load("//core/quality:checks.bzl", "dx_check_aspects", "dx_check_rules")
load("//core/quality:families/core.bzl", "BIOME_MEMBER", "LINT_MEMBER", "SCHEMA_CHECK_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//javascript/private:source_specs.bzl", "JSON_SPECS", "JS_LIBRARY_SOURCE_SPECS", "JS_SOURCE_EXTS", "JS_SOURCE_SPECS", "TS_SOURCE_SPECS", "WEB_APP_HTML_SPEC", "WEB_APP_TEXT_SPEC")
load(":js.bzl", _JS_MEMBER = "MEMBER")

visibility(["//core/quality/testdata/config_files", "//javascript/private", "//typescript/private"])

_MEMBERS = [_JS_MEMBER, BIOME_MEMBER, LINT_MEMBER, SCHEMA_CHECK_MEMBER, _TEXT_MEMBER]

def _classes(specs):
    return [spec[0] for spec in specs]

_javascript_format_aspect, _javascript_lint_aspect, _javascript_typecheck_aspect = dx_check_aspects(_MEMBERS, _classes(JS_SOURCE_SPECS))
_javascript_format_check, _javascript_lint_check, _javascript_typecheck_check = dx_check_rules([_javascript_format_aspect, _javascript_lint_aspect, _javascript_typecheck_aspect])

_javascript_library_format_aspect, _javascript_library_lint_aspect, _javascript_library_typecheck_aspect = dx_check_aspects(_MEMBERS, _classes(JS_LIBRARY_SOURCE_SPECS))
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

FRAMEWORK_CHECKS = {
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

def javascript_checks(srcs):
    """Returns the check rule of each kind for a target with these srcs, with the tools of stylesheets, HTML, GraphQL and JSON unless every source is a JavaScript file."""
    only_javascript = type(srcs) == "list" and all([type(src) == "string" and src.endswith(tuple(JS_SOURCE_EXTS)) for src in srcs])
    return JAVASCRIPT_CHECKS if only_javascript else _JAVASCRIPT_LIBRARY_CHECKS
