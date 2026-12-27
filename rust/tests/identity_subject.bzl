"""Analysis subject proving rustfmt/Clippy/rustc bind to the toolchain."""

load("//core/testing:providers.bzl", "DxSubjectInfo")
load("//rust/private/toolchain:bindings.bzl", "RUST_TOOLCHAIN_FILES", "rust_toolchain_file", "rust_toolchain_toolchains")

visibility("private")

def _configuration_free(ctx, path):
    prefix = ctx.bin_dir.path + "/"
    return path[len(prefix):] if path.startswith(prefix) else path

def _toolchain_identity_subject_impl(ctx):
    clippy_driver, rustc, rustfmt = [rust_toolchain_file(ctx, tool) for tool in RUST_TOOLCHAIN_FILES]
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "clippy.owner": str(clippy_driver.owner),
            "clippy.path": _configuration_free(ctx, clippy_driver.path),
            "rustc.owner": str(rustc.owner),
            "rustc.path": _configuration_free(ctx, rustc.path),
            "rustfmt.owner": str(rustfmt.owner),
            "rustfmt.path": _configuration_free(ctx, rustfmt.path),
        }),
    ]

toolchain_identity_subject = rule(
    implementation = _toolchain_identity_subject_impl,
    doc = "Analysis subject reporting the Rust toolchain tools.",
    toolchains = rust_toolchain_toolchains(RUST_TOOLCHAIN_FILES),
)
