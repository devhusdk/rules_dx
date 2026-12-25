"""The rule that renders the public Starlark API into API pages."""

load(":render.bzl", "DocsApiInfo")

visibility("private")

def _starlark_api_impl(ctx):
    name = ctx.label.name
    tree = ctx.actions.declare_directory(name)
    summary = ctx.actions.declare_file(name + "_SUMMARY.md")
    api = ctx.actions.declare_file(name + "_api.md")
    args = ctx.actions.args()
    args.add("starlark_api")
    args.add_all(ctx.files.modules, before_each = "--module")
    args.add_all(ctx.files.wrapped, before_each = "--wrapped")
    args.add_all(["%s=%s" % title for title in ctx.attr.languages.items()], before_each = "--guide")
    args.add_all(["%s=%s" % title for title in ctx.attr.areas.items()], before_each = "--group")
    args.add("--common", ctx.file.common_attributes)
    args.add("--source-url", ctx.attr.source_url)
    args.add("--upstream", ctx.file.upstream)
    args.add("--upstream-map", ctx.file.upstream_map)
    args.add("--upstream-notes", ctx.file.upstream_notes)
    args.add("--summary", summary)
    args.add("--api", api)
    args.add("--api-tree", tree.path)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = ctx.files.modules + ctx.files.wrapped + [ctx.file.common_attributes, ctx.file.upstream, ctx.file.upstream_map, ctx.file.upstream_notes],
        outputs = [tree, summary, api],
        mnemonic = "DxStarlarkApi",
        progress_message = "Rendering the Starlark API reference of %{label}",
    )
    return [
        DefaultInfo(files = depset([tree, summary, api])),
        DocsApiInfo(api = api, summary = summary, tree = tree),
    ]

starlark_api = rule(
    implementation = _starlark_api_impl,
    doc = "Renders starlark_doc_extract outputs into one page per language and per symbol.",
    provides = [DocsApiInfo],
    attrs = {
        "areas": attr.string_dict(doc = "Titles of the directories that belong to no language, by directory."),
        "common_attributes": attr.label(doc = "The page that explains the attributes most rules share.", allow_single_file = [".md"], mandatory = True),
        "languages": attr.string_dict(doc = "Titles of the languages that have a guide page, by directory.", mandatory = True),
        "modules": attr.label_list(doc = "starlark_doc_extract outputs.", allow_files = [".binaryproto"], mandatory = True),
        "source_url": attr.string(doc = "URL prefix that source paths link under.", mandatory = True),
        "upstream": attr.label(doc = "starlark_doc_extract output of the rules that public rules pass attributes on to.", allow_single_file = [".binaryproto"], mandatory = True),
        "upstream_map": attr.label(doc = "Which public rule each upstream rule becomes.", allow_single_file = [".json"], mandatory = True),
        "upstream_notes": attr.label(doc = "Which upstream attributes a public rule does not take.", allow_single_file = [".json"], mandatory = True),
        "wrapped": attr.label_list(doc = "starlark_doc_extract outputs of the rules that public macros of the same name wrap.", allow_files = [".binaryproto"]),
        "_tool": attr.label(cfg = "exec", default = Label("//tools/docs/starlark:starlark_api"), executable = True),
    },
)
