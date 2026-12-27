"""Ruby documentation shard aspect."""

load("@rules_ruby//ruby/private:providers.bzl", _RubyFilesInfo = "RubyFilesInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/ruby:shard.bzl", "RubyDocShardInfo", "ruby_shard_action")

visibility(["//core/quality/testdata", "//ruby/private"])

RUBY_DOCS_ATTRS = DOCS_ATTRS | {"docs_deps": attr.label_list(providers = [_RubyFilesInfo], doc = "Libraries this one includes or subclasses from; the API reference links to their classes and modules.")}

_RUBY_TOOLCHAIN = "@rules_ruby//ruby:toolchain_type"

def _ruby_docs_shard(target, ctx):
    if _RubyFilesInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    own = [f for f in getattr(ctx.rule.files, "srcs", []) if f.extension == "rb"]
    if not own or ctx.toolchains[_RUBY_TOOLCHAIN] == None:
        return None
    deps = [dep[RubyDocShardInfo] for dep in getattr(ctx.rule.attr, "docs_deps", []) if RubyDocShardInfo in dep]
    yard = helper_target(ctx.attr._ruby_yard).files
    return ruby_shard_action(ctx, own, target[_RubyFilesInfo].transitive_srcs, deps, docs_package(ctx), "_dx_docs/" + ctx.label.name, yard, helper_target(ctx.attr._ruby_yard_rb).files.to_list()[0], ctx.file._ruby_driver, helper_target(ctx.attr._ruby_extract).files_to_run)

def _real_ruby_docs_aspect_impl(target, ctx):
    action = _ruby_docs_shard(target, ctx)
    if not action:
        return []
    return docs_shard_groups(ctx, action.shard, groups = action.groups) + [RubyDocShardInfo(files = action.own, package = docs_package(ctx))]

real_ruby_docs_aspect = aspect(
    implementation = _real_ruby_docs_aspect_impl,
    doc = "Puts the Ruby docs shard of a target in dx_results and dx_docs_shards.",
    attr_aspects = ["docs_deps"],
    propagation_predicate = language_helper_admits("ruby"),
    attrs = {
        "_ruby_driver": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/ruby:yard_dump.rb"),
        ),
        "_ruby_extract": helper_attr("ruby_extract"),
        "_ruby_yard": helper_attr("yard_files"),
        "_ruby_yard_rb": helper_attr("yard_script"),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(_RUBY_TOOLCHAIN, mandatory = False),
    ],
)

ruby_library_docs = docs_rule(real_ruby_docs_aspect)
