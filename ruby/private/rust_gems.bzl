"""The rule that gives the gems with a Rust extension the Rust toolchain of the build and their crates."""

visibility("public")

_CARGO = "@rules_rust//cargo:toolchain_type"

_RUSTC = "@rules_rust//rust:toolchain_type"

_MingwRustInfo = provider(doc = "A Rust toolchain whose host is the Windows GNU ABI of the Ruby there.", fields = ["files", "triple"])

def _mingw_rust_impl(ctx):
    return [_MingwRustInfo(files = depset(ctx.files.components), triple = ctx.attr.triple)]

mingw_rust = rule(
    implementation = _mingw_rust_impl,
    doc = "Groups the rustc, Cargo and standard library archives of a Windows GNU host.",
    attrs = {
        "components": attr.label_list(mandatory = True, allow_files = True, doc = "The files of the archives, merged into one sysroot."),
        "triple": attr.string(mandatory = True, doc = "Host and target triple of the archives."),
    },
)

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
    inputs = ctx.files.crates + [libclang]
    files = []
    if _MingwRustInfo in ctx.attr._mingw_rust:
        mingw = ctx.attr._mingw_rust[_MingwRustInfo]
        settings["mingw"] = {
            "files": [[file.path, file.path.removeprefix(file.owner.workspace_root + "/")] for file in mingw.files.to_list()],
            "triple": mingw.triple,
        }
        files.append(mingw.files)
    else:
        inputs += [cargo, toolchain.rustc]
        files.append(toolchain.all_files)
    ctx.actions.expand_template(
        template = ctx.file._template,
        output = script,
        substitutions = {"{settings}": repr(settings).replace("\": ", "\" => ")},
    )
    return [DefaultInfo(
        files = depset([script]),
        runfiles = ctx.runfiles(
            inputs,
            transitive_files = depset(transitive = files),
        ),
    )]

rust_gems = rule(
    implementation = _rust_gems_impl,
    doc = "Writes the Ruby file that `rb_bundle_install` preloads so that a gem with a Rust extension builds offline with the Rust toolchain of the build.",
    attrs = {
        "crates": attr.label_list(allow_files = [".crate"], doc = "Every crate the Cargo.lock files of the gems pin."),
        "_libclang": attr.label(default = ":libclang", allow_single_file = True, cfg = "exec"),
        "_mingw_rust": attr.label(default = ":mingw_rust", cfg = "exec"),
        "_template": attr.label(default = ":rust_gems_settings.rb.tpl", allow_single_file = True),
    },
    toolchains = [_CARGO, _RUSTC],
)
