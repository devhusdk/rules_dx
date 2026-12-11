"""Transitions that put OCaml targets in the configurations the rules_ocaml toolchain choice implies."""

load("@bazel_skylib//lib:paths.bzl", "paths")

TOOLCHAIN = "@rules_ocaml//toolchain"

HOST_PLATFORM = "//command_line_option:host_platform"

PLATFORMS = "//command_line_option:platforms"

NS_PREFIXES = "@rules_ocaml//cfg/ns:prefixes"

NS_SUBMODULES = "@rules_ocaml//cfg/ns:submodules"

LINK_LEVEL = "@rules_ocaml//cfg/library/linkage:level"

_COMPILATION_MODE = "//command_line_option:compilation_mode"

_BAZEL_HOST = Label("@bazel_tools//tools:host_platform")

_PLATFORMS_BY_TOOLCHAIN = {
    "ocamlc": ("ocamlc.opt", "ocamlc.byte"),
    "ocamlc.byte": ("ocamlc.byte", "ocamlc.byte"),
    "ocamlc.opt": ("ocamlc.opt", "vm_any"),
    "ocamlopt": ("ocamlopt.opt", "ocamlopt.opt"),
    "ocamlopt.byte": ("ocamlopt.byte", "sys_any"),
    "ocamlopt.opt": ("ocamlopt.opt", "ocamlopt.opt"),
}

_EXECUTABLE_TARGETS = {
    "ocamlc.opt": "ocamlc.byte",
    "ocamlopt.byte": "ocamlopt.opt",
}

def _platform(name):
    return str(Label("@rules_ocaml//platform:" + name))

def _unchanged(host, platforms):
    return {HOST_PLATFORM: str(host), PLATFORMS: [str(p) for p in platforms]}

def compat_settings(settings):
    """Returns the host and target platforms the selected toolchain puts a module, signature or library on."""
    toolchain = settings[TOOLCHAIN]
    host = settings[HOST_PLATFORM]
    if toolchain == "nop" or host.name == toolchain:
        return _unchanged(host, settings[PLATFORMS])
    if toolchain not in _PLATFORMS_BY_TOOLCHAIN:
        fail("ocaml: unknown toolchain {}; expected nop or one of {}".format(toolchain, ", ".join(sorted(_PLATFORMS_BY_TOOLCHAIN))))
    host_name, target_name = _PLATFORMS_BY_TOOLCHAIN[toolchain]
    return {HOST_PLATFORM: _platform(host_name), PLATFORMS: [_platform(target_name)]}

def executable_compat_settings(settings):
    """Returns the host and target platforms the selected toolchain puts an executable on."""
    host = settings[HOST_PLATFORM]
    platforms = settings[PLATFORMS]
    if settings[TOOLCHAIN] == "nop" or host == _BAZEL_HOST or host != platforms[0]:
        return compat_settings(settings)
    target = _EXECUTABLE_TARGETS.get(host.name)
    if target == None:
        return _unchanged(host, platforms)
    return {HOST_PLATFORM: str(host), PLATFORMS: [_platform(target)]}

def module_name(name):
    """Returns the OCaml module name of a target or file name."""
    stem = paths.split_extension(name.rpartition("/")[2])[0].lstrip("_").replace("'", "")
    return stem[:1].upper() + stem[1:]

def nslib_settings(name, manifest):
    """Returns the namespace settings a library's implicit resolver builds with."""
    return {NS_PREFIXES: [module_name(name)], NS_SUBMODULES: [str(label) for label in manifest]}

_PLATFORM_INPUTS = [TOOLCHAIN, HOST_PLATFORM, PLATFORMS]

def _module_impl(settings, _attr):
    return dict(compat_settings(settings), **{NS_PREFIXES: [], NS_SUBMODULES: []})

module_transition = transition(
    implementation = _module_impl,
    inputs = _PLATFORM_INPUTS,
    outputs = [NS_PREFIXES, NS_SUBMODULES, HOST_PLATFORM, PLATFORMS],
)

def _toolchain_impl(settings, _attr):
    return compat_settings(settings)

toolchain_transition = transition(
    implementation = _toolchain_impl,
    inputs = _PLATFORM_INPUTS,
    outputs = [HOST_PLATFORM, PLATFORMS],
)

def _executable_impl(settings, _attr):
    return executable_compat_settings(settings)

executable_transition = transition(
    implementation = _executable_impl,
    inputs = _PLATFORM_INPUTS,
    outputs = [HOST_PLATFORM, PLATFORMS],
)

def _nslib_impl(_settings, attr):
    return nslib_settings(attr.name, attr.manifest)

nslib_transition = transition(
    implementation = _nslib_impl,
    inputs = [],
    outputs = [NS_PREFIXES, NS_SUBMODULES],
)

def _manifest_impl(settings, _attr):
    return {LINK_LEVEL: settings[LINK_LEVEL] or 1}

manifest_transition = transition(
    implementation = _manifest_impl,
    inputs = [LINK_LEVEL],
    outputs = [LINK_LEVEL],
)

def _cc_deps_impl(_settings, _attr):
    return {_COMPILATION_MODE: "opt"}

cc_deps_transition = transition(
    implementation = _cc_deps_impl,
    inputs = [],
    outputs = [_COMPILATION_MODE],
)
