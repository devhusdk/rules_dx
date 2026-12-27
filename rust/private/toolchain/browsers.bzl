"""Declares the browsers and webdrivers the wasm-bindgen test toolchain runs."""

load("@apple_support//tools/http_dmg:http_dmg.bzl", "http_dmg")
load("@rules_rust//extensions/wasm_bindgen/private/webdrivers:webdriver_repositories.bzl", "webdriver_repositories")
load("//core:pinned_archive.bzl", "pinned_archive")
load("//core:repo.bzl", "hub_repo")
load(":browser_pins.bzl", "BROWSER_TOOLS", "artifact_errors", "hub_build", "hub_name", "repository_name", "tool_build")
load(":installer_files.bzl", "installer_files")

visibility("private")

_USED = ["chrome", "chromedriver", "safaridriver"]

def _pinned_tool(tool, pins):
    errors = artifact_errors(tool, pins)
    if len(errors) > 0:
        fail("wasm_bindgen_browsers: " + "; ".join(errors))
    for platform in sorted(pins["cells"].keys()):
        cell = pins["cells"][platform]
        if cell["type"] == "dmg":
            http_dmg(
                name = repository_name(tool, platform),
                add_prefix = "extracted",
                build_file_content = tool_build(cell["binary"]),
                canonical_id = "dx-{}-archive:{}".format(tool, cell["urls"][0]),
                sha256 = cell["sha256"],
                urls = cell["urls"],
            )
            continue
        if cell["type"] == "exe":
            installer_files(
                name = repository_name(tool, platform),
                build_file_content = tool_build(cell["binary"]),
                binary = cell["binary"],
                sha256 = cell["sha256"],
                urls = cell["urls"],
            )
            continue
        pinned_archive(
            name = repository_name(tool, platform),
            extract_to = "extracted",
            files = {"BUILD.bazel": tool_build(cell["binary"])},
            required = ["extracted/" + cell["binary"]],
            sha256 = cell["sha256"],
            type = cell["type"],
            urls = cell["urls"],
        )
    hub_repo(name = hub_name(tool), files = {"BUILD.bazel": hub_build(tool, pins)})

def _wasm_bindgen_browsers_impl(module_ctx):
    pins = json.decode(module_ctx.read(Label("//rust:pins.json")))
    for tool in BROWSER_TOOLS:
        _pinned_tool(tool, pins[tool])
    return module_ctx.extension_metadata(
        root_module_direct_deps = [dep.repo for dep in webdriver_repositories() if dep.repo in _USED] + [hub_name(tool) for tool in BROWSER_TOOLS],
        root_module_direct_dev_deps = [],
        reproducible = True,
    )

wasm_bindgen_browsers = module_extension(
    implementation = _wasm_bindgen_browsers_impl,
    doc = "Declares the pinned Firefox and geckodriver, and the Chrome and Safari of rules_rust, for the wasm-bindgen test toolchain.",
)
