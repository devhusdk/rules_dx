"""Builds a raw rules_go binary whose rules_dx Go libraries keep the MSVC ABI on Windows, so their Go build mode matches the binary."""

load("//core:wrapper.bzl", "dx_symlink_default_info")

visibility("public")

_WINDOWS_CGO = str(Label("//go:windows_cgo"))

def _msvc_transition_impl(settings, attr):
    return {_WINDOWS_CGO: False if attr.windows else settings[_WINDOWS_CGO]}

_msvc_transition = transition(
    implementation = _msvc_transition_impl,
    inputs = [_WINDOWS_CGO],
    outputs = [_WINDOWS_CGO],
)

def _msvc_binary_impl(ctx):
    return [dx_symlink_default_info(ctx, "dx_msvc_binary")]

_msvc_binary = rule(
    implementation = _msvc_binary_impl,
    executable = True,
    attrs = {
        "upstream": attr.label(cfg = _msvc_transition, executable = True, mandatory = True),
        "windows": attr.bool(mandatory = True),
    },
)

def dx_msvc_binary(name, upstream, **kwargs):
    """Runs upstream, a raw rules_go binary, built without the MinGW move of rules_dx Go libraries on Windows."""
    _msvc_binary(
        name = name,
        upstream = upstream,
        windows = select({
            Label("@platforms//os:windows"): True,
            "//conditions:default": False,
        }),
        **kwargs,
    )
