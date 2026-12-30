"""Public JavaScript API."""

load("//cli/web_server:server.bzl", _javascript_web_server = "javascript_web_server")
load(
    "//javascript/private:defs.bzl",
    _javascript_bench = "javascript_bench",
    _javascript_binary = "javascript_binary",
    _javascript_fuzz_test = "javascript_fuzz_test",
    _javascript_library = "javascript_library",
    _javascript_manifest = "javascript_manifest",
    _javascript_test = "javascript_test",
    _javascript_wasm_bindgen_library = "javascript_wasm_bindgen_library",
)
load("//javascript/private:extension.bzl", _javascript_extension = "javascript_extension")
load(
    "//javascript/private:frameworks.bzl",
    _javascript_framework_types = "javascript_framework_types",
    _javascript_next_app = "javascript_next_app",
    _javascript_types_sources = "javascript_types_sources",
    _javascript_vite_build = "javascript_vite_build",
)
load(
    "//javascript/private:web.bzl",
    _javascript_web_app = "javascript_web_app",
    _javascript_web_bundle = "javascript_web_bundle",
)
load("//javascript/private/deno:defs.bzl", _deno_library = "deno_library", _deno_test = "deno_test")

javascript_library = _javascript_library
javascript_manifest = _javascript_manifest
javascript_wasm_bindgen_library = _javascript_wasm_bindgen_library
javascript_binary = _javascript_binary
javascript_test = _javascript_test
javascript_bench = _javascript_bench
javascript_fuzz_test = _javascript_fuzz_test
javascript_vite_build = _javascript_vite_build
javascript_web_app = _javascript_web_app
javascript_framework_types = _javascript_framework_types
javascript_next_app = _javascript_next_app
javascript_types_sources = _javascript_types_sources
javascript_web_bundle = _javascript_web_bundle
javascript_web_server = _javascript_web_server
javascript_extension = _javascript_extension
deno_library = _deno_library
deno_test = _deno_test
