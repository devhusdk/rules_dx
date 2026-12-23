"""The ldc_source rule: LDC built from source by the upstream compiler."""

visibility("private")

_SETTINGS = {
    "//command_line_option:compilation_mode": "opt",
    str(Label(":patched_ldc")): False,
    str(Label("@llvm-project//third-party:llvm_enable_libxml2")): False,
    str(Label("@llvm-project//third-party:llvm_enable_zlib")): False,
    str(Label("@llvm-project//third-party:llvm_enable_zstd")): False,
}

_bootstrap_transition = transition(
    implementation = lambda _settings, _attr: _SETTINGS,
    inputs = [],
    outputs = _SETTINGS.keys(),
)

def _ldc_source_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = out, target_file = ctx.executable.src, is_executable = True)
    return [DefaultInfo(executable = out, files = depset([out]))]

ldc_source = rule(
    implementation = _ldc_source_impl,
    doc = "Builds src optimised with the upstream compiler, whichever compiler the D toolchain uses, and with an LLVM that needs no other library.",
    executable = True,
    attrs = {
        "src": attr.label(cfg = _bootstrap_transition, executable = True, mandatory = True, doc = "The compiler target."),
    },
)
