"""C, C++, CUDA, Objective-C and Qt API reference shards parsed from public headers by the pinned Doxygen."""

load("//tools/docs/cc:repos.bzl", "UNSUPPORTED_MARKER")
load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest")

visibility("private")

_DOXYFILE = [
    "ALPHABETICAL_INDEX = NO",
    "CLASS_GRAPH = NO",
    "CASE_SENSE_NAMES = YES",
    "ENABLE_PREPROCESSING = YES",
    "EXTRACT_ALL = YES",
    "EXTRACT_ANON_NSPACES = NO",
    "EXTRACT_PRIVATE = NO",
    "EXTRACT_STATIC = YES",
    "GENERATE_HTML = NO",
    "GENERATE_LATEX = NO",
    "GENERATE_XML = YES",
    "HAVE_DOT = NO",
    "QUIET = YES",
    "SEARCH_INCLUDES = NO",
    "SKIP_FUNCTION_MACROS = NO",
    "WARNINGS = NO",
    "WARN_IF_UNDOCUMENTED = NO",
    "XML_OUTPUT = xml",
    "XML_PROGRAMLISTING = NO",
]

_CXX_FILES = "EXTENSION_MAPPING = cu=C++ cuh=C++ h=C++ inl=C++"

_EXPAND_PREDEFINED_ONLY = ["MACRO_EXPANSION = YES", "EXPAND_ONLY_PREDEF = YES"]

_CUDA_MACROS = ["__CUDACC__"] + [
    name + "="
    for name in ["__constant__", "__device__", "__forceinline__", "__global__", "__host__", "__managed__", "__shared__"]
]

_OBJC_MACROS = ["__OBJC__"] + [
    name + "=extern"
    for name in ["FOUNDATION_EXPORT", "FOUNDATION_EXTERN", "UIKIT_EXTERN"]
] + [
    name + "(t,n)=enum n : t"
    for name in ["NS_CLOSED_ENUM", "NS_ENUM", "NS_OPTIONS"]
] + ["NS_ERROR_ENUM(d,n)=enum n : NSInteger"] + [
    name + "(...)="
    for name in ["API_AVAILABLE", "API_DEPRECATED", "API_DEPRECATED_WITH_REPLACEMENT", "API_UNAVAILABLE", "NS_FORMAT_FUNCTION", "NS_SWIFT_NAME", "NS_SWIFT_UNAVAILABLE"]
] + [
    name + "="
    for name in [
        "NS_ASSUME_NONNULL_BEGIN",
        "NS_ASSUME_NONNULL_END",
        "NS_DESIGNATED_INITIALIZER",
        "NS_REFINED_FOR_SWIFT",
        "NS_REQUIRES_SUPER",
        "NS_RETURNS_INNER_POINTER",
        "NS_SWIFT_NONSENDABLE",
        "NS_SWIFT_SENDABLE",
        "NS_SWIFT_UI_ACTOR",
        "NS_TYPED_ENUM",
        "NS_TYPED_EXTENSIBLE_ENUM",
        "NS_UNAVAILABLE",
    ]
]

_QT_MACROS = [
    name + "="
    for name in ["QML_ANONYMOUS", "QML_ELEMENT", "QML_SINGLETON", "Q_GADGET", "Q_INVOKABLE", "Q_NAMESPACE", "Q_OBJECT"]
] + [
    name + "(...)="
    for name in ["QML_ATTACHED", "QML_NAMED_ELEMENT", "QML_UNCREATABLE", "Q_CLASSINFO", "Q_DECLARE_FLAGS", "Q_DISABLE_COPY", "Q_DISABLE_COPY_MOVE", "Q_ENUM", "Q_ENUM_NS", "Q_FLAG", "Q_FLAG_NS", "Q_INTERFACES"]
]

_DIALECTS = {
    "cc": struct(language = "cc", options = [_CXX_FILES, "MACRO_EXPANSION = NO"], macros = []),
    "cuda": struct(language = "cuda", options = [_CXX_FILES, "MACRO_EXPANSION = NO"], macros = _CUDA_MACROS),
    "objc": struct(language = "cc", options = ["EXTENSION_MAPPING = h=Objective-C"] + _EXPAND_PREDEFINED_ONLY, macros = _OBJC_MACROS),
    "qt": struct(language = "cc", options = [_CXX_FILES] + _EXPAND_PREDEFINED_ONLY, macros = _QT_MACROS),
}

def _quote(value):
    return "\"" + value.replace("\"", "\\\"") + "\""

def doxygen_available(doxygen):
    """Returns whether the pinned Doxygen has a build for this host."""
    return doxygen.basename != UNSUPPORTED_MARKER

def cc_shard_action(ctx, dialect, headers, package, stem, doxygen, doxygen_files, extract_tool):
    """Runs Doxygen over the public headers of one library, read as one of the _DIALECTS, then the extractor."""
    settings = _DIALECTS[dialect]
    headers = sorted({f.path: f for f in headers}.values(), key = lambda f: f.path)
    manifest = srcs_manifest(ctx, stem, headers)

    tree = ctx.actions.declare_directory(stem + ".doxygen")
    config = ctx.actions.declare_file(stem + ".Doxyfile")
    lines = _DOXYFILE + settings.options + [
        "OUTPUT_DIRECTORY = " + _quote(tree.path),
        "INPUT = " + " ".join([_quote(f.path) for f in headers]),
        "PREDEFINED = " + " ".join([_quote(macro) for macro in ["__cplusplus"] + settings.macros]),
        "PROJECT_NAME = " + _quote(package),
    ]
    ctx.actions.write(config, "\n".join(lines) + "\n")
    ctx.actions.run(
        executable = doxygen,
        arguments = [config.path],
        inputs = depset(headers + [config], transitive = [doxygen_files]),
        outputs = [tree],
        mnemonic = "DxDocsDoxygen",
        progress_message = "Reading " + dialect + " API docs for %{label}",
        use_default_shell_env = False,
        env = {"LANG": "C.UTF-8", "LC_ALL": "C.UTF-8"},
    )

    flags = [
        ("--xml", tree.path + "/xml"),
        ("--srcs", manifest),
        ("--package", package),
        ("--language", settings.language),
    ]
    shard = extract_shard_action(ctx, extract_tool, stem, "cc_extract", dialect, flags, [tree, manifest])
    return struct(shard = shard, xml = tree, manifest = manifest)
