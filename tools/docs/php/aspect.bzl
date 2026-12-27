"""PHP documentation shard aspect."""

load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//php/private:providers.bzl", _PhpInfo = "PhpInfo")
load("//php/private/toolchain:php.bzl", _PHP_EXEC_TOOLCHAIN = "EXEC_TOOLCHAIN_TYPE")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/php:shard.bzl", "php_shard_action")

visibility(["//core/quality/testdata", "//php/private"])

PHP_DOCS_ATTRS = DOCS_ATTRS

def _php_docs_shard(target, ctx):
    if _PhpInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    own = [f for f in getattr(ctx.rule.files, "srcs", []) if f.extension == "php"]
    if not own or ctx.toolchains[_PHP_EXEC_TOOLCHAIN] == None:
        return None
    return php_shard_action(ctx, own, docs_package(ctx), "_dx_docs/" + ctx.label.name, helper_target(ctx.attr._php_phar).files.to_list()[0], ctx.file._php_driver, helper_target(ctx.attr._php_extract).files_to_run)

def _real_php_docs_aspect_impl(target, ctx):
    action = _php_docs_shard(target, ctx)
    return docs_shard_groups(ctx, action.shard, groups = action.groups) if action else []

real_php_docs_aspect = aspect(
    implementation = _real_php_docs_aspect_impl,
    doc = "Puts the PHP docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("php"),
    attrs = {
        "_php_driver": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/php:php_dump.php"),
        ),
        "_php_extract": helper_attr("php_extract"),
        "_php_phar": helper_attr("phpdocumentor"),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(_PHP_EXEC_TOOLCHAIN, mandatory = False),
    ],
)

php_library_docs = docs_rule(real_php_docs_aspect)
