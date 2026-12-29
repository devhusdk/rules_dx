"""The rule that gives the gems with a Rust extension the Rust toolchain of the build and their crates."""

visibility("public")

_CARGO = "@rules_rust//cargo:toolchain_type"

_RUSTC = "@rules_rust//rust:toolchain_type"

_MingwStdInfo = provider(doc = "The Rust standard library for the Windows GNU ABI of the Ruby there.", fields = ["files", "sysroot", "triple"])

def _mingw_platform_impl(_settings, attr):
    return {"//command_line_option:platforms": str(attr.platform)}

_mingw_platform = transition(
    implementation = _mingw_platform_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _mingw_rust_std_impl(ctx):
    toolchain = ctx.toolchains[_RUSTC]
    return [_MingwStdInfo(files = toolchain.all_files, sysroot = toolchain.sysroot, triple = toolchain.target_triple.str)]

mingw_rust_std = rule(
    implementation = _mingw_rust_std_impl,
    cfg = _mingw_platform,
    doc = "Takes the Rust standard library of a Windows platform with the ABI of the MinGW Ruby.",
    attrs = {"platform": attr.label(mandatory = True, doc = "The platform whose Rust toolchain has that standard library.")},
    toolchains = [_RUSTC],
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
    files = [toolchain.all_files]
    if _MingwStdInfo in ctx.attr._mingw_std:
        std = ctx.attr._mingw_std[_MingwStdInfo]
        settings["mingw"] = {"sysroot": std.sysroot, "triple": std.triple}
        files.append(std.files)
    ctx.actions.expand_template(
        template = ctx.file._template,
        output = script,
        substitutions = {"{settings}": repr(settings).replace("\": ", "\" => ")},
    )
    return [DefaultInfo(
        files = depset([script]),
        runfiles = ctx.runfiles(
            ctx.files.crates + [libclang, cargo, toolchain.rustc],
            transitive_files = depset(transitive = files),
        ),
    )]

rust_gems = rule(
    implementation = _rust_gems_impl,
    doc = "Writes the Ruby file that `rb_bundle_install` preloads so that a gem with a Rust extension builds offline with the Rust toolchain of the build.",
    attrs = {
        "crates": attr.label_list(allow_files = [".crate"], doc = "Every crate the Cargo.lock files of the gems pin."),
        "_libclang": attr.label(default = ":libclang", allow_single_file = True, cfg = "exec"),
        "_mingw_std": attr.label(default = ":mingw_rust_std"),
        "_template": attr.label(default = ":rust_gems_settings.rb.tpl", allow_single_file = True),
    },
    toolchains = [_CARGO, _RUSTC],
)
