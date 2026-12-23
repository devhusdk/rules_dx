"""The rules_dx python extension: the pinned interpreters and one hub that names the default version's toolchains per platform."""

load("@rules_py//py/private/interpreter:repository.bzl", "python_interpreter")
load("//core:platform_key.bzl", "arch_name")
load("//core/modules:versions.bzl", "PYTHON_VERSION")
load(":pbs_stripped.bzl", "PBS_STRIPPED")

visibility(["//python", "//python/tests"])

PLATFORMS = {
    "aarch64-apple-darwin": struct(os = "macos", cpu = "aarch64", sys_platform = "darwin", platform_tag = "darwin"),
    "aarch64-pc-windows-msvc": struct(os = "windows", cpu = "aarch64", sys_platform = "win32", platform_tag = "win_arm64"),
    "aarch64-unknown-linux-gnu": struct(os = "linux", cpu = "aarch64", sys_platform = "linux", platform_tag = "aarch64-linux-gnu"),
    "x86_64-apple-darwin": struct(os = "macos", cpu = "x86_64", sys_platform = "darwin", platform_tag = "darwin"),
    "x86_64-pc-windows-msvc": struct(os = "windows", cpu = "x86_64", sys_platform = "win32", platform_tag = "win_amd64"),
    "x86_64-unknown-linux-gnu": struct(os = "linux", cpu = "x86_64", sys_platform = "linux", platform_tag = "x86_64-linux-gnu"),
}

_PBS_BASE_URL = "https://github.com/astral-sh/python-build-standalone/releases/download"

def _repo_name(triple):
    return "python_" + triple.replace("-", "_")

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

dx_py_cc_toolchain(
    name = "py_cc_{slug}",
    base = "@{repo}//:py_cc_toolchain",
    platform_machine = "{platform_machine}",
    platform_tag = "{platform_tag}",
    sys_platform = "{sys_platform}",
)"""

def _hub_impl(rctx):
    lines = [
        'load("{}", "dx_py_cc_toolchain")'.format(str(Label("//python/private:py_cc_toolchain.bzl"))),
        'load("{}", "py_exec_tools_toolchain")'.format(str(Label("@rules_python//python:py_exec_tools_toolchain.bzl"))),
        'package(default_visibility = ["//visibility:public"])',
        _RULES_PYTHON_EXEC_TOOLS.format(precompiler = str(Label("@rules_python//tools/precompiler:precompiler"))),
    ]
    for triple, platform in sorted(PLATFORMS.items()):
        lines.append(_PLATFORM_TOOLCHAINS.format(
            platform_machine = platform.cpu,
            platform_tag = platform.platform_tag,
            repo = _repo_name(triple),
            slug = "{}_{}".format(platform.os, arch_name(platform.cpu)),
            sys_platform = platform.sys_platform,
        ))
    rctx.file("BUILD.bazel", "\n".join(lines) + "\n")
    return rctx.repo_metadata(reproducible = True)

_hub = repository_rule(
    implementation = _hub_impl,
)

def _impl(module_ctx):
    pins = json.decode(module_ctx.read(Label("//python:pins.json")))
    version = PYTHON_VERSION
    for mod in module_ctx.modules:
        if not mod.is_root:
            continue
        for tag in mod.tags.toolchain:
            version = tag.python_version
    if version not in pins["versions"]:
        fail("python_version {} is not pinned; pinned: {}".format(version, ", ".join(pins["versions"])))
    index = PBS_STRIPPED.get(pins["release"], {})
    archives = {}
    for triple in PLATFORMS:
        key = "{}/{}".format(version, triple)
        if key not in index:
            fail("python-build-standalone {} has no stripped {} in python/private/pbs_stripped.bzl".format(pins["release"], key))
        archives[triple] = index[key]
    compilers = {
        triple: ["{}/{}/{}".format(_PBS_BASE_URL, pins["release"], filename), sha256]
        for triple, (filename, sha256) in archives.items()
    }
    for triple, (filename, _) in archives.items():
        url, sha256 = compilers[triple]
        python_interpreter(
            name = _repo_name(triple),
            abi_flags = "",
            bytecode_compilers = compilers,
            platform = triple,
            python_version = filename[len("cpython-"):filename.find("+")],
            sha256 = sha256,
            strip_prefix = "python",
            url = url,
        )
    _hub(name = "dx_python_toolchains")
    return module_ctx.extension_metadata(reproducible = True)

python = module_extension(
    implementation = _impl,
    tag_classes = {
        "toolchain": tag_class(attrs = {"python_version": attr.string(mandatory = True, doc = "Pinned Python version of the default toolchain.")}),
    },
)
