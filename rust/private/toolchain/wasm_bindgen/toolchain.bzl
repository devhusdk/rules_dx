"""The toolchain that rust_wasm_bindgen_binary and the crate of a browser test use."""

load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

def _rust_wasm_bindgen_build_toolchain_impl(ctx):
    cli = ctx.executable.wasm_bindgen_cli
    make_variables = platform_common.TemplateVariableInfo({
        "WASM_BINDGEN_CLI": cli.path,
        "WASM_BINDGEN_CLI_RLOCATIONPATH": rlocation_path(ctx, cli),
    })
    return [
        platform_common.ToolchainInfo(
            bindgen = cli,
            make_variables = make_variables,
            wasm_bindgen_cli = cli,
            wasm_bindgen_test = ctx.attr.wasm_bindgen_test,
        ),
        make_variables,
    ]

rust_wasm_bindgen_build_toolchain = rule(
    implementation = _rust_wasm_bindgen_build_toolchain_impl,
    doc = "A wasm-bindgen toolchain without a browser: rust_wasm_bindgen_toolchain takes the test crate only together with a webdriver, which Bazel then fetches for every build.",
    attrs = {
        "wasm_bindgen_cli": attr.label(doc = "The wasm-bindgen program.", mandatory = True, executable = True, cfg = "exec"),
        "wasm_bindgen_test": attr.label(doc = "The wasm-bindgen-test crate.", mandatory = True),
    },
)
