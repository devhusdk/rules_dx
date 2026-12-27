"""The public source libraries of core: each lists files of one language and declares their check targets."""

load("//core:wrapper.bzl", "dx_declare_checked")
load(":checks.bzl", "dx_check_aspects", "dx_check_rules")
load(":families/core.bzl", "BIOME_MEMBER", "VALE_MEMBER", _CORE_MEMBER = "MEMBER")
load(":families/cue.bzl", _CUE_MEMBER = "MEMBER")
load(":families/go_module.bzl", "MODFMT_MEMBER")
load(":families/html_template.bzl", _HTML_TEMPLATE_MEMBER = "MEMBER")
load(":families/jsonnet.bzl", _JSONNET_MEMBER = "MEMBER")
load(":families/jupyter.bzl", _JUPYTER_MEMBER = "MEMBER")
load(":families/latex.bzl", _LATEX_MEMBER = "MEMBER")
load(":families/nix.bzl", _NIX_MEMBER = "MEMBER")
load(":families/pkl.bzl", "PKL_LSP_MEMBER", _PKL_MEMBER = "MEMBER")
load(":families/shell_tools_member.bzl", _SHELL_MEMBER = "MEMBER")
load(":families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":families/typst.bzl", _TYPST_MEMBER = "MEMBER")
load(":families/web.bzl", "GRAPHQL_ESLINT_MEMBER", "PRETTIER_MEMBER", "STYLELINT_MEMBER", _GPLINT_MEMBER = "MEMBER")
load(":families/xml.bzl", _XML_MEMBER = "MEMBER")
load(":families/yaml.bzl", _YAML_MEMBER = "MEMBER")
load(
    ":source_libraries.bzl",
    "source_library_classes",
    _css_library = "css_library",
    _cue_library = "cue_library",
    _gherkin_library = "gherkin_library",
    _go_module_library = "go_module_library",
    _graphql_library = "graphql_library",
    _html_library = "html_library",
    _html_template_library = "html_template_library",
    _json_library = "json_library",
    _jsonnet_library = "jsonnet_library",
    _jupyter_library = "jupyter_library",
    _latex_library = "latex_library",
    _markdown_library = "markdown_library",
    _nix_library = "nix_library",
    _pkl_library = "pkl_library",
    _shell_library = "shell_library",
    _starlark_library = "starlark_library",
    _text_library = "text_library",
    _toml_library = "toml_library",
    _typst_library = "typst_library",
    _xml_library = "xml_library",
    _yaml_library = "yaml_library",
)

visibility(["//core/..."])

FILE_MEMBERS = [
    BIOME_MEMBER,
    GRAPHQL_ESLINT_MEMBER,
    MODFMT_MEMBER,
    PKL_LSP_MEMBER,
    PRETTIER_MEMBER,
    STYLELINT_MEMBER,
    VALE_MEMBER,
    _CORE_MEMBER,
    _CUE_MEMBER,
    _GPLINT_MEMBER,
    _HTML_TEMPLATE_MEMBER,
    _JSONNET_MEMBER,
    _JUPYTER_MEMBER,
    _LATEX_MEMBER,
    _NIX_MEMBER,
    _PKL_MEMBER,
    _SHELL_MEMBER,
    _TEXT_MEMBER,
    _TYPST_MEMBER,
    _XML_MEMBER,
    _YAML_MEMBER,
]

_css_format_aspect, _css_lint_aspect, _css_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("css"))
_css_format_check, _css_lint_check, _css_typecheck_check = dx_check_rules([_css_format_aspect, _css_lint_aspect, _css_typecheck_aspect])

_cue_format_aspect, _cue_lint_aspect, _cue_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("cue"))
_cue_format_check, _cue_lint_check, _cue_typecheck_check = dx_check_rules([_cue_format_aspect, _cue_lint_aspect, _cue_typecheck_aspect])

_gherkin_format_aspect, _gherkin_lint_aspect, _gherkin_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("gherkin"))
_gherkin_format_check, _gherkin_lint_check, _gherkin_typecheck_check = dx_check_rules([_gherkin_format_aspect, _gherkin_lint_aspect, _gherkin_typecheck_aspect])

_go_module_format_aspect, _go_module_lint_aspect, _go_module_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("go_module"))
_go_module_format_check, _go_module_lint_check, _go_module_typecheck_check = dx_check_rules([_go_module_format_aspect, _go_module_lint_aspect, _go_module_typecheck_aspect])

_graphql_format_aspect, _graphql_lint_aspect, _graphql_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("graphql"))
_graphql_format_check, _graphql_lint_check, _graphql_typecheck_check = dx_check_rules([_graphql_format_aspect, _graphql_lint_aspect, _graphql_typecheck_aspect])

_html_format_aspect, _html_lint_aspect, _html_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("html"))
_html_format_check, _html_lint_check, _html_typecheck_check = dx_check_rules([_html_format_aspect, _html_lint_aspect, _html_typecheck_aspect])

_html_template_format_aspect, _html_template_lint_aspect, _html_template_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("html_template"))
_html_template_format_check, _html_template_lint_check, _html_template_typecheck_check = dx_check_rules([_html_template_format_aspect, _html_template_lint_aspect, _html_template_typecheck_aspect])

_json_format_aspect, _json_lint_aspect, _json_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("json"))
_json_format_check, _json_lint_check, _json_typecheck_check = dx_check_rules([_json_format_aspect, _json_lint_aspect, _json_typecheck_aspect])

_jsonnet_format_aspect, _jsonnet_lint_aspect, _jsonnet_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("jsonnet"))
_jsonnet_format_check, _jsonnet_lint_check, _jsonnet_typecheck_check = dx_check_rules([_jsonnet_format_aspect, _jsonnet_lint_aspect, _jsonnet_typecheck_aspect])

_jupyter_format_aspect, _jupyter_lint_aspect, _jupyter_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("jupyter"))
_jupyter_format_check, _jupyter_lint_check, _jupyter_typecheck_check = dx_check_rules([_jupyter_format_aspect, _jupyter_lint_aspect, _jupyter_typecheck_aspect])

_latex_format_aspect, _latex_lint_aspect, _latex_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("latex"))
_latex_format_check, _latex_lint_check, _latex_typecheck_check = dx_check_rules([_latex_format_aspect, _latex_lint_aspect, _latex_typecheck_aspect])

_markdown_format_aspect, _markdown_lint_aspect, _markdown_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("markdown"))
_markdown_format_check, _markdown_lint_check, _markdown_typecheck_check = dx_check_rules([_markdown_format_aspect, _markdown_lint_aspect, _markdown_typecheck_aspect])

_nix_format_aspect, _nix_lint_aspect, _nix_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("nix"))
_nix_format_check, _nix_lint_check, _nix_typecheck_check = dx_check_rules([_nix_format_aspect, _nix_lint_aspect, _nix_typecheck_aspect])

_pkl_format_aspect, _pkl_lint_aspect, _pkl_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("pkl"))
_pkl_format_check, _pkl_lint_check, _pkl_typecheck_check = dx_check_rules([_pkl_format_aspect, _pkl_lint_aspect, _pkl_typecheck_aspect])

_shell_format_aspect, _shell_lint_aspect, _shell_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("shell"))
_shell_format_check, _shell_lint_check, _shell_typecheck_check = dx_check_rules([_shell_format_aspect, _shell_lint_aspect, _shell_typecheck_aspect])

_starlark_format_aspect, _starlark_lint_aspect, _starlark_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("starlark"))
_starlark_format_check, _starlark_lint_check, _starlark_typecheck_check = dx_check_rules([_starlark_format_aspect, _starlark_lint_aspect, _starlark_typecheck_aspect])

_text_format_aspect, _text_lint_aspect, _text_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("text"))
_text_format_check, _text_lint_check, _text_typecheck_check = dx_check_rules([_text_format_aspect, _text_lint_aspect, _text_typecheck_aspect])

_toml_format_aspect, _toml_lint_aspect, _toml_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("toml"))
_toml_format_check, _toml_lint_check, _toml_typecheck_check = dx_check_rules([_toml_format_aspect, _toml_lint_aspect, _toml_typecheck_aspect])

_typst_format_aspect, _typst_lint_aspect, _typst_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("typst"))
_typst_format_check, _typst_lint_check, _typst_typecheck_check = dx_check_rules([_typst_format_aspect, _typst_lint_aspect, _typst_typecheck_aspect])

_xml_format_aspect, _xml_lint_aspect, _xml_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("xml"))
_xml_format_check, _xml_lint_check, _xml_typecheck_check = dx_check_rules([_xml_format_aspect, _xml_lint_aspect, _xml_typecheck_aspect])

_yaml_format_aspect, _yaml_lint_aspect, _yaml_typecheck_aspect = dx_check_aspects(FILE_MEMBERS, source_library_classes("yaml"))
_yaml_format_check, _yaml_lint_check, _yaml_typecheck_check = dx_check_rules([_yaml_format_aspect, _yaml_lint_aspect, _yaml_typecheck_aspect])

def _checks(format, lint, typecheck):
    return {"format": format, "lint": lint, "typecheck": typecheck}

def css_library(name, **kwargs):
    """Owns the CSS, SCSS and Less files of one package for dx quality."""
    dx_declare_checked(_css_library, name = name, checks = _checks(_css_format_check, _css_lint_check, _css_typecheck_check), **kwargs)

def cue_library(name, **kwargs):
    """Owns the CUE files of one package for dx quality."""
    dx_declare_checked(_cue_library, name = name, checks = _checks(_cue_format_check, _cue_lint_check, _cue_typecheck_check), **kwargs)

def gherkin_library(name, **kwargs):
    """Owns the Gherkin files of one package for dx quality."""
    dx_declare_checked(_gherkin_library, name = name, checks = _checks(_gherkin_format_check, _gherkin_lint_check, _gherkin_typecheck_check), **kwargs)

def go_module_library(name, **kwargs):
    """Owns the go.mod and go.work files of one package for dx quality."""
    dx_declare_checked(_go_module_library, name = name, checks = _checks(_go_module_format_check, _go_module_lint_check, _go_module_typecheck_check), **kwargs)

def graphql_library(name, **kwargs):
    """Owns the GraphQL files of one package for dx quality."""
    dx_declare_checked(_graphql_library, name = name, checks = _checks(_graphql_format_check, _graphql_lint_check, _graphql_typecheck_check), **kwargs)

def html_library(name, **kwargs):
    """Owns the HTML files of one package for dx quality."""
    dx_declare_checked(_html_library, name = name, checks = _checks(_html_format_check, _html_lint_check, _html_typecheck_check), **kwargs)

def html_template_library(name, **kwargs):
    """Owns the HTML template files of one package for dx quality."""
    dx_declare_checked(_html_template_library, name = name, checks = _checks(_html_template_format_check, _html_template_lint_check, _html_template_typecheck_check), **kwargs)

def json_library(name, **kwargs):
    """Owns the JSON files of one package for dx quality."""
    dx_declare_checked(_json_library, name = name, checks = _checks(_json_format_check, _json_lint_check, _json_typecheck_check), **kwargs)

def jsonnet_library(name, **kwargs):
    """Owns the Jsonnet files of one package for dx quality."""
    dx_declare_checked(_jsonnet_library, name = name, checks = _checks(_jsonnet_format_check, _jsonnet_lint_check, _jsonnet_typecheck_check), **kwargs)

def jupyter_library(name, **kwargs):
    """Owns the Jupyter notebooks of one package for dx quality."""
    dx_declare_checked(_jupyter_library, name = name, checks = _checks(_jupyter_format_check, _jupyter_lint_check, _jupyter_typecheck_check), **kwargs)

def latex_library(name, **kwargs):
    """Owns the LaTeX files of one package for dx quality."""
    dx_declare_checked(_latex_library, name = name, checks = _checks(_latex_format_check, _latex_lint_check, _latex_typecheck_check), **kwargs)

def markdown_library(name, **kwargs):
    """Owns the Markdown files of one package for dx quality."""
    dx_declare_checked(_markdown_library, name = name, checks = _checks(_markdown_format_check, _markdown_lint_check, _markdown_typecheck_check), **kwargs)

def nix_library(name, **kwargs):
    """Owns the Nix files of one package for dx quality."""
    dx_declare_checked(_nix_library, name = name, checks = _checks(_nix_format_check, _nix_lint_check, _nix_typecheck_check), **kwargs)

def pkl_library(name, **kwargs):
    """Owns the Pkl files of one package for dx quality."""
    dx_declare_checked(_pkl_library, name = name, checks = _checks(_pkl_format_check, _pkl_lint_check, _pkl_typecheck_check), **kwargs)

SHELL_CHECKS = _checks(_shell_format_check, _shell_lint_check, _shell_typecheck_check)

def shell_library(name, **kwargs):
    """Owns the shell scripts of one package for dx quality."""
    dx_declare_checked(_shell_library, name = name, checks = SHELL_CHECKS, **kwargs)

def starlark_library(name, **kwargs):
    """Owns the BUILD and Starlark files of one package for dx quality."""
    dx_declare_checked(_starlark_library, name = name, checks = _checks(_starlark_format_check, _starlark_lint_check, _starlark_typecheck_check), **kwargs)

def text_library(name, **kwargs):
    """Owns the text files of one package for dx quality."""
    dx_declare_checked(_text_library, name = name, checks = _checks(_text_format_check, _text_lint_check, _text_typecheck_check), **kwargs)

def toml_library(name, **kwargs):
    """Owns the TOML files of one package for dx quality."""
    dx_declare_checked(_toml_library, name = name, checks = _checks(_toml_format_check, _toml_lint_check, _toml_typecheck_check), **kwargs)

def typst_library(name, **kwargs):
    """Owns the Typst files of one package for dx quality."""
    dx_declare_checked(_typst_library, name = name, checks = _checks(_typst_format_check, _typst_lint_check, _typst_typecheck_check), **kwargs)

def xml_library(name, **kwargs):
    """Owns the XML files of one package for dx quality."""
    dx_declare_checked(_xml_library, name = name, checks = _checks(_xml_format_check, _xml_lint_check, _xml_typecheck_check), **kwargs)

def yaml_library(name, **kwargs):
    """Owns the YAML files of one package for dx quality."""
    dx_declare_checked(_yaml_library, name = name, checks = _checks(_yaml_format_check, _yaml_lint_check, _yaml_typecheck_check), **kwargs)
