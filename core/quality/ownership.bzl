"""Lists the repository sources each target hands to the quality aspects."""

load("//cc/private/quality:cc.bzl", _cc_recognizer = "RECOGNIZER")
load("//core/modules:langs.bzl", "CORE_FAMILIES", "LANGS")
load("//core/quality:families/protobuf.bzl", _proto_recognizers = "RECOGNIZERS")
load("//core/quality:fixtures.bzl", "FIXTURE_EXTENSIONS")
load("//core/quality:real_core.bzl", "real_upstream_direct_sources")
load("//core/quality:sources.bzl", "DOCKERFILE_NAME_PATTERNS", "NAMED_SOURCE_CLASSES", "PATH_SOURCE_CLASSES", "QualitySourcesInfo", "UPSTREAM_CC_CLASS_EXTENSIONS", "UPSTREAM_JVM_CLASS_EXTENSIONS", "UPSTREAM_PROTOBUF_EXTENSIONS", "is_workspace_file")
load("//java/private/quality:jvm.bzl", _jvm_recognizer = "RECOGNIZER")
load("//rust/private/quality:rust.bzl", _rust_recognizer = "RECOGNIZER")

visibility("public")

_RECOGNIZERS = [_cc_recognizer, _jvm_recognizer, _rust_recognizer] + _proto_recognizers

def _owned_files(target, ctx):
    """Returns class to files the quality aspects check on this target."""
    if target.label.repo_name != "":
        return {}
    if QualitySourcesInfo in target:
        # Read the provider rather than RealClassInfo: a no-lint, no-format,
        # no-typecheck target still owns its files, it chose not to run tools.
        direct_sources = target[QualitySourcesInfo].direct_sources
        return {class_id: [f for f in files.to_list() if is_workspace_file(f)] for class_id, files in direct_sources.items()}
    if target.label.name.endswith("_upstream"):
        return {}

    # Ordinary upstream native rules (rust_library, cc_library, ...) carry no provider.
    (_, direct_sources, error) = real_upstream_direct_sources(_RECOGNIZERS, target, ctx)
    if error != "":
        return {}
    return {class_id: files.to_list() for class_id, files in direct_sources.items()}

def _ownership_impl(target, ctx):
    owned = []
    direct_files = _owned_files(target, ctx)
    for class_id in sorted(direct_files.keys()):
        for f in direct_files[class_id]:
            owned.append("%s\t%s" % (class_id, f.short_path))
    if len(owned) == 0:
        return [OutputGroupInfo(dx_owned_sources = depset())]
    out = ctx.actions.declare_file("%s.owned_sources" % target.label.name)
    ctx.actions.write(out, "\n".join(owned) + "\n")
    return [OutputGroupInfo(dx_owned_sources = depset([out]))]

quality_ownership_aspect = aspect(
    implementation = _ownership_impl,
    doc = "Writes `<class>\\t<workspace path>` for every source the quality aspects check on a target.",
)

# Tools that run on every class; a class with only these has no linter of its own.
_UNIVERSAL_LINTERS = ["typos", "keep_sorted"]

def _lint_tools(row):
    return [t for t in row.get("defaults", {}).get("lint", []) if t not in _UNIVERSAL_LINTERS]

def ownership_classes():
    """Maps each file class with its own linter to the file names and extensions that select it.

    The tables the quality aspects already read are the only input, so a new
    language is gated the moment it gets a class.
    """
    linters = {}
    for row in CORE_FAMILIES.values():
        for class_id in row["classes"]:
            linters[class_id] = _lint_tools(row)
    for row in LANGS.values():
        quality = row.get("quality", {})
        for class_id in quality.get("classes", []):
            linters[class_id] = _lint_tools(quality)
    extensions = {}
    for class_id, exts in FIXTURE_EXTENSIONS.items():
        if exts != True:
            extensions[class_id] = list(exts)
    for row in LANGS.values():
        quality = row.get("quality", {})
        for class_id in quality.get("classes", []):
            if class_id not in extensions and "file_extensions" in quality:
                extensions[class_id] = list(quality["file_extensions"])
    upstream = dict(UPSTREAM_CC_CLASS_EXTENSIONS, **UPSTREAM_JVM_CLASS_EXTENSIONS)
    upstream["protobuf"] = UPSTREAM_PROTOBUF_EXTENSIONS
    for class_id, exts in upstream.items():
        extensions[class_id] = sorted({e: True for e in ["." + x for x in exts] + extensions.get(class_id, [])}.keys())
    names = {class_id: list(row["names"]) for class_id, row in NAMED_SOURCE_CLASSES.items()}
    suffixes = {class_id: list(row["suffixes"]) for class_id, row in NAMED_SOURCE_CLASSES.items()}
    result = {}
    for class_id in sorted(linters.keys()):
        if len(linters[class_id]) == 0:
            continue
        result[class_id] = {
            "extensions": sorted(extensions.get(class_id, [])),
            "names": sorted(names.get(class_id, [])),
            "suffixes": sorted(suffixes.get(class_id, [])),
        }
    for class_id, row in PATH_SOURCE_CLASSES.items():
        result[class_id] = {"extensions": [], "names": [], "suffixes": [], "dirs": row["dirs"], "dir_extensions": row["extensions"]}
    result["dockerfile"] = {"extensions": [], "names": [], "suffixes": [], "patterns": DOCKERFILE_NAME_PATTERNS}
    return result

def _table_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(out, json.encode_indent(ownership_classes()) + "\n")
    return [DefaultInfo(files = depset([out]))]

ownership_table = rule(
    implementation = _table_impl,
    doc = "Writes the file classes that have a linter, with the names that select them.",
)
