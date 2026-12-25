"""Source ownership rules for dx quality."""

load("//core:wrapper.bzl", "dx_source_library")
load("//core/quality:carried_tools.bzl", "SCHEMAS_TAG")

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
    "xml": ["xml", "xsd", "xsl", "xslt", "wsdl"],
    "yaml": ["yaml", "yml"],
}

cue_library = dx_source_library("cue", SOURCE_EXTENSIONS["cue"], "CUE")
gherkin_library = dx_source_library("gherkin", SOURCE_EXTENSIONS["gherkin"], "Gherkin")
html_template_library = dx_source_library("html_template", SOURCE_EXTENSIONS["html_template"], "HTML template")
jsonnet_library = dx_source_library("jsonnet", SOURCE_EXTENSIONS["jsonnet"], "Jsonnet")
jupyter_library = dx_source_library("jupyter", SOURCE_EXTENSIONS["jupyter"], "Jupyter notebook")
latex_library = dx_source_library("latex", SOURCE_EXTENSIONS["latex"], "LaTeX")
nix_library = dx_source_library("nix", SOURCE_EXTENSIONS["nix"], "Nix")
pkl_library = dx_source_library("pkl", SOURCE_EXTENSIONS["pkl"], "Pkl")
_toml_library = dx_source_library("toml", ["toml"], "TOML", schemas = True)
typst_library = dx_source_library("typst", SOURCE_EXTENSIONS["typst"], "Typst")
xml_library = dx_source_library("xml", SOURCE_EXTENSIONS["xml"], "XML")
yaml_library = dx_source_library("yaml", SOURCE_EXTENSIONS["yaml"], "YAML")

def toml_library(name, schemas = None, tags = None, **kwargs):
    """Owns the TOML files of one package for dx quality; schemas lists the JSON Schemas that the files name, each by its path relative to the file."""
    _toml_library(
        name = name,
        schemas = schemas,
        # Why: an aspect's propagation predicate reads tags but not schemas.
        tags = (tags or []) + ([SCHEMAS_TAG] if schemas else []),
        **kwargs,
    )
