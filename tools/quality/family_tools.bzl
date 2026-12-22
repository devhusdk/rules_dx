"""Quality tool rows of every family, rendered into //core/quality:tools_registry.bzl."""

load("//ansible/private/quality:ansible_tools.bzl", _ANSIBLE = "TOOLS")
load("//bicep/private/quality:bicep_tools.bzl", _BICEP = "TOOLS")
load("//cc/private/quality:cc_tools.bzl", _CC = "TOOLS")
load("//cloudformation/private/quality:cloudformation_tools.bzl", _CLOUDFORMATION = "TOOLS")
load("//cmake/private/quality:cmake_tools.bzl", _CMAKE = "TOOLS")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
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

FAMILY_TOOLS = {
    "ansible": _ANSIBLE,
    "beam": _BEAM,
    "bicep": _BICEP,
    "cc": _CC,
    "cloudformation": _CLOUDFORMATION,
    "cmake": _CMAKE,
    "core": _CORE,
    "cue": _CUE,
    "d": _D,
    "dart": _DART,
    "dockerfile": _DOCKERFILE,
    "dotnet": _DOTNET,
    "fortran": _FORTRAN,
    "go": _GO,
    "haskell": _HASKELL,
    "html_template": _HTML_TEMPLATE,
    "js": _JS,
    "jsonnet": _JSONNET,
    "julia": _JULIA,
    "jvm": _JVM,
    "kubernetes": _KUBERNETES,
    "latex": _LATEX,
    "lua": _LUA,
    "make": _MAKE,
    "nix": _NIX,
    "oci_image": _OCI_IMAGE,
    "ocaml": _OCAML,
    "perl": _PERL,
    "php": _PHP,
    "pkl": _PKL,
    "powershell": _POWERSHELL,
    "python": _PYTHON,
    "rego": _REGO,
    "ruby": _RUBY,
    "rust": _RUST,
    "shell": _SHELL,
    "sql": _SQL,
    "swift": _SWIFT,
    "terraform": _TERRAFORM,
    "text": _TEXT,
    "typst": _TYPST,
    "xml": _XML,
    "yaml": _YAML,
    "zig": _ZIG,
}

_PLACEHOLDER = "@@platforms:"

def _compact_platforms(families):
    """Returns families with each support entry's platforms list swapped for a numbered placeholder, plus the one-line renderings by number."""
    lines = []
    out = {}
    for family, rows in families.items():
        new_rows = []
        for row in rows:
            new_row = json.decode(json.encode(row))
            for entry in new_row.get("support", []):
                platforms = entry["platforms"]
                unknown = [p for p in platforms if p not in HOST_PLATFORMS]
                if unknown:
                    fail("tool {} of family {} lists platforms outside HOST_PLATFORMS: {}".format(new_row.get("id"), family, unknown))
                entry["platforms"] = "{}{}@@".format(_PLACEHOLDER, len(lines))
                lines.append("[" + ", ".join([json.encode(p) for p in platforms]) + "]")
            new_rows.append(new_row)
        out[family] = new_rows
    return out, lines

def tools_registry_bzl():
    """Returns the source of //core/quality:tools_registry.bzl."""
    compact, lines = _compact_platforms(FAMILY_TOOLS)
    pieces = json.encode_indent(compact, indent = "  ").split('"' + _PLACEHOLDER)
    body = [pieces[0]]
    for piece in pieces[1:]:
        index, _, rest = piece.partition('@@"')
        body.append(lines[int(index)])
        body.append(rest)
    return ('"""Generated from every family tool in //tools/quality:family_tools.bzl by //core/quality:tools_registry; refresh with bazel run //core/quality:tools_registry."""\n\n' +
            'visibility("private")\n\n' +
            'FAMILY_TOOL_ROWS = json.decode(r"""' + "".join(body) + '""")\n')
