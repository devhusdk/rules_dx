"""Quality source-ownership boundary."""

load("@dx_langs//:langs.bzl", "CORE_FAMILIES", "LANGS", "LOCK_REGISTRY", "QUALITY_INERT")
load(":taxonomy.bzl", "TAXONOMY_CLASSES")
load(":tool_defs.bzl", "is_canonical_token")

visibility("public")

CAPABILITIES = ["lint", "typecheck", "format"]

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
        "files": "Dict[str, depset[File]]: tool ID to its default outputs.",
        "runfiles": "Dict[str, depset[File]]: tool ID to its executable's runfiles, which a tool that finds files beside itself reads at their exec paths.",
        "unavailable": "List[str]: tool IDs whose executable is an unavailable stub on this platform.",
    },
)

KNOWN_SEMANTIC_FILE_CLASSES = TAXONOMY_CLASSES

SOURCE_HOLDING_ATTRIBUTES = [
    "additional_compiler_inputs",
    "crate_root",
    "declaration_srcs",
    "extra_srcs",
    "hdrs",
    "html",
    "linkstamp",
    "main",
    "moc_hdrs",
    "non_arc_srcs",
    "pyi_srcs",
    "refs",
    "sig",
    "src",
    "srcs",
    "test_runner",
    "textual_hdrs",
    "translations",
    "types",
    "values",
] + [file_class + "_srcs" for file_class in KNOWN_SEMANTIC_FILE_CLASSES]

def _bare(extensions):
    """Returns the file extensions without the leading dot."""
    return [extension.removeprefix(".") for extension in extensions]

def _lang_extensions(lang):
    """Returns the file extensions of one lang.json, without the leading dot."""
    return _bare(LANGS[lang]["quality"]["file_extensions"])

RUST = "rust"

UPSTREAM_RUST_EXTENSIONS = _lang_extensions(RUST)

GO = "go"

UPSTREAM_GO_EXTENSIONS = _lang_extensions(GO)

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

_UPSTREAM_PYTHON_CLASS_EXTENSIONS = {
    "python": ["py"],
    "python_stub": ["pyi"],
}

_SHELL = "shell"

def _class_by_extension(extensions_by_class):
    return {extension: class_id for class_id, extensions in extensions_by_class.items() for extension in extensions}

_COMPILED_CLASS_BY_EXTENSION = _class_by_extension(
    UPSTREAM_CC_CLASS_EXTENSIONS |
    UPSTREAM_JVM_CLASS_EXTENSIONS |
    {GO: UPSTREAM_GO_EXTENSIONS, PROTOBUF: UPSTREAM_PROTOBUF_EXTENSIONS, RUST: UPSTREAM_RUST_EXTENSIONS},
)

_UPSTREAM_CLASS_BY_EXTENSION = _COMPILED_CLASS_BY_EXTENSION | _class_by_extension(
    _UPSTREAM_PYTHON_CLASS_EXTENSIONS |
    {_SHELL: _bare(CORE_FAMILIES[_SHELL]["file_extensions"])},
)

_TEMPLATE_FAMILY = "html_template"

def _language_class_by_extension():
    """Maps each file extension to the class with its name in the family that claims it, such as .scss, or else to the first class of that family; an extension no family claims maps to the class with its name. Leaves out the families that share an extension, such as Kubernetes and Ansible, or claim one that another family has a file name with, such as .txt and CMakeLists.txt: their extensions do not show what a file holds. The template family claims nothing here: a template tag makes an HTML page a template, its extension does not."""
    claims = {}
    by_class = {}
    families = [row for family, row in CORE_FAMILIES.items() if family != _TEMPLATE_FAMILY] + [row.get("quality", {}) for row in LANGS.values()]
    for quality in families:
        extensions = _bare(quality.get("file_extensions", []))
        if quality.get("classes"):
            by_class[quality["classes"][0]] = extensions
        named = [name.rpartition(".")[2] for name in quality.get("file_names", []) if "." in name]
        for extension in extensions + named:
            claims[extension] = claims.get(extension, 0) + 1
    distinct = {class_id: extensions for class_id, extensions in by_class.items() if all([claims[e] == 1 for e in extensions])}
    own_class = {e: e for quality in families if quality.get("classes") and quality["classes"][0] in distinct for e in distinct[quality["classes"][0]] if e in quality["classes"]}
    unclaimed = {class_id: class_id for class_id in TAXONOMY_CLASSES if class_id not in claims}
    return unclaimed | _class_by_extension(distinct) | own_class | _UPSTREAM_CLASS_BY_EXTENSION

_LANGUAGE_CLASS_BY_EXTENSION = _language_class_by_extension()

def upstream_source_class(extension):
    """Returns the semantic file class for one upstream native extension, or ""."""
    return _UPSTREAM_CLASS_BY_EXTENSION.get(extension, "")

def language_source_class(extension):
    """Returns a class of the language the extension names, or "" when the extension does not name one."""
    return _LANGUAGE_CLASS_BY_EXTENSION.get(extension, "")

def is_twirl_template(basename):
    """Reports whether a name is that of a Twirl template, such as page.scala.html, which holds Scala code between the markup."""
    return basename.rpartition(".")[0].endswith(".scala")

def plain_source_class(basename):
    """Returns the class of the language a file of a plain target holds, or "" when its name does not tell or it is a Twirl template."""
    return "" if is_twirl_template(basename) else language_source_class(basename.rpartition(".")[2])

def spec_extensions(spec):
    """Returns the extensions that a (class, extension or extensions) spec names."""
    return spec[1] if type(spec[1]) == "list" else [spec[1]]

def spec_source_files(files, spec):
    """Returns the source files that a (class, extension or extensions) spec matches, or the files named like a class in a (class,) spec."""
    if len(spec) == 1:
        return [f for f in files if f.is_source and is_named_source(spec[0], f.basename)]
    extensions = spec_extensions(spec)
    return [f for f in files if f.is_source and f.extension in extensions and not is_twirl_template(f.basename)]

def is_workspace_file(f):
    """Reports whether a file lives in the main repository."""
    return not f.short_path.startswith("../")

def _attribute_targets(value):
    """Returns the targets in the value of an attribute of any type."""
    items = value.keys() + value.values() if type(value) == "dict" else [value]
    targets = []
    for item in items:
        targets += [t for t in (item if type(item) == "list" else [item]) if type(t) == "Target"]
    return targets

def own_source_files(rule):
    """Returns the main-repository source files that a rule's public attributes other than data list by label, leaving out those that another target in them passes on."""
    found = []
    for name in dir(rule.files):
        if name.startswith("_") or name == "data":
            continue
        for dep in _attribute_targets(getattr(rule.attr, name)):
            path = dep.label.package + "/" + dep.label.name if dep.label.package else dep.label.name
            found += [f for f in dep.files.to_list() if f.is_source and f.short_path == path]
    return found

def holds_workspace_source(rule_files, generated = True):
    """Reports whether a public rule attribute holds a main-repository file of a compiled upstream source class, counting generated files unless generated is False."""
    for name in dir(rule_files):
        if name.startswith("_"):
            continue
        for f in getattr(rule_files, name):
            if f.extension in _COMPILED_CLASS_BY_EXTENSION and is_workspace_file(f) and (generated or f.is_source):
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
    class_id: {
        "names": quality["file_names"],
        "suffixes": quality.get("file_extensions", []),
    }
    for class_id, quality in ({lang: row.get("quality", {}) for lang, row in LANGS.items()} | CORE_FAMILIES).items()
    if "file_names" in quality
} | {
    "go_module": {"names": [LOCK_REGISTRY[GO]["manifest"], "go.work"], "suffixes": []},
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

SCHEMAS_ATTRS = {
    "schemas": attr.label_list(allow_files = [".json"], doc = "The JSON Schemas that the checked files name, each by its path relative to the file."),
}

LINKS_ATTRS = {
    "links": attr.label_list(allow_files = True, doc = "The files that the checked pages link to. They are never checked as sources."),
    "public_dir": attr.string(doc = "A folder, as a path from the workspace root, whose linked files the site also serves at site_root, such as the public folder of a Vite or Angular app."),
    "site_builder": attr.string(doc = "The tool that builds these pages into a site, whose own pages a link may name: sphinx for MyST pages, javadoc for an overview page.", values = ["", "javadoc", "sphinx"]),
    "site_root": attr.string(doc = "The folder that a link which starts with / is relative to, as a path from the workspace root; . is the workspace root itself. Without it, Markdown uses the workspace root, and any other page has no root unless root_dir in lychee.toml names one."),
}

def links_error(what, links, pages, srcs_attr, generated_links = False):
    """Returns the error for the links attribute of a target whose linking files are in srcs_attr, or ""; generated_links accepts files that a build makes."""
    generated = [link.short_path for link in links if not link.is_source]
    if generated and not generated_links:
        return what + ": links holds generated files, which are missing when the source is read on GitHub; link to the page's site URL instead of " + ", ".join(generated)
    if links and not pages:
        return "%s: links needs %s; links are the targets of links in checked pages, never sources" % (what, srcs_attr)
    return ""

def site_root_error(what, site_root):
    """Returns the error for a site_root that is not a clean path from the workspace root, or ""."""
    if site_root in ["", "."]:
        return ""
    if "\\" in site_root or any([part in ["", ".", ".."] for part in site_root.split("/")]):
        return "%s: site_root is a folder's path from the workspace root, such as docs/site, or . for the workspace root; got '%s'" % (what, site_root)
    return ""

def public_dir_error(what, public_dir, site_root):
    """Returns the error for a public_dir that is not a clean path to a folder, or that has no site_root to serve it at."""
    if not public_dir:
        return ""
    if not site_root:
        return what + ": public_dir needs site_root, the folder that the site serves its files at"
    if "\\" in public_dir or any([part in ["", ".", ".."] for part in public_dir.split("/")]):
        return "%s: public_dir is a folder's path from the workspace root, such as web/public; got '%s'" % (what, public_dir)
    return ""

def served_path(f, public_dir, site_root):
    """Returns where the site also serves a linked file that is below public_dir, or None."""
    if not public_dir or not f.short_path.startswith(public_dir + "/"):
        return None
    served = f.short_path[len(public_dir) + 1:]
    return served if site_root == "." else site_root + "/" + served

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
    """Validates the shape and class IDs of direct_sources; aspect_direct_maps_or_error checks the members, where the depsets are flattened anyway."""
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

_INERT_NATIVE_KINDS = {kind: True for kind in QUALITY_INERT["kinds"]}

_INERT_RULE_FILES = {Label(f): True for f in QUALITY_INERT["rule_files"]}

OWN_REPO = Label("//core").repo_name

def _is_inert(kind):
    if kind.file_label == None:
        return kind.rule_name in _INERT_NATIVE_KINDS
    return kind.file_label in _INERT_RULE_FILES

def quality_admits(ctx):
    """Propagation predicate for the bundle and docs aspects: visits every rule kind except those known to carry no sources."""
    return not _is_inert(ctx.rule.qualified_kind)

_HELPER_LANGUAGES = {
    "cc": "cc",
    "csharp": "dotnet",
    "fsharp": "dotnet",
    "go": "go",
    "java": "jvm",
    "javascript": "javascript",
    "kotlin": "jvm",
    "python": "python",
    "rust": "rust",
    "scala": "jvm",
    "typescript": "javascript",
}

_CC_INFO_RULE_FILES = [
    "//go/private:defs.bzl",
    "//rust/private:defs.bzl",
    "//rust/private:upstream.bzl",
    "@rules_go//go/private/rules:binary.bzl",
    "@rules_rust//rust/private:rust.bzl",
]

_RULE_FILE_LANGUAGES = {
    Label(f): [helper] + (["cc"] if f in _CC_INFO_RULE_FILES else [])
    for lang, helper in _HELPER_LANGUAGES.items()
    for f in ["//{}/private:defs.bzl".format(lang)] + LANGS[lang]["rule_files"]
}

def language_helper_admits(language):
    """Returns the propagation predicate of a helper aspect that reads only one language's targets: it also skips rule kinds whose rule file defines only targets that cannot carry that language, so cc helpers still visit every kind that may return CcInfo."""

    def admits(ctx):
        return quality_admits(ctx) and language in _RULE_FILE_LANGUAGES.get(ctx.rule.qualified_kind.file_label, [language])

    return admits

def forwarded_upstream(attrs, provider):
    """Returns the upstream target when it carries the provider."""
    if not hasattr(attrs, "upstream"):
        return None
    upstream = single_target(attrs.upstream)
    return upstream if upstream != None and provider in upstream else None
