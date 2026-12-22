"""Quality tool rows of every family, rendered into //core/quality:tools_registry.bzl."""

load("//ansible/private/quality:ansible_tools.bzl", _ANSIBLE = "TOOLS")
load("//bicep/private/quality:bicep_tools.bzl", _BICEP = "TOOLS")
load("//cc/private/quality:cc_tools.bzl", _CC = "TOOLS")
load("//cloudformation/private/quality:cloudformation_tools.bzl", _CLOUDFORMATION = "TOOLS")
load("//cmake/private/quality:cmake_tools.bzl", _CMAKE = "TOOLS")
load("//core/quality:families/core_tools.bzl", _CORE = "TOOLS")
load("//core/quality:families/cue_tools.bzl", _CUE = "TOOLS")
load("//core/quality:families/html_template_tools.bzl", _HTML_TEMPLATE = "TOOLS")
load("//core/quality:families/jsonnet_tools.bzl", _JSONNET = "TOOLS")
load("//core/quality:families/latex_tools.bzl", _LATEX = "TOOLS")
load("//core/quality:families/nix_tools.bzl", _NIX = "TOOLS")
load("//core/quality:families/oci_image_tools.bzl", _OCI_IMAGE = "TOOLS")
load("//core/quality:families/php_tools.bzl", _PHP = "TOOLS")
load("//core/quality:families/pkl_tools.bzl", _PKL = "TOOLS")
load("//core/quality:families/shell_tools.bzl", _SHELL = "TOOLS")
load("//core/quality:families/text_tools.bzl", _TEXT = "TOOLS")
load("//core/quality:families/typst_tools.bzl", _TYPST = "TOOLS")
load("//core/quality:families/xml_tools.bzl", _XML = "TOOLS")
load("//core/quality:families/yaml_tools.bzl", _YAML = "TOOLS")
load("//core/quality:tool_defs.bzl", "pack_tool")
load("//d/private/quality:d_tools.bzl", _D = "TOOLS")
load("//dart/private/quality:dart_tools.bzl", _DART = "TOOLS")
load("//dockerfile/private/quality:dockerfile_tools.bzl", _DOCKERFILE = "TOOLS")
load("//dotnet/private/quality:dotnet_tools.bzl", _DOTNET = "TOOLS")
load("//erlang/private/quality:beam_tools.bzl", _BEAM = "TOOLS")
load("//fortran/private/quality:fortran_tools.bzl", _FORTRAN = "TOOLS")
load("//go/private/quality:go_tools.bzl", _GO = "TOOLS")
load("//haskell/private/quality:haskell_tools.bzl", _HASKELL = "TOOLS")
load("//java/private/quality:jvm_tools.bzl", _JVM = "TOOLS")
load("//javascript/private/quality:js_tools.bzl", _JS = "TOOLS")
load("//julia/private/quality:julia_tools.bzl", _JULIA = "TOOLS")
load("//kubernetes/private/quality:kubernetes_tools.bzl", _KUBERNETES = "TOOLS")
load("//lua/private/quality:lua_tools.bzl", _LUA = "TOOLS")
load("//make/private/quality:make_tools.bzl", _MAKE = "TOOLS")
load("//ocaml/private/quality:ocaml_tools.bzl", _OCAML = "TOOLS")
load("//perl/private/quality:perl_tools.bzl", _PERL = "TOOLS")
load("//powershell/private/quality:powershell_tools.bzl", _POWERSHELL = "TOOLS")
load("//python/private/quality:python_tools.bzl", _PYTHON = "TOOLS")
load("//rego/private/quality:rego_tools.bzl", _REGO = "TOOLS")
load("//ruby/private/quality:ruby_tools.bzl", _RUBY = "TOOLS")
load("//rust/private/quality:rust_tools.bzl", _RUST = "TOOLS")
load("//sql/private/quality:sql_tools.bzl", _SQL = "TOOLS")
load("//swift/private/quality:swift_tools.bzl", _SWIFT = "TOOLS")
load("//terraform/private/quality:terraform_tools.bzl", _TERRAFORM = "TOOLS")
load("//zig/private/quality:zig_tools.bzl", _ZIG = "TOOLS")

visibility("private")

_FAMILIES = [
    _ANSIBLE,
    _BEAM,
    _BICEP,
    _CC,
    _CLOUDFORMATION,
    _CMAKE,
    _CORE,
    _CUE,
    _D,
    _DART,
    _DOCKERFILE,
    _DOTNET,
    _FORTRAN,
    _GO,
    _HASKELL,
    _HTML_TEMPLATE,
    _JS,
    _JSONNET,
    _JULIA,
    _JVM,
    _KUBERNETES,
    _LATEX,
    _LUA,
    _MAKE,
    _NIX,
    _OCAML,
    _OCI_IMAGE,
    _PERL,
    _PHP,
    _PKL,
    _POWERSHELL,
    _PYTHON,
    _REGO,
    _RUBY,
    _RUST,
    _SHELL,
    _SQL,
    _SWIFT,
    _TERRAFORM,
    _TEXT,
    _TYPST,
    _XML,
    _YAML,
    _ZIG,
]

def tools_registry_bzl():
    """Returns the source of //core/quality:tools_registry.bzl, one tool per line."""
    tools = sorted([tool for family in _FAMILIES for tool in family], key = lambda tool: tool.id)
    return ('"""Generated from every family tool in //tools/quality:family_tools.bzl by //core/quality:tools_registry; refresh with bazel run //core/quality:tools_registry."""\n\n' +
            'visibility("private")\n\n' +
            'PACKED_TOOLS = json.decode(r"""[\n' + ",\n".join([json.encode(pack_tool(tool)) for tool in tools]) + '\n]""")\n')
