"""PHP real quality aspects."""

load("//core:rlocation.bzl", "external_path")
load("//core/quality:family_hooks.bzl", "LISTED_ONLY", "stage", "without")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//php/private:providers.bzl", "PhpInfo", "PhpTestInfo")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "phpcs": {
        "fallback": "@rules_dx//config:tool_phpcs_default",
        "kind": "setting",
        "resources": "medium",
    },
    "phpstan": {
        "fallback": "@rules_dx//config:tool_phpstan_default",
        "kind": "setting",
        "resources": "medium",
    },
}

_PHPSTAN_ATTRS = {
    "_phpstan_autoload": helper_attr("phpstan_autoload"),
    "_phpstan_deprecation_rules": helper_attr("phpstan_deprecation_rules"),
    "_phpstan_strict_rules": helper_attr("phpstan_strict_rules"),
}

SHARD_SPECS = {
    "real_php_typecheck": {
        "extra_attrs": _PHPSTAN_ATTRS,
    },
}

def _phpstan_scan_line(f):
    return "dx-phpstan/scan/" + external_path(f.short_path) + "\t" + f.path

def _phpstan_pkg_line(f):
    if not f.is_directory and not f.path.endswith(".php"):
        return None
    return "dx-phpstan/pkg/" + external_path(f.short_path) + "\t" + f.path

def _phpstan_hook(target, ctx, resolved, _capability, _what, _shared):
    if PhpInfo not in target:
        return without(resolved, "phpstan", LISTED_ONLY)

    info = target[PhpInfo]
    tool_files = []
    inputs = []
    stage(tool_files, inputs, "dx-phpstan/ext/autoload.php", helper_target(ctx.attr._phpstan_autoload).files.to_list()[0])
    if PhpTestInfo in target:
        for phar in target[PhpTestInfo].framework_phars:
            stage(tool_files, inputs, "dx-phpstan/ext/phars/" + phar.basename, phar)
    for f in helper_target(ctx.attr._phpstan_deprecation_rules).files.to_list():
        stage(tool_files, inputs, "vendor/phpstan/phpstan-deprecation-rules/" + f.short_path.split("/", 2)[2], f)
    for f in helper_target(ctx.attr._phpstan_strict_rules).files.to_list():
        stage(tool_files, inputs, "vendor/phpstan/phpstan-strict-rules/" + f.short_path.split("/", 2)[2], f)
    return real_context(
        tool_files = tool_files,
        inputs = inputs,
        dep_lists = [
            (depset(transitive = [info.transitive_srcs, info.autoload_files]), _phpstan_scan_line),
            (info.package_files, _phpstan_pkg_line),
        ],
    )

HOOK_ORDER = ["phpstan"]

HOOKS = {"phpstan": _phpstan_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "php",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_php_lint_aspect = real_make_aspect(_CFG, "real_php_lint")

real_php_typecheck_aspect = real_make_aspect(_CFG, "real_php_typecheck")
