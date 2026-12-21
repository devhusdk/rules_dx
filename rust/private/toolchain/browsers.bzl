"""Declares the browsers and webdrivers the wasm-bindgen test toolchain runs."""

load("@rules_rust//extensions/wasm_bindgen/private/webdrivers:webdriver_repositories.bzl", "webdriver_repositories")

visibility("private")

_USED = ["chrome", "chromedriver", "firefox", "geckodriver", "safaridriver"]

def _wasm_bindgen_browsers_impl(module_ctx):
    return module_ctx.extension_metadata(
        root_module_direct_deps = [dep.repo for dep in webdriver_repositories() if dep.repo in _USED],
        root_module_direct_dev_deps = [],
        reproducible = True,
    )

wasm_bindgen_browsers = module_extension(
    implementation = _wasm_bindgen_browsers_impl,
    doc = "Declares the Chrome, Firefox and Safari browsers and webdrivers of the wasm-bindgen test toolchain.",
)
