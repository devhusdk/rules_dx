"""Rule factory that exposes one output group a docs aspect builds for a target."""

visibility(["//tools/docs/julia", "//tools/docs/ruby", "//tools/docs/rust"])

def _docs_shard_files_impl(ctx):
    return [DefaultInfo(files = ctx.attr.target[OutputGroupInfo][ctx.attr.group])]

def docs_shard_files_rule(aspect):
    """Returns a rule that exposes one output group the given docs aspect builds for its target."""
    return rule(
        implementation = _docs_shard_files_impl,
        doc = "Exposes one output group that the docs aspect builds for a target.",
        attrs = {
            "group": attr.string(default = "dx_docs_shards"),
            "target": attr.label(aspects = [aspect], mandatory = True),
        },
    )
