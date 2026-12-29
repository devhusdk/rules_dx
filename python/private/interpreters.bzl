"""The rules_dx python extension: the pinned interpreters, one hub that names the default version's toolchains per platform, and one that names the version and the interpreter of the rules_dx tools."""

load("@dx_pins_data//:dx_python.bzl", _PINS = "DATA")
load("@rules_py//py/private/interpreter:repository.bzl", "python_interpreter")
load("//core:module_tags.bzl", "only_tag")
load("//core:platform_key.bzl", "arch_name")
load("//core/modules:versions.bzl", "PYTHON_VERSION")

visibility(["//python", "//python/tests"])

PLATFORMS = {
    "aarch64-apple-darwin": struct(os = "macos", cpu = "aarch64"),
    "aarch64-pc-windows-msvc": struct(os = "windows", cpu = "aarch64"),
    "aarch64-unknown-linux-gnu": struct(os = "linux", cpu = "aarch64"),
    "x86_64-apple-darwin": struct(os = "macos", cpu = "x86_64"),
    "x86_64-pc-windows-msvc": struct(os = "windows", cpu = "x86_64"),
    "x86_64-unknown-linux-gnu": struct(os = "linux", cpu = "x86_64"),
}

_PBS_BASE_URL = "https://github.com/astral-sh/python-build-standalone/releases/download"

def _repo_name(triple):
    return "python_" + triple.replace("-", "_")

def _tool_repo_name(triple, version):
    return _repo_name(triple) if version == PYTHON_VERSION else "tool_" + _repo_name(triple)

_RULES_PYTHON_EXEC_TOOLS = """
py_exec_tools_toolchain(
    name = "rules_python_exec_tools",
    precompiler = "{precompiler}",
)"""

_PLATFORM_TOOLCHAINS = """
alias(
    name = "runtime_{slug}",
    actual = "@{repo}//:runtime",
)

alias(
    name = "py_cc_{slug}",
    actual = "@{repo}//:py_cc_toolchain",
)
"""

_TOOL_ALIASES = """
alias(
    name = "interpreter_{slug}",
    actual = "@{repo}//:{binary}",
)

alias(
    name = "files_{slug}",
    actual = "@{repo}//:files",
)"""

def _slug(platform):
    return "{}_{}".format(platform.os, arch_name(platform.cpu))

def _hub_impl(rctx):
    lines = [
        'load("{}", "py_exec_tools_toolchain")'.format(str(Label("@rules_python//python:py_exec_tools_toolchain.bzl"))),
        'package(default_visibility = ["//visibility:public"])',
        _RULES_PYTHON_EXEC_TOOLS.format(precompiler = str(Label("@rules_python//tools/precompiler:precompiler"))),
    ]
    for triple, platform in sorted(PLATFORMS.items()):
        lines.append(_PLATFORM_TOOLCHAINS.format(repo = _repo_name(triple), slug = _slug(platform)))
    rctx.file("BUILD.bazel", "\n".join(lines) + "\n")
    return rctx.repo_metadata(reproducible = True)

_hub = repository_rule(
    implementation = _hub_impl,
)

def _tools_hub_impl(rctx):
    lines = [
        'package(default_visibility = ["//visibility:public"])',
        'exports_files(["version.bzl"])',
    ]
    for triple, platform in sorted(PLATFORMS.items()):
        lines.append(_TOOL_ALIASES.format(
            repo = _tool_repo_name(triple, rctx.attr.python_version),
            slug = _slug(platform),
            binary = "python.exe" if platform.os == "windows" else "bin/python3",
        ))
    rctx.file("BUILD.bazel", "\n".join(lines) + "\n")
    rctx.file("version.bzl", '"""The Python version of the default toolchain."""\n\nPYTHON_VERSION = {}\n'.format(json.encode(rctx.attr.python_version)))
    return rctx.repo_metadata(reproducible = True)

_tools_hub = repository_rule(
    implementation = _tools_hub_impl,
    attrs = {"python_version": attr.string(mandatory = True)},
)

def _interpreters(version, name):
    if version not in _PINS["versions"]:
        fail("python_version {} is not pinned; pinned: {}".format(version, ", ".join(_PINS["versions"])))
    stripped = _PINS["stripped"].get(version, {})
    archives = {}
    for triple in PLATFORMS:
        if triple not in stripped:
            fail("python-build-standalone {} has no stripped {}/{} in python/pins.json".format(_PINS["release"], version, triple))
        archives[triple] = stripped[triple]
    compilers = {
        triple: ["{}/{}/{}".format(_PBS_BASE_URL, _PINS["release"], pin["archive"]), pin["sha256"]]
        for triple, pin in archives.items()
    }
    for triple, pin in archives.items():
        filename = pin["archive"]
        url, sha256 = compilers[triple]
        python_interpreter(
            name = name(triple),
            abi_flags = "",
            bytecode_compilers = compilers,
            platform = triple,
            python_version = filename[len("cpython-"):filename.find("+")],
            sha256 = sha256,
            strip_prefix = "python",
            url = url,
        )

def _impl(module_ctx):
    tag = only_tag(module_ctx.modules, "python", "toolchain")
    version = tag.python_version if tag else PYTHON_VERSION
    _interpreters(version, _repo_name)
    if version != PYTHON_VERSION:
        _interpreters(PYTHON_VERSION, lambda triple: _tool_repo_name(triple, version))
    _hub(name = "dx_python_toolchains")
    _tools_hub(name = "dx_python_tools", python_version = version)
    return module_ctx.extension_metadata(reproducible = True)

python = module_extension(
    implementation = _impl,
    tag_classes = {
        "toolchain": tag_class(attrs = {"python_version": attr.string(mandatory = True, doc = "Pinned Python version of the default toolchain.")}),
    },
)
