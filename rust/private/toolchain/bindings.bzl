"""Authoritative Rust toolchain bindings for quality adapters."""

RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"
CLIPPY_TOOLCHAIN_TYPE = "@rules_rust//rust/clippy:toolchain_type"
RUSTFMT_TOOLCHAIN_TYPE = "@rules_rust//rust/rustfmt:toolchain_type"

def rust_toolchain_tools(ctx):
    """Return the (clippy_driver, rustfmt) Files for the selected toolchains."""
    clippy = ctx.toolchains[CLIPPY_TOOLCHAIN_TYPE]
    rustfmt = ctx.toolchains[RUSTFMT_TOOLCHAIN_TYPE]
    return clippy.clippy_driver, rustfmt.rustfmt

def rust_toolchain_rustc(ctx):
    """Return the rustc File for the selected toolchain."""
    return ctx.toolchains[RUST_TOOLCHAIN_TYPE].rustc

def rust_toolchain_toolchains():
    """Toolchain types an adapter rule must declare for rust_toolchain_tools."""
    return [RUST_TOOLCHAIN_TYPE, CLIPPY_TOOLCHAIN_TYPE, RUSTFMT_TOOLCHAIN_TYPE]

def rust_toolchain_runtime_files(ctx):
    """Return the files the selected toolchains' rustc, clippy_driver and rustfmt load at run time."""
    rust = ctx.toolchains[RUST_TOOLCHAIN_TYPE]
    clippy = ctx.toolchains[CLIPPY_TOOLCHAIN_TYPE]
    rustfmt = ctx.toolchains[RUSTFMT_TOOLCHAIN_TYPE]
    return depset(transitive = [rust.rustc_lib, clippy.all_files, getattr(rustfmt, "rustc_lib", depset())]).to_list()
