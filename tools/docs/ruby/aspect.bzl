"""Ruby documentation shard aspect."""

load("@rules_ruby//ruby/private:providers.bzl", _RubyFilesInfo = "RubyFilesInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/ruby:defs.bzl", "ruby_shard_action")

visibility(["//core/quality/testdata", "//ruby/private", "//tools/docs/ruby/fixture"])

RUBY_DOCS_ATTRS = DOCS_ATTRS

_RUBY_TOOLCHAIN = "@rules_ruby//ruby:toolchain_type"

def _ruby_docs_shard(target, ctx):
    if _RubyFilesInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    own = [f for f in getattr(ctx.rule.files, "srcs", []) if f.extension == "rb"]
    if not own or ctx.toolchains[_RUBY_TOOLCHAIN] == None:
        return None
    yard = ctx.attr._ruby_yard[DefaultInfo].files
    return ruby_shard_action(ctx, own, target[_RubyFilesInfo].transitive_srcs, [], docs_package(ctx), "_dx_docs/" + ctx.label.name, yard, ctx.file._ruby_yard_rb, ctx.file._ruby_driver, ctx.executable._ruby_extract).shard

def _real_ruby_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _ruby_docs_shard(target, ctx))

real_ruby_docs_aspect = aspect(
    implementation = _real_ruby_docs_aspect_impl,
    doc = "Puts the Ruby docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("ruby"),
    attrs = {
        "_ruby_driver": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/ruby:yard_dump.rb"),
        ),
        "_ruby_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:ruby_extract"),
            executable = True,
        ),
        "_ruby_yard": attr.label(
            default = Label("@dx_yard//:lib"),
        ),
        "_ruby_yard_rb": attr.label(
            allow_single_file = True,
            default = Label("@dx_yard//:lib/yard.rb"),
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(_RUBY_TOOLCHAIN, mandatory = False),
    ],
)

ruby_library_docs = docs_rule(real_ruby_docs_aspect)
