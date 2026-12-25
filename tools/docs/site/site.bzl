"""Docs site rules that render DocIr shards and prose with mdBook."""

load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils_copy")
load("//tools/docs:aspect.bzl", "real_docs_aspect")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo")
load(":render.bzl", "DocsApiInfo", "mdbook_site", "mdbook_text")

visibility(["//..."])

def site_summary_name(name):
    """Returns the mdBook SUMMARY output name for one aggregate."""
    return name + "_SUMMARY.md"

def site_api_name(name):
    """Returns the generated API pages output name for one aggregate."""
    return name + "_api.md"

def site_records_name(name):
    """Returns the search-records output name for one aggregate."""
    return name + "_search_records.json"

def _library_shards(libraries):
    shards = []
    for library in libraries:
        if DocsShardInfo in library:
            shards.append(library[DocsShardInfo].shard)
            continue
        found = library[OutputGroupInfo].dx_docs_shards.to_list()
        if not found:
            fail("docs_site: {} has no docs shard".format(library.label))
        shards += found
    return shards

def _docs_api_impl(ctx):
    name = ctx.label.name
    tree = ctx.actions.declare_directory(name)
    summary = ctx.actions.declare_file(site_summary_name(name))
    api = ctx.actions.declare_file(site_api_name(name))
    records = ctx.actions.declare_file(site_records_name(name))
    shards = _library_shards(ctx.attr.libraries)
    args = ctx.actions.args()
    args.add("site_aggregate")
    args.add_all(shards, before_each = "--shard")
    if ctx.attr.source_url:
        args.add("--source-url", ctx.attr.source_url)
    args.add("--summary", summary)
    args.add("--api", api)
    args.add("--api-tree", tree.path)
    args.add("--records", records)
    ctx.actions.run(
        executable = ctx.executable._aggregate,
        arguments = [args],
        inputs = shards,
        outputs = [tree, summary, api, records],
        mnemonic = "DxDocsAggregate",
        progress_message = "Rendering the API reference of %{label}",
    )
    checked = ctx.actions.declare_file(name + ".checked")
    check = ctx.actions.args()
    check.add(ctx.executable._check)
    check.add(checked)
    check.add("site_check")
    check.add("--book", ctx.file.book_toml)
    check.add("--api", api)
    check.add("--records", records)
    check.add_all(shards, before_each = "--shard")
    check.add_all(ctx.files.prose, before_each = "--prose")

    ctx.actions.run_shell(
        command = "check=$1; out=$2; shift 2; \"$check\" \"$@\" && : > \"$out\"",
        arguments = [check],
        inputs = shards + ctx.files.prose + [ctx.file.book_toml, api, records],
        tools = [ctx.executable._check],
        outputs = [checked],
        mnemonic = "DxDocsCheck",
        progress_message = "Checking the links of %{label}",
    )
    return [
        DefaultInfo(files = depset([tree, summary, api, records])),
        DocsApiInfo(api = api, records = records, summary = summary, tree = tree),
        OutputGroupInfo(
            _validation = depset([checked]),
            api = depset([api]),
            records = depset([records]),
            summary = depset([summary]),
        ),
    ]

def make_docs_api(aspects = []):
    """Returns a docs_api rule whose libraries also get the given language docs aspects."""
    return rule(
        doc = "Renders the API of libraries into API pages and checks the site's links.",
        implementation = _docs_api_impl,
        attrs = _docs_api_attrs([real_docs_aspect] + aspects),
        provides = [DocsApiInfo],
    )

def _docs_api_attrs(aspects):
    return {
        "book_toml": attr.label(doc = "The book's book.toml.", allow_single_file = True, mandatory = True),
        "prose": attr.label_list(doc = "The prose pages beside the API reference.", allow_files = [".md"], mandatory = True),
        "libraries": attr.label_list(doc = "The libraries to document, or targets that already return a DocsShardInfo.", mandatory = True, aspects = aspects),
        "source_url": attr.string(doc = "URL prefix that source paths link under."),
        "_aggregate": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:site_aggregate"),
            executable = True,
        ),
        "_check": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:site_check"),
            executable = True,
        ),
    }

docs_api = make_docs_api()

def docs_site_targets(docs_api_rule, name, libraries, prose, book_toml, prose_route, source_url, testonly):
    """Declares the API, summary and site targets of one docs site."""
    docs_api_rule(
        name = name + "_docs",
        testonly = testonly,
        book_toml = book_toml,
        prose = prose,
        libraries = libraries,
        source_url = source_url,
    )
    mdbook_text(
        name = name + "_SUMMARY",
        testonly = testonly,
        out = name + "_SUMMARY.md",
        text = "# Summary\n\n- [Prose](" + prose_route + ")\n",
    )
    mdbook_site(
        name = name,
        testonly = testonly,
        api = ":" + name + "_docs",
        book_toml = book_toml,
        pages = prose,
        routes = [prose_route],
        summary = ":" + name + "_SUMMARY.md",
    )

def docs_site(name, libraries, prose, book_toml, prose_route = "prose.md", source_url = "", testonly = None):
    """Renders one prose page and the API reference of some libraries."""
    docs_site_targets(docs_api, name, libraries, prose, book_toml, prose_route, source_url, testonly)

def _docs_scope_tools_impl(ctx):
    # Why: dx docs runs mdBook after the build, when Bazel may delete the repository it comes from.
    mdbook = ctx.actions.declare_file(ctx.label.name + "_bin/" + ctx.file.mdbook.basename)
    coreutils_copy(ctx, ctx.file.mdbook, mdbook, "DxDocsMdbook")
    manifest = ctx.actions.declare_file(ctx.label.name + ".dx_docs_tools")
    ctx.actions.write(manifest, "mdbook\t" + mdbook.path + "\n")
    return [
        DefaultInfo(files = depset([manifest])),
        OutputGroupInfo(dx_docs_tools = depset([manifest]), dx_docs_tool_files = depset([mdbook])),
    ]

docs_scope_tools = rule(
    doc = "Names the mdBook binary dx docs renders its API index with in dx_docs_tools.",
    implementation = _docs_scope_tools_impl,
    attrs = {
        "mdbook": attr.label(doc = "mdBook binary.", cfg = "exec", default = Label("//tools/docs/site/mdbook:mdbook"), allow_single_file = True, executable = True),
    },
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
)
