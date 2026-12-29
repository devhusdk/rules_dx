"""Source ownership rules for dx quality."""

load("@dx_langs//:langs.bzl", "CORE_FAMILIES", "LANGS")
load("//core:wrapper.bzl", "dx_source_library")
load(":sources.bzl", "NAMED_SOURCE_CLASSES", "named_source_library")

visibility(["//..."])

HTML_TEMPLATE_ENGINES = ["jinja", "jinja2", "j2", "tmpl"]

SOURCE_EXTENSIONS = {
    "cue": ["cue"],
    "gherkin": ["feature"],
    "html_template": ["html", "htm", "njk", "hbs", "gohtml"] + HTML_TEMPLATE_ENGINES,
    "jsonnet": ["jsonnet", "libsonnet"],
    "jupyter": ["ipynb"],
    "latex": ["tex", "sty", "cls"],
    "nix": ["nix"],
    "pkl": ["pkl"],
    "typst": ["typ"],
    "xml": ["csproj", "fsproj", "wsdl", "xml", "xsd", "xsl", "xslt"],
    "yaml": ["yaml", "yml"],
}

def _extensions(family):
    return [extension.removeprefix(".") for extension in CORE_FAMILIES[family]["file_extensions"]]

_CSS_EXTENSIONS = ["css"]

_JSON_EXTENSIONS = ["json"]

_JSONC_EXTENSIONS = ["jsonc"]

_JSON5_EXTENSIONS = ["json5"]

_VARIANTS = {
    "css": {"less": ["less"], "scss": ["scss"]},
    "json": {"json5": _JSON5_EXTENSIONS, "jsonc": _JSONC_EXTENSIONS},
}

_FOLDERS = {
    "yaml": {"github_workflow": ".github/workflows"},
}

def source_library_classes(language):
    """Lists the file classes that the sources of the language's library can have."""
    return [language] + _VARIANTS.get(language, {}).keys() + _FOLDERS.get(language, {}).keys()

_TOML_EXTENSIONS = ["toml"]

def _suffixes(extensions):
    return {"names": [], "suffixes": ["." + extension for extension in extensions]}

LEFTOVER_NAMES = {
    "css": _suffixes(_CSS_EXTENSIONS + [extension for extensions in _VARIANTS["css"].values() for extension in extensions]),
    "json": _suffixes(_JSON_EXTENSIONS + _JSON5_EXTENSIONS + _JSONC_EXTENSIONS),
    "toml": _suffixes(_TOML_EXTENSIONS),
} | {
    family: _suffixes(_extensions(family))
    for family in ["graphql", "html", "markdown", "shell"]
} | {
    family: {"names": [], "suffixes": LANGS[family]["quality"]["file_extensions"]}
    for family in ["elixir", "powershell"]
} | {
    family: NAMED_SOURCE_CLASSES[family]
    for family in ["go_module", "starlark"]
}

def shell_name_error(basename):
    """Returns the error for a basename that no shell file has, or ""; Starlark cannot read the shebang of a file without an extension, so the runner does."""
    suffixes = CORE_FAMILIES["shell"]["file_extensions"]
    if "." not in basename or (basename.endswith(tuple(suffixes)) and basename not in suffixes):
        return ""
    return "'%s' is not a shell file name; accepted names: %s, a name without an extension" % (basename, ", ".join(["*" + suffix for suffix in suffixes]))

css_library = dx_source_library("css", _CSS_EXTENSIONS, "CSS, SCSS and Less", variants = _VARIANTS["css"])
cue_library = dx_source_library("cue", SOURCE_EXTENSIONS["cue"], "CUE")
gherkin_library = dx_source_library("gherkin", SOURCE_EXTENSIONS["gherkin"], "Gherkin")
go_module_library = named_source_library(
    "go_module",
    doc = "Owns the go.mod and go.work files of one package for dx quality.",
    srcs_doc = "go.mod and go.work files of this package.",
)
graphql_library = dx_source_library("graphql", _extensions("graphql"), "GraphQL")
html_library = dx_source_library("html", _extensions("html"), "HTML", links = True, generated_links = True)
html_template_library = dx_source_library("html_template", SOURCE_EXTENSIONS["html_template"], "HTML template")
json_library = dx_source_library("json", _JSON_EXTENSIONS, "JSON", schemas = True, variants = _VARIANTS["json"])
jsonnet_library = dx_source_library("jsonnet", SOURCE_EXTENSIONS["jsonnet"], "Jsonnet")
jupyter_library = dx_source_library("jupyter", SOURCE_EXTENSIONS["jupyter"], "Jupyter notebook")
latex_library = dx_source_library("latex", SOURCE_EXTENSIONS["latex"], "LaTeX")
markdown_library = dx_source_library("markdown", _extensions("markdown"), "Markdown", links = True)
nix_library = dx_source_library("nix", SOURCE_EXTENSIONS["nix"], "Nix")
pkl_library = dx_source_library("pkl", SOURCE_EXTENSIONS["pkl"], "Pkl")
shell_library = named_source_library(
    "shell",
    doc = "Owns the shell scripts of one package for dx quality.",
    srcs_doc = "Shell scripts of this package: *.sh, *.bash, *.bats, and files without an extension that start with a shell shebang line.",
    name_error = shell_name_error,
)
starlark_library = named_source_library(
    "starlark",
    doc = "Owns the BUILD and Starlark files of one package for dx quality.",
    srcs_doc = "BUILD, WORKSPACE, *.bazel, *.bzl and *.star files of this package.",
)
text_library = dx_source_library("text", _extensions("text"), "Text")
toml_library = dx_source_library("toml", _TOML_EXTENSIONS, "TOML", schemas = True)
typst_library = dx_source_library("typst", SOURCE_EXTENSIONS["typst"], "Typst")
xml_library = dx_source_library("xml", SOURCE_EXTENSIONS["xml"], "XML")
yaml_library = dx_source_library("yaml", SOURCE_EXTENSIONS["yaml"], "YAML", schemas = True, folders = _FOLDERS["yaml"])
