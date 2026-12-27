"""Source fixtures for real aspects."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:sources.bzl", "KNOWN_SEMANTIC_FILE_CLASSES", "LINKS_ATTRS", "NAMED_SOURCE_CLASSES", "QualitySourcesInfo", "QualityToolsInfo", "SCHEMAS_ATTRS", "check_direct_sources", "links_error", "named_source_class_error")

visibility("public")

_CLASS_EXTENSIONS = {
    "c": [".c", ".h"],
    "cpp": [".cc", ".cpp", ".cxx", ".hh", ".hpp", ".hxx"],
    "css": [".css"],
    "cue": [".cue"],
    "d": [".d"],
    "gherkin": [".feature"],
    "github_workflow": [".yml", ".yaml"],
    "go_module": [".mod"],
    "graphql": [".graphql", ".gql"],
    "html": [".html", ".htm"],
    "html_template": [".html", ".htm", ".jinja", ".jinja2", ".j2", ".njk", ".hbs", ".tmpl", ".gohtml"],
    "javascript": [".js", ".mjs", ".cjs"],
    "json": [".json"],
    "json5": [".json5"],
    "jsonc": [".jsonc"],
    "jsonnet": [".jsonnet", ".libsonnet"],
    "jsx": [".jsx"],
    "jupyter": [".ipynb"],
    "latex": [".tex", ".sty", ".cls"],
    "markdown": [".md"],
    "mdx": [".mdx"],
    "nix": [".nix"],
    "objc": [".m"],
    "objcpp": [".mm"],
    "pkl": [".pkl"],
    "python": [".py"],
    "python_stub": [".pyi"],
    "rst": [".rst", ".rest"],
    "shell": [".sh"],
    "starlark": [".bzl", ".bazel"],
    "terraform": [".tf", ".tfvars", ".hcl"],
    "text": [".txt"],
    "toml": [".toml"],
    "tsx": [".tsx"],
    "typescript": [".ts", ".mts", ".cts"],
    "typst": [".typ"],
    "xml": [".xml"],
    "yaml": [".yaml", ".yml"],
}

FIXTURE_EXEMPT_CLASSES = [
    "api_spec",
    "api_spec_ref",
    "astro",
    "avro",
    "capnp",
    "csharp",
    "cuda",
    "dart",
    "elixir",
    "erlang",
    "flatbuffers",
    "fortran",
    "fsharp",
    "go",
    "helm",
    "julia",
    "less",
    "oci_image",
    "ocaml",
    "perl",
    "php",
    "powershell",
    "protobuf",
    "qml",
    "ruby",
    "scss",
    "sql",
    "svelte",
    "swift",
    "thrift",
    "vue",
    "zig",
]

FIXTURE_EXTENSIONS = dict(_CLASS_EXTENSIONS, **{
    lang: True if "file_names" in row["quality"] else row["quality"]["file_extensions"]
    for lang, row in LANGS.items()
    if lang in KNOWN_SEMANTIC_FILE_CLASSES and lang not in FIXTURE_EXEMPT_CLASSES and lang not in _CLASS_EXTENSIONS
})

def fixture_class_error():
    """Returns the error for a taxonomy class with neither a source attribute nor an exemption, or "" when covered."""
    for class_id in KNOWN_SEMANTIC_FILE_CLASSES:
        if class_id not in FIXTURE_EXTENSIONS and class_id not in FIXTURE_EXEMPT_CLASSES:
            return "file class %s has no real_source_target attribute and is not exempt" % class_id
    for class_id in FIXTURE_EXTENSIONS:
        if class_id in FIXTURE_EXEMPT_CLASSES:
            return "file class %s is both a real_source_target attribute and exempt" % class_id
    for class_id in list(FIXTURE_EXTENSIONS) + FIXTURE_EXEMPT_CLASSES:
        if class_id not in KNOWN_SEMANTIC_FILE_CLASSES:
            return "file class %s is not in the taxonomy" % class_id
    return ""

def _real_source_target_impl(ctx):
    direct_sources = {}
    all_files = []
    for class_id in FIXTURE_EXTENSIONS:
        files = getattr(ctx.files, class_id + "_srcs")
        for source in files:
            error = named_source_class_error(class_id, source.basename) if class_id in NAMED_SOURCE_CLASSES else ""
            if error != "":
                fail("real_source_target %s: %s" % (ctx.label, error))
        if len(files) > 0:
            direct_sources[class_id] = depset(files)
            all_files.extend(files)
    check_direct_sources(direct_sources, str(ctx.label))
    link_error = links_error(
        "real_source_target " + str(ctx.label),
        ctx.files.links,
        ctx.files.markdown_srcs + ctx.files.html_srcs,
        "markdown_srcs or html_srcs",
    )
    if link_error != "":
        fail(link_error)
    providers = [
        DefaultInfo(files = depset(all_files)),
        QualitySourcesInfo(direct_sources = direct_sources),
    ]
    converters = {}
    if len(ctx.files.rst_srcs) > 0 and ctx.attr.rst2html:
        converters["rst2html"] = ctx.attr.rst2html[DefaultInfo]
    if len(ctx.files.asciidoc_srcs) > 0 and ctx.attr.asciidoctor:
        converters["asciidoctor"] = ctx.attr.asciidoctor[DefaultInfo]
    if len(converters) > 0:
        providers.append(QualityToolsInfo(
            tools = {name: info.files_to_run for name, info in converters.items()},
            files = {name: info.files for name, info in converters.items()},
            runfiles = {name: info.default_runfiles.files for name, info in converters.items()},
        ))
    return providers

_real_source_target = rule(
    implementation = _real_source_target_impl,
    doc = "Carries source files of several classes for the quality aspects.",
    attrs = dict({
        class_id + "_srcs": attr.label_list(
            doc = "Files of the %s class checked by quality aspects." % class_id,
            allow_files = extensions,
            default = [],
        )
        for class_id, extensions in FIXTURE_EXTENSIONS.items()
    }, **(SCHEMAS_ATTRS | LINKS_ATTRS | {
        "rst2html": attr.label(
            doc = "Converter that rst_srcs carry for Vale, as rst_library does.",
            cfg = "exec",
            executable = True,
        ),
        "asciidoctor": attr.label(
            doc = "Converter that asciidoc_srcs carry for Vale, as asciidoc_library does.",
            cfg = "exec",
            executable = True,
        ),
    })),
)

_CONVERTERS = [
    ("rst_srcs", "rst_converter", "rst2html", Label("//core/quality/tools/python:rst2html")),
    ("asciidoc_srcs", "asciidoc_converter", "asciidoctor", Label("//core/quality/tools/asciidoctor")),
]

def converter_attrs(kwargs):
    """Returns the converter labels a real_source_target with these arguments needs."""
    attrs = {}
    for srcs_attr, flag, attr, label in _CONVERTERS:
        srcs = kwargs.get(srcs_attr, [])
        has_srcs = type(srcs) == "select" or len(srcs) > 0
        if has_srcs and kwargs.get(flag, True) != False:
            attrs[attr] = label
    return attrs

def real_source_target(name, rst_converter = True, asciidoc_converter = True, **kwargs):
    """Sources by language for real quality aspects."""
    flags = dict(kwargs, rst_converter = rst_converter, asciidoc_converter = asciidoc_converter)
    _real_source_target(name = name, **dict(converter_attrs(flags), **kwargs))
