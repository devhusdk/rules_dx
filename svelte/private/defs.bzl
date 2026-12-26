"""Svelte component libraries and app builds."""

load("@aspect_rules_js//js:defs.bzl", _js_library = "js_library")
load("//javascript/private:frameworks.bzl", "dx_framework_build", "dx_framework_forward_rule", "dx_framework_jest_config_rule", "dx_framework_library", "dx_framework_test")

visibility(["//..."])

_jest_config = dx_framework_jest_config_rule(
    "svelte",
    Label("//svelte/private:jest_transform"),
    "Provides the Svelte jest config.",
)

_svelte_library_forward = dx_framework_forward_rule("svelte", ".svelte")

def svelte_library(name, srcs, visibility = None, **kwargs):
    """Minimal wrapper over js_library for Svelte components."""
    dx_framework_library(name, "svelte", srcs, _js_library, _svelte_library_forward, visibility = visibility, **kwargs)

def svelte_build(name, srcs, config, node_modules, package_json = None, public = None, ssr_entry = None, deps = None, visibility = None, **kwargs):
    """Builds one Vite Svelte app into a bundled web app tree and an optional SSR tree."""
    dx_framework_build(name, "svelte_build", "Svelte", ["vite", "@sveltejs/vite-plugin-svelte", "svelte"], srcs, config, node_modules, package_json = package_json, public = public, ssr_entry = ssr_entry, deps = deps, visibility = visibility, **kwargs)

def svelte_test(name, *, srcs, node_modules, data = None, **kwargs):
    """Runs jest over Svelte components, compiled by the linked svelte. Coverage maps back to the .svelte sources."""
    dx_framework_test(name, "svelte_test", srcs, _jest_config, ["svelte"], node_modules, data = data, **kwargs)
