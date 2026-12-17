"""Quality source-ownership boundary."""

load("//core/modules:langs.bzl", "LANGS")
load(":taxonomy.bzl", "TAXONOMY_CLASSES")
load(":tool_defs.bzl", "is_canonical_token")

visibility("public")

QualitySourcesInfo = provider(
    doc = "Directly owned repository sources keyed by semantic file class.",
    fields = {
        "direct_sources": (
            "Dict[str, depset[File]]: semantic file-class ID to directly " +
            "owned source artifacts. Empty depsets are omitted, never retained."
        ),
    },
)

QualityToolsInfo = provider(
    doc = "Quality tools a rule carries, keyed by tool ID.",
    fields = {
        "tools": "Dict[str, FilesToRunProvider]: tool ID to executable.",
        "unavailable": "List[str]: tool IDs whose executable is an unavailable stub on this platform.",
    },
)

KNOWN_SEMANTIC_FILE_CLASSES = TAXONOMY_CLASSES

RUST = "rust"

UPSTREAM_RUST_EXTENSIONS = ["rs"]

PROTOBUF = "protobuf"

UPSTREAM_PROTOBUF_EXTENSIONS = ["proto"]

UPSTREAM_JVM_CLASS_EXTENSIONS = {
    "java": ["java"],
    "kotlin": ["kt"],
}

UPSTREAM_CC_CLASS_EXTENSIONS = {
    "c": ["c", "h"],
    "cpp": ["cc", "cpp", "cxx", "hh", "hpp", "hxx", "ipp", "inl", "tcc", "inc", "h++", "c++", "C", "H"],
    "cuda": ["cu", "cuh"],
    "objc": ["m"],
    "objcpp": ["mm"],
}

def upstream_source_class(extension):
    """Returns the semantic file class for one upstream native extension, or ""."""
    if extension in UPSTREAM_RUST_EXTENSIONS:
        return RUST
    if extension in UPSTREAM_PROTOBUF_EXTENSIONS:
        return PROTOBUF
    for class_id in sorted(UPSTREAM_JVM_CLASS_EXTENSIONS.keys()):
        if extension in UPSTREAM_JVM_CLASS_EXTENSIONS[class_id]:
            return class_id
    for class_id in sorted(UPSTREAM_CC_CLASS_EXTENSIONS.keys()):
        if extension in UPSTREAM_CC_CLASS_EXTENSIONS[class_id]:
            return class_id
    return ""

def is_workspace_file(f):
    """Reports whether a file lives in the main repository."""
    return not f.short_path.startswith("../")

def holds_workspace_source(rule_files):
    """Reports whether a public rule attribute holds a main-repository file of an upstream source class."""
    for name in dir(rule_files):
        if name.startswith("_"):
            continue
        for f in getattr(rule_files, name):
            if is_workspace_file(f) and upstream_source_class(f.extension) != "":
                return True
    return False

DOCKERFILE_NAME_PATTERNS = [
    "Dockerfile",
    "Containerfile",
    "Dockerfile.*",
    "Containerfile.*",
    "*.Dockerfile",
    "*.dockerfile",
    "*.Containerfile",
    "*.containerfile",
]

_DOCKERFILE_STEMS = ["Dockerfile", "Containerfile"]

_DOCKERFILE_SUFFIXES = [".Dockerfile", ".dockerfile", ".Containerfile", ".containerfile"]

def is_dockerfile_name(basename):
    """Reports whether a file basename names a Dockerfile."""
    if basename.endswith(".dockerignore"):
        return False
    for stem in _DOCKERFILE_STEMS:
        if basename == stem:
            return True
        if basename.startswith(stem + ".") and len(basename) > len(stem) + 1:
            return True
    for suffix in _DOCKERFILE_SUFFIXES:
        if basename.endswith(suffix) and len(basename) > len(suffix):
            return True
    return False

def dockerfile_name_error(basename):
    """Returns the error for a basename the Dockerfile matcher rejects, or ""."""
    if is_dockerfile_name(basename):
        return ""
    return "'" + basename + "' is not a Dockerfile name; accepted names: " + ", ".join(DOCKERFILE_NAME_PATTERNS)

NAMED_SOURCE_CLASSES = {
    lang: {
        "names": row["quality"]["file_names"],
        "suffixes": row["quality"].get("file_extensions", []),
    }
    for lang, row in LANGS.items()
    if "file_names" in row.get("quality", {})
}

def is_named_source(class_id, basename):
    """Reports whether a basename belongs to a name-matched class (case-sensitive)."""
    if class_id == "dockerfile":
        return is_dockerfile_name(basename)
    row = NAMED_SOURCE_CLASSES.get(class_id)
    if row == None:
        return False
    if basename in row["names"]:
        return True
    for suffix in row["suffixes"]:
        if basename.endswith(suffix) and len(basename) > len(suffix):
            return True
    return False

def named_source_class_error(class_id, basename):
    """Returns the error for a basename the class matcher rejects, or ""."""
    if class_id == "dockerfile":
        return dockerfile_name_error(basename)
    if is_named_source(class_id, basename):
        return ""
    row = NAMED_SOURCE_CLASSES[class_id]
    accepted = row["names"] + ["*" + s for s in row["suffixes"]]
    return "'" + basename + "' is not a " + class_id + " file name; accepted names: " + ", ".join(accepted)

def named_source_library(class_id, doc, srcs_doc, name_error = None):
    """Returns a `<class_id>_library` rule that owns name-matched sources of one class."""
    name = class_id + "_library"

    def _impl(ctx):
        for f in ctx.files.srcs:
            error = name_error(f.basename) if name_error else named_source_class_error(class_id, f.basename)
            if error != "":
                fail(name + " " + str(ctx.label) + ": " + error)
        return [
            DefaultInfo(files = depset(
                ctx.files.srcs,
                transitive = [dep[DefaultInfo].files for dep in ctx.attr.deps],
            )),
            quality_sources_info({class_id: ctx.files.srcs}, str(ctx.label)),
        ]

    return rule(
        implementation = _impl,
        doc = doc,
        attrs = {
            "srcs": attr.label_list(allow_files = True, doc = srcs_doc),
            "deps": attr.label_list(providers = [DefaultInfo], doc = "Other " + class_id + " libraries this package depends on."),
        },
    )

PATH_SOURCE_CLASSES = {
    "github_workflow": {
        "dirs": [".github/workflows"],
        "extensions": [".yml", ".yaml"],
    },
}

def path_source_class(path):
    """Returns the path-matched class for a workspace-relative path, or ""."""
    for class_id in sorted(PATH_SOURCE_CLASSES.keys()):
        row = PATH_SOURCE_CLASSES[class_id]
        for d in row["dirs"]:
            if not path.startswith(d + "/"):
                continue
            for ext in row["extensions"]:
                if path.endswith(ext) and len(path) > len(d) + 1 + len(ext):
                    return class_id
    return ""

def is_known_semantic_class(class_id):
    """Reports whether a class ID is in the registry."""
    return class_id in KNOWN_SEMANTIC_FILE_CLASSES

def sources_schema_error(classes = None):
    """Validates the class-registry schema."""
    ids = KNOWN_SEMANTIC_FILE_CLASSES if classes == None else classes
    if type(ids) != "list" or len(ids) == 0:
        return "sources registry: want a non-empty class list"
    seen = {}
    for class_id in ids:
        if type(class_id) != "string" or not is_canonical_token(class_id):
            return "sources registry: non-canonical class ID '" + str(class_id) + "' (want [a-z0-9_])"
        if class_id in seen:
            return "sources registry: duplicate class ID '" + class_id + "'"
        seen[class_id] = True
    return ""

def check_direct_sources(direct_sources, what):
    """Validates provider-construction shape and known IDs.

    Runs for every target that builds QualitySourcesInfo, so it does not
    flatten the depsets: the quality aspect checks that each member is a File
    where it flattens them anyway (aspect_direct_maps_or_error).
    """
    if type(direct_sources) != "dict":
        fail("QualitySourcesInfo (" + what + "): direct_sources must be a " +
             "dict of class ID to depset, got " + type(direct_sources))
    for class_id in direct_sources.keys():
        if class_id not in KNOWN_SEMANTIC_FILE_CLASSES:
            fail("QualitySourcesInfo (" + what + "): unknown semantic " +
                 "file class '" + class_id + "'")
        sources = direct_sources[class_id]
        if type(sources) != "depset":
            fail("QualitySourcesInfo (" + what + "): class '" + class_id +
                 "' must map to a depset of Files, got " + type(sources))

def quality_sources_info(classes, what):
    """Builds QualitySourcesInfo from a dict of class ID to File list, dropping empty classes."""
    direct_sources = {}
    for class_id, files in classes.items():
        if len(files) > 0:
            direct_sources[class_id] = depset(files)
    check_direct_sources(direct_sources, what)
    return QualitySourcesInfo(direct_sources = direct_sources)

def single_target(value):
    """Returns the one target of an attribute that a transition may wrap in a list, or None when unset."""
    if type(value) == "list":
        return value[0] if len(value) > 0 else None
    return value

_INERT_NATIVE_KINDS = {kind: True for kind in [
    "config_setting",
    "constraint_setting",
    "constraint_value",
    "filegroup",
    "genquery",
    "genrule",
    "platform",
    "starlark_doc_extract",
    "test_suite",
    "toolchain",
    "toolchain_type",
]}

_INERT_RULE_FILES = {Label(f): True for f in [
    "//cc/private/toolchain:select.bzl",
    "//cc/tests:identity_subject.bzl",
    "//core:failure_test.bzl",
    "//core:native_test.bzl",
    "//core/private/testing:defs.bzl",
    "//core/quality:policy.bzl",
    "//core/quality:policy_subject.bzl",
    "//core/quality:quality_tool.bzl",
    "//core/quality/testdata:config_subject.bzl",
    "//core/quality/testdata:runner_matrix_tests.bzl",
    "//deploy/private:deployment.bzl",
    "//erlang/tests:escript_tool_tests.bzl",
    "//julia/private/runtime:defs.bzl",
    "//patches/with_cfg:fixed_values_tests.bzl",
    "//platforms/tests:subject.bzl",
    "//rust/private/quality:lint_test.bzl",
    "//tools/ci:foreign_repos.bzl",
    "//tools/testing/conformance:defs.bzl",
    "@bazel_lib//lib:transitions.bzl",
    "@bazel_lib//lib/private:copy_file.bzl",
    "@bazel_lib//lib/private:copy_to_bin.bzl",
    "@bazel_lib//lib/private:diff_test.bzl",
    "@bazel_lib//lib/private:directory_path.bzl",
    "@bazel_lib//lib/private:run_binary.bzl",
    "@bazel_lib//lib/private:write_source_file.bzl",
    "@bazel_skylib//rules:build_test.bzl",
    "@bazel_skylib//rules:common_settings.bzl",
    "@bazel_skylib//rules:diff_test.bzl",
    "@bazel_skylib//rules:native_binary.bzl",
    "@bazel_skylib//rules/private:copy_file_private.bzl",
    "@bazel_skylib//rules/private:write_file_private.bzl",
    "@rules_cc//cc/toolchains:args.bzl",
    "@rules_cc//cc/toolchains:args_list.bzl",
    "@rules_cc//cc/toolchains:feature_set.bzl",
    "@rules_cc//cc/toolchains:tool.bzl",
    "@rules_cc//cc/toolchains:tool_map.bzl",
]}

_FIXTURE_RULE_FILE = Label("//core/quality:fixtures.bzl")

def quality_admits(ctx):
    """Propagation predicate for the bundle aspects: skips only rule kinds known to carry no QualitySourcesInfo and no source provider a recognizer reads."""
    kind = ctx.rule.qualified_kind
    if kind.file_label == None:
        return kind.rule_name not in _INERT_NATIVE_KINDS
    return kind.file_label not in _INERT_RULE_FILES

def helper_admits(ctx):
    """Propagation predicate for helper aspects: also skips the QualitySourcesInfo fixtures, whose sources no helper reads."""
    return quality_admits(ctx) and ctx.rule.qualified_kind.file_label != _FIXTURE_RULE_FILE

_RULE_FILE_LANGUAGES = {Label(f): languages for languages, files in {
    ("cc",): [
        "//cc/private:defs.bzl",
        "@rules_cc//cc/private/rules_impl:cc_binary.bzl",
        "@rules_cc//cc/private/rules_impl:cc_library.bzl",
        "@rules_cc//cc/private/rules_impl:cc_test.bzl",
    ],
    ("dotnet",): [
        "//csharp/private:defs.bzl",
        "//fsharp/private:defs.bzl",
        "@rules_dotnet//dotnet/private/rules/csharp:binary.bzl",
        "@rules_dotnet//dotnet/private/rules/csharp:library.bzl",
        "@rules_dotnet//dotnet/private/rules/csharp:test.bzl",
        "@rules_dotnet//dotnet/private/rules/fsharp:binary.bzl",
        "@rules_dotnet//dotnet/private/rules/fsharp:library.bzl",
        "@rules_dotnet//dotnet/private/rules/fsharp:test.bzl",
    ],
    ("go",): [
        "@rules_go//go/private/rules:library.bzl",
        "@rules_go//go/private/rules:test.bzl",
    ],
    ("go", "cc"): [
        "//go/private:defs.bzl",
        "@rules_go//go/private/rules:binary.bzl",
    ],
    ("javascript",): [
        "//javascript/private:defs.bzl",
        "//typescript/private:defs.bzl",
        "@aspect_rules_js//js/private:js_binary.bzl",
        "@aspect_rules_js//js/private:js_library.bzl",
        "@aspect_rules_ts//ts/private:ts_project.bzl",
    ],
    ("jvm",): [
        "//java/private:defs.bzl",
        "//kotlin/private:defs.bzl",
        "//scala/private:defs.bzl",
        "@rules_java//java/bazel/rules:bazel_java_binary.bzl",
        "@rules_java//java/bazel/rules:bazel_java_import.bzl",
        "@rules_java//java/bazel/rules:bazel_java_library.bzl",
        "@rules_java//java/bazel/rules:bazel_java_test.bzl",
        "@rules_kotlin//kotlin/internal/jvm:kt_jvm_binary.bzl",
        "@rules_kotlin//kotlin/internal/jvm:kt_jvm_library.bzl",
        "@rules_kotlin//kotlin/internal/jvm:kt_jvm_test.bzl",
        "@rules_scala//scala/private:rules/scala_binary.bzl",
        "@rules_scala//scala/private:rules/scala_library.bzl",
        "@rules_scala//scala/private:rules/scala_test.bzl",
    ],
    ("python",): [
        "//python/private:defs.bzl",
        "@rules_py//py/private:py_library.bzl",
        "@rules_py//py/private/py_venv:py_venv_exec.bzl",
    ],
    ("rust", "cc"): [
        "//rust/private:defs.bzl",
        "//rust/private:upstream.bzl",
        "@rules_rust//rust/private:rust.bzl",
    ],
}.items() for f in files}

def language_helper_admits(language):
    """Returns the propagation predicate of a helper aspect that reads only one language's targets: it also skips rule kinds whose rule file defines only targets that cannot carry that language, so cc helpers still visit every kind that may return CcInfo."""

    def admits(ctx):
        return helper_admits(ctx) and language in _RULE_FILE_LANGUAGES.get(ctx.rule.qualified_kind.file_label, [language])

    return admits

def forwarded_upstream(attrs, provider):
    """Returns the upstream target when it carries the provider."""
    if not hasattr(attrs, "upstream"):
        return None
    upstream = single_target(attrs.upstream)
    return upstream if upstream != None and provider in upstream else None
