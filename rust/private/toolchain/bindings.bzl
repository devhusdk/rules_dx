"""Authoritative Rust toolchain bindings for quality adapters."""

RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"
CLIPPY_TOOLCHAIN_TYPE = "@rules_rust//rust/clippy:toolchain_type"
RUSTFMT_TOOLCHAIN_TYPE = "@rules_rust//rust/rustfmt:toolchain_type"

def _resolved(ctx, toolchain_type):
    toolchain = ctx.toolchains[toolchain_type]
    if toolchain == None:
        fail("{}: no {} resolves for the target platform".format(ctx.label, toolchain_type))
    return toolchain

def rust_toolchain_tools(ctx):
    """Return the (clippy_driver, rustfmt) Files for the selected toolchains."""
    clippy = _resolved(ctx, CLIPPY_TOOLCHAIN_TYPE)
    rustfmt = _resolved(ctx, RUSTFMT_TOOLCHAIN_TYPE)
    return clippy.clippy_driver, rustfmt.rustfmt

def rust_toolchain_rustc(ctx):
    """Return the rustc File for the selected toolchain."""
    return _resolved(ctx, RUST_TOOLCHAIN_TYPE).rustc

def rust_toolchain_toolchains():
    """Toolchain types an adapter rule must declare for rust_toolchain_tools."""
    return [RUST_TOOLCHAIN_TYPE, CLIPPY_TOOLCHAIN_TYPE, RUSTFMT_TOOLCHAIN_TYPE]

def rust_toolchain_runtime_files(ctx):
    """Return the files the selected toolchains' rustc, clippy_driver and rustfmt load at run time."""
    rust = _resolved(ctx, RUST_TOOLCHAIN_TYPE)
    clippy = _resolved(ctx, CLIPPY_TOOLCHAIN_TYPE)
    rustfmt = _resolved(ctx, RUSTFMT_TOOLCHAIN_TYPE)
    return depset(transitive = [rust.rustc_lib, clippy.all_files, getattr(rustfmt, "rustc_lib", depset())]).to_list()
