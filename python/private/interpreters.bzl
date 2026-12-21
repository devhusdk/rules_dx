"""The rules_dx python extension: one interpreter toolchain hub with no version target setting."""

load("@rules_py//py/private/interpreter:repository.bzl", "python_interpreter")
load("//core:root_only.bzl", "warn_dropped_tags")
load("//core:toolchain_hub.bzl", "toolchain_target")
load(":pbs_stripped.bzl", "PBS_STRIPPED")

visibility(["//python", "//python/tests"])

_TOOLCHAINS_ON = str(Label("//config:toolchains_on"))

PLATFORMS = {
    "aarch64-apple-darwin": struct(os = "macos", cpu = "aarch64", sys_platform = "darwin", platform_tag = "darwin"),
    "aarch64-pc-windows-msvc": struct(os = "windows", cpu = "aarch64", sys_platform = "win32", platform_tag = "win_arm64"),
    "aarch64-unknown-linux-gnu": struct(os = "linux", cpu = "aarch64", sys_platform = "linux", platform_tag = "aarch64-linux-gnu"),
    "x86_64-apple-darwin": struct(os = "macos", cpu = "x86_64", sys_platform = "darwin", platform_tag = "darwin"),
    "x86_64-pc-windows-msvc": struct(os = "windows", cpu = "x86_64", sys_platform = "win32", platform_tag = "win_amd64"),
    "x86_64-unknown-linux-gnu": struct(os = "linux", cpu = "x86_64", sys_platform = "linux", platform_tag = "x86_64-linux-gnu"),
}

_PBS_BASE_URL = "https://github.com/astral-sh/python-build-standalone/releases/download"

def _repo_name(version, triple):
    return "python_{}_{}".format(version.replace(".", "_"), triple.replace("-", "_"))

_RULES_PYTHON_EXEC_TOOLS = """
py_exec_tools_toolchain(
    name = "rules_python_exec_tools",
    precompiler = "{precompiler}",
)"""

_PY_CC_TOOLCHAIN = """
dx_py_cc_toolchain(
    name = "{name}",
    base = "@{repo}//:py_cc_toolchain",
    platform_machine = "{platform_machine}",
    platform_tag = "{platform_tag}",
    sys_platform = "{sys_platform}",
)"""

def _hub_impl(rctx):
    version = rctx.attr.python_version
    lines = [
        'load("{}", "dx_py_cc_toolchain")'.format(str(Label("//python/private:py_cc_toolchain.bzl"))),
        'load("{}", "py_exec_tools_toolchain")'.format(str(Label("@rules_python//python:py_exec_tools_toolchain.bzl"))),
        'package(default_visibility = ["//visibility:public"])',
        _RULES_PYTHON_EXEC_TOOLS.format(precompiler = str(Label("@rules_python//tools/precompiler:precompiler"))),
    ]
    for triple, platform in sorted(PLATFORMS.items()):
        repo = _repo_name(version, triple)
        constraints = [
            "@platforms//os:" + platform.os,
            "@platforms//cpu:" + platform.cpu,
        ]
        settings = [_TOOLCHAINS_ON]
        lines.append(_PY_CC_TOOLCHAIN.format(
            name = repo + "_py_cc_toolchain",
            repo = repo,
            platform_machine = platform.cpu,
            platform_tag = platform.platform_tag,
            sys_platform = platform.sys_platform,
        ))
        for suffix, toolchain, toolchain_type, target_side in [
            ("", "@{}//:runtime".format(repo), "@bazel_tools//tools/python:toolchain_type", True),
            ("_py_cc", ":{}_py_cc_toolchain".format(repo), "@rules_python//python/cc:toolchain_type", True),
            ("_exec_tools", "@{}//:runtime".format(repo), "@rules_py//py/private/toolchain:exec_tools_toolchain_type", False),
            ("_rules_python_exec_tools", ":rules_python_exec_tools", "@rules_python//python:exec_tools_toolchain_type", False),
        ]:
            lines.append("\n" + toolchain_target(
                name = repo + suffix,
                toolchain = toolchain,
                toolchain_type = toolchain_type,
                exec_compatible_with = None if target_side else constraints,
                target_compatible_with = constraints if target_side else None,
                target_settings = settings if target_side else [_TOOLCHAINS_ON],
            ).rstrip("\n"))
    rctx.file("BUILD.bazel", "\n".join(lines) + "\n")
    return rctx.repo_metadata(reproducible = True)

_hub = repository_rule(
    implementation = _hub_impl,
    attrs = {"python_version": attr.string(mandatory = True, doc = "Pinned Python version the hub registers toolchains for.")},
)

def _impl(module_ctx):
    pins = json.decode(module_ctx.read(Label("//python:pins.json")))
    version = pins["default_version"]
    warn_dropped_tags("python", module_ctx.modules, ["toolchain"])
    for mod in module_ctx.modules:
        if not mod.is_root:
            continue
        for tag in mod.tags.toolchain:
            version = tag.python_version
    if version not in pins["versions"]:
        fail("python_version {} is not pinned; pinned: {}".format(version, ", ".join(pins["versions"])))
    index = PBS_STRIPPED.get(pins["release"], {})
    for triple in PLATFORMS:
        key = "{}/{}".format(version, triple)
        if key not in index:
            fail("python-build-standalone {} has no stripped {} in python/private/pbs_stripped.bzl".format(pins["release"], key))
        filename, sha256 = index[key]
        python_interpreter(
            name = _repo_name(version, triple),
            abi_flags = "",
            platform = triple,
            python_version = filename[len("cpython-"):filename.find("+")],
            sha256 = sha256,
            strip_prefix = "python",
            url = "{}/{}/{}".format(_PBS_BASE_URL, pins["release"], filename),
        )
    _hub(name = "dx_python_toolchains", python_version = version)
    return module_ctx.extension_metadata(reproducible = True)

python = module_extension(
    implementation = _impl,
    tag_classes = {
        "toolchain": tag_class(attrs = {"python_version": attr.string(mandatory = True, doc = "Pinned Python version of the default toolchain.")}),
    },
)
