"""Real upstream mdBook rendering of the documentation site."""

visibility(["//docs", "//examples", "//tools/docs"])

_MDBOOK = "//tools/docs/site/mdbook:mdbook"

DocsSiteInfo = provider(
    doc = "One rendered documentation site.",
    fields = {
        "tree": "The directory the site is rendered into.",
    },
)

DocsApiInfo = provider(
    doc = "One site's rendered API reference.",
    fields = {
        "api": "The api.md index page.",
        "records": "The search records JSON.",
        "summary": "The SUMMARY fragment that lists the API pages.",
        "tree": "The directory of API pages.",
    },
)

def mdbook_index(title, intro):
    """Returns the generated landing chapter of one book."""
    return struct(kind = "index", route = "README.md", title = title, intro = intro)

def mdbook_section(title):
    """Returns one sidebar section title of a book."""
    return struct(kind = "section", title = title)

def mdbook_page(title, route, source, nested = False):
    """Returns one chapter with the Markdown file it renders, nested under the previous top-level page if asked."""
    return struct(kind = "page", nested = nested, route = route, source = source, title = title)

def mdbook_chapters_error(chapters):
    """Returns one error string per chapter table mdBook cannot render."""
    errors = []
    if len(chapters) == 0:
        return ["docs_site: the book has no chapters"]
    routes = {}
    sections = 0
    has_parent = False
    for index in range(len(chapters)):
        chapter = chapters[index]
        if index == 0 and chapter.kind != "index":
            errors.append("docs_site: the book must open with the generated index chapter")
        if chapter.kind == "section":
            sections += 1
            has_parent = False
            if chapter.title.strip() == "":
                errors.append("docs_site: a sidebar section has no title")
            if index == len(chapters) - 1 or chapters[index + 1].kind == "section":
                errors.append("docs_site: sidebar section '" + chapter.title + "' holds no page")
            continue
        if index != 0 and chapter.kind == "index":
            errors.append("docs_site: the book has more than one index chapter")
        error = mdbook_route_error(chapter.route)
        if error != "":
            errors.append(error)
        elif chapter.route in routes:
            errors.append("docs_site: route '" + chapter.route + "' is declared twice, by " +
                          routes[chapter.route] + " and " + chapter.title)
        else:
            routes[chapter.route] = chapter.title
        if chapter.kind == "page":
            if chapter.source.strip() == "":
                errors.append("docs_site: route '" + chapter.route + "' names no source page")
            if not chapter.nested:
                has_parent = True
            elif not has_parent:
                errors.append("docs_site: nested route '" + chapter.route + "' has no top-level page before it in its section")
        if chapter.title.strip() == "":
            errors.append("docs_site: route '" + chapter.route + "' has no title")
    if sections == 0:
        errors.append("docs_site: the book has no sidebar sections")
    return errors

def mdbook_route_error(route):
    """Validates one source route, returning "" when mdBook can render it."""
    if route == "":
        return "docs_site: a source route is empty"
    if not route.endswith(".md"):
        return "docs_site: route '" + route + "' is not a Markdown page"
    if route.startswith("/") or "\\" in route:
        return "docs_site: route '" + route + "' is not a relative clean path"
    for part in route.split("/"):
        if part == "" or part == "." or part == "..":
            return "docs_site: route '" + route + "' has an empty or relative segment"
    return ""

def mdbook_page_list(chapters):
    """Returns the chapter routes and their source labels, in book order."""
    routes = []
    pages = []
    for chapter in chapters:
        if chapter.kind == "section":
            continue
        routes.append(chapter.route)
        pages.append(None if chapter.kind == "index" else chapter.source)
    return routes, pages

def mdbook_package_pages(chapters, package):
    """Returns the pages of the book that one package holds, as file names in that package."""
    prefix = "//" + package + ":"
    return [page.removeprefix(prefix) for page in mdbook_page_list(chapters)[1] if page and page.startswith(prefix)]

def mdbook_manifest(routes, pages):
    """Returns the route-to-file manifest text for (label, file paths) pages in route order, and one error per page that is not exactly one file."""
    if len(routes) != len(pages):
        return "", ["docs_site: {} routes for {} pages".format(len(routes), len(pages))]
    lines = []
    errors = []
    for index in range(len(routes)):
        label, paths = pages[index]
        if len(paths) != 1:
            errors.append("docs_site: page {} for route '{}' must be one file, not {}".format(label, routes[index], len(paths)))
        else:
            lines.append(routes[index] + "\t" + paths[0] + "\n")
    return "".join(lines), errors

def mdbook_summary_text(chapters, api_title = ""):
    """Returns the mdBook SUMMARY text one curated chapter list renders."""
    lines = ["# Summary", ""]
    for chapter in chapters:
        if chapter.kind == "section":
            lines.append("# " + chapter.title)
        else:
            indent = "    " if chapter.kind == "page" and chapter.nested else ""
            lines.append(indent + "- [" + chapter.title + "](" + chapter.route + ")")
    if api_title != "":
        lines.append("# " + api_title)
    return "\n".join(lines) + "\n"

def mdbook_index_text(chapters, api_title = ""):
    """Returns the generated landing page that opens one book."""
    landing = chapters[0]
    lines = ["# " + landing.title, ""]
    if landing.intro.strip() != "":
        lines.append(landing.intro)
        lines.append("")
    sections = []
    for chapter in chapters:
        if chapter.kind == "section":
            sections.append((chapter.title, []))
        elif sections and not chapter.nested:
            sections[-1][1].append("[" + chapter.title + "](" + chapter.route + ")")
    for title, links in sections:
        lines.append("- **" + title + ":** " + ", ".join(links))
    if api_title != "":
        lines.append("- [" + api_title + "](api.md)")
    return "\n".join(lines) + "\n"

def _mdbook_text_impl(ctx):
    ctx.actions.write(ctx.outputs.out, ctx.attr.text)

mdbook_text = rule(
    implementation = _mdbook_text_impl,
    doc = "Writes one text file for the mdBook site.",
    attrs = {
        "out": attr.output(doc = "Output file the text is written to.", mandatory = True),
        "text": attr.string(doc = "Text content written to the output file.", mandatory = True),
    },
)

def _mdbook_site_impl(ctx):
    text, errors = mdbook_manifest(
        ctx.attr.routes,
        [(str(page.label), [file.path for file in page.files.to_list()]) for page in ctx.attr.pages],
    )
    if errors:
        fail("; ".join(errors) + " (in " + str(ctx.label) + ")")
    lines = [text]
    inputs = [ctx.file.book_toml, ctx.file.mdbook, ctx.file.summary] + ctx.files.pages
    arguments = []
    if ctx.attr.api:
        api = ctx.attr.api[DocsApiInfo]
        lines.append("api.md\t" + api.api.path + "\n")
        inputs += [api.api, api.summary, api.tree]
        arguments += ["--api-tree", api.tree.path, "--api-summary", api.summary.path]
    manifest = ctx.actions.declare_file(ctx.label.name + "_pages.tsv")
    ctx.actions.write(output = manifest, content = "".join(lines))
    tree = ctx.actions.declare_directory(ctx.label.name)
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [
            "site_build",
            "--mdbook",
            ctx.file.mdbook.path,
            "--book",
            ctx.file.book_toml.path,
            "--summary",
            ctx.file.summary.path,
            "--manifest",
            manifest.path,
            "--out",
            tree.path,
        ] + arguments,
        inputs = inputs + [manifest],
        outputs = [tree],
        mnemonic = "DxMdBookSite",
        progress_message = "Rendering %{label} with pinned mdBook",
    )
    return [DefaultInfo(files = depset([tree])), DocsSiteInfo(tree = tree)]

mdbook_site = rule(
    implementation = _mdbook_site_impl,
    doc = "Renders the documentation site with mdBook.",
    provides = [DocsSiteInfo],
    attrs = {
        "api": attr.label(doc = "The API reference to add under api/.", providers = [DocsApiInfo]),
        "book_toml": attr.label(
            doc = "The book.toml configuration file for the mdBook site.",
            allow_single_file = True,
            mandatory = True,
        ),
        "mdbook": attr.label(
            doc = "Pinned mdBook binary that renders the site.",
            allow_single_file = True,
            cfg = "exec",
            default = Label(_MDBOOK),
            executable = True,
        ),
        "pages": attr.label_list(
            doc = "Chapter page files, in the same order as routes.",
            allow_files = True,
            mandatory = True,
        ),
        "routes": attr.string_list(
            doc = "Site route for each page, in the same order as pages.",
            mandatory = True,
        ),
        "summary": attr.label(
            doc = "The SUMMARY.md table of contents for the book.",
            allow_single_file = True,
            mandatory = True,
        ),
        "_dx": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:site_build"),
            executable = True,
        ),
    },
)

def mdbook_book(name, book_toml, chapters, api = None, testonly = False):
    """Emits the generated book inputs and renders one complete site tree."""
    mdbook_inputs(name, chapters, api_title = "API reference" if api else "")
    mdbook_site(
        name = name,
        testonly = testonly,
        api = api,
        book_toml = book_toml,
        pages = _book_pages(name, chapters),
        routes = mdbook_page_list(chapters)[0],
        summary = ":" + name + "_SUMMARY.md",
    )

def mdbook_check(name, chapters):
    """Validates one curated chapter list without rendering the site."""
    mdbook_inputs(name, chapters)
    native.filegroup(
        name = name,
        srcs = [":" + name + "_SUMMARY.md", ":" + name + "_index.md"],
    )

def mdbook_inputs(name, chapters, api_title = ""):
    """Emits the SUMMARY and the landing page one curated chapter list renders."""
    errors = mdbook_chapters_error(chapters)
    if len(errors) > 0:
        fail("; ".join(errors) + " (in " + native.package_name() + ":" + name + ")")
    mdbook_text(
        name = name + "_SUMMARY",
        out = name + "_SUMMARY.md",
        text = mdbook_summary_text(chapters, api_title),
    )
    mdbook_text(
        name = name + "_index",
        out = name + "_index.md",
        text = mdbook_index_text(chapters, api_title),
    )

def _book_pages(name, chapters):
    """Returns the source labels of one book's chapters, in book order."""
    pages = [":" + name + "_index.md"]
    for chapter in chapters:
        if chapter.kind == "page":
            pages.append(chapter.source)
    return pages
