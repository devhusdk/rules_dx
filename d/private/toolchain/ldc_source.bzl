"""The ldc_source rule: LDC built from source by the upstream compiler."""

visibility("private")

_PLATFORMS = "//command_line_option:platforms"

_SETTINGS = {
    "//command_line_option:compilation_mode": "opt",
    str(Label("//d/private/settings:bootstrap")): True,
    str(Label("@llvm-project//third-party:llvm_enable_libxml2")): False,
    str(Label("@llvm-project//third-party:llvm_enable_zlib")): False,
    str(Label("@llvm-project//third-party:llvm_enable_zstd")): False,
}

_bootstrap_transition = transition(
    implementation = lambda settings, attr: _SETTINGS | {_PLATFORMS: [Label("//tools/platforms:" + attr.built_for)] if attr.built_for else settings[_PLATFORMS]},
    inputs = [_PLATFORMS],
    outputs = _SETTINGS.keys() + [_PLATFORMS],
)

def _ldc_source_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = out, target_file = ctx.executable.src, is_executable = True)
    return [DefaultInfo(executable = out, files = depset([out]))]

ldc_source = rule(
    implementation = _ldc_source_impl,
    doc = "Builds src optimised with the upstream compiler and with an LLVM that needs no other library.",
    executable = True,
    attrs = {
        "built_for": attr.string(doc = "Name of the //tools/platforms platform to build for, on a host that LDC does not support and that runs that platform's programs; empty for the target platform."),
        "src": attr.label(cfg = _bootstrap_transition, executable = True, mandatory = True, doc = "The compiler target."),
    },
)
