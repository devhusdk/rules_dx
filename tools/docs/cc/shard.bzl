"""C, C++ and CUDA API reference shards parsed from public headers by the pinned Doxygen."""

load("//tools/docs/cc:repos.bzl", "UNSUPPORTED_MARKER")
load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest")

visibility("private")

_DOXYFILE = [
    "ALPHABETICAL_INDEX = NO",
    "CLASS_GRAPH = NO",
    "CASE_SENSE_NAMES = YES",
    "ENABLE_PREPROCESSING = YES",
    "EXTENSION_MAPPING = cu=C++ cuh=C++ h=C++ inl=C++",
    "EXTRACT_ALL = YES",
    "EXTRACT_ANON_NSPACES = NO",
    "EXTRACT_PRIVATE = NO",
    "EXTRACT_STATIC = YES",
    "GENERATE_HTML = NO",
    "GENERATE_LATEX = NO",
    "GENERATE_XML = YES",
    "HAVE_DOT = NO",
    "MACRO_EXPANSION = NO",
    "QUIET = YES",
    "SEARCH_INCLUDES = NO",
    "SKIP_FUNCTION_MACROS = NO",
    "WARNINGS = NO",
    "WARN_IF_UNDOCUMENTED = NO",
    "XML_OUTPUT = xml",
    "XML_PROGRAMLISTING = NO",
]

_PREDEFINED = {
    "cc": ["__cplusplus"],
    "cuda": ["__cplusplus", "__CUDACC__", "__host__=", "__device__=", "__global__=", "__forceinline__=", "__managed__=", "__constant__=", "__shared__="],
}

def _quote(value):
    return "\"" + value.replace("\"", "\\\"") + "\""

def doxygen_available(doxygen):
    """Returns whether the pinned Doxygen has a build for this host."""
    return doxygen.basename != UNSUPPORTED_MARKER

def cc_shard_action(ctx, language, headers, package, stem, doxygen, doxygen_files, extract_tool):
    """Runs Doxygen over the public headers of one library, then the extractor."""
    headers = sorted({f.path: f for f in headers}.values(), key = lambda f: f.path)
    manifest = srcs_manifest(ctx, stem, headers)

    tree = ctx.actions.declare_directory(stem + ".doxygen")
    config = ctx.actions.declare_file(stem + ".Doxyfile")
    lines = list(_DOXYFILE) + [
        "OUTPUT_DIRECTORY = " + _quote(tree.path),
        "INPUT = " + " ".join([_quote(f.path) for f in headers]),
        "PREDEFINED = " + " ".join(_PREDEFINED[language]),
        "PROJECT_NAME = " + _quote(package),
    ]
    ctx.actions.write(config, "\n".join(lines) + "\n")
    ctx.actions.run(
        executable = doxygen,
        arguments = [config.path],
        inputs = depset(headers + [config], transitive = [doxygen_files]),
        outputs = [tree],
        mnemonic = "DxDocsDoxygen",
        progress_message = "Reading " + language + " API docs for %{label}",
        use_default_shell_env = False,
        env = {"LANG": "C.UTF-8", "LC_ALL": "C.UTF-8"},
    )

    flags = [
        ("--xml", tree.path + "/xml"),
        ("--srcs", manifest),
        ("--package", package),
        ("--language", language),
    ]
    shard = extract_shard_action(ctx, extract_tool, stem, "cc_extract", language, flags, [tree, manifest])
    return struct(shard = shard, xml = tree, manifest = manifest)
