"""The rule that gives the gems with a Rust extension the Rust toolchain of the build and their crates."""

visibility("public")

_CARGO = "@rules_rust//cargo:toolchain_type"

_RUSTC = "@rules_rust//rust:toolchain_type"

def _rust_gems_impl(ctx):
    cargo = ctx.toolchains[_CARGO].cargo
    toolchain = ctx.toolchains[_RUSTC]
    libclang = ctx.file._libclang
    script = ctx.actions.declare_file(ctx.label.name + ".rb")
    settings = {
        "cargo": cargo.path,
        "crates": [crate.path for crate in ctx.files.crates],
        "libclang": libclang.dirname,
        "path": script.path,
        "rustc": toolchain.rustc.path,
        "sysroot": toolchain.sysroot,
        "target": toolchain.target_triple.str,
    }
    ctx.actions.expand_template(
        template = ctx.file._template,
        output = script,
        substitutions = {"{settings}": repr(settings).replace("\": ", "\" => ")},
    )
    return [DefaultInfo(
        files = depset([script]),
        runfiles = ctx.runfiles(
            ctx.files.crates + [libclang, cargo, toolchain.rustc],
            transitive_files = toolchain.all_files,
        ),
    )]

rust_gems = rule(
    implementation = _rust_gems_impl,
    doc = "Writes the Ruby file that `rb_bundle_install` preloads so that a gem with a Rust extension builds offline with the Rust toolchain of the build.",
    attrs = {
        "crates": attr.label_list(allow_files = [".crate"], doc = "Every crate the Cargo.lock files of the gems pin."),
        "_libclang": attr.label(default = ":libclang", allow_single_file = True, cfg = "exec"),
        "_template": attr.label(default = ":rust_gems_settings.rb.tpl", allow_single_file = True),
    },
    toolchains = [_CARGO, _RUSTC],
)
