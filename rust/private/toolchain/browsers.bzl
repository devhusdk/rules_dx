"""Declares the browsers and webdrivers the wasm-bindgen test toolchain runs."""

load("@apple_support//tools/http_dmg:http_dmg.bzl", "http_dmg")
load("@rules_rust//extensions/wasm_bindgen/private/webdrivers:webdriver_repositories.bzl", "webdriver_repositories")
load("//core:fetch.bzl", "fetch_pinned")
load("//core:pinned_archive.bzl", "pinned_archive")
load("//core:repo.bzl", "hub_repo")
load("//core:seven_zip.bzl", "seven_zip_extract", "seven_zip_extractors", "seven_zip_fetch")
load("//core/pins:dx_seven_zip.bzl", _SEVEN_ZIP = "DATA")
load(":browser_pins.bzl", "BROWSER_TOOLS", "artifact_errors", "hub_build", "hub_name", "repository_name", "tool_build")

visibility("private")

_USED = ["chrome", "chromedriver", "safaridriver"]

_INSTALLER = "installer.exe"

_SEVEN_ZIP_DIR = "seven_zip"

def _installer_files_impl(rctx):
    fetch_pinned(rctx, urls = rctx.attr.urls, sha256 = rctx.attr.sha256, download_as = _INSTALLER)
    extractor = seven_zip_fetch(rctx, seven_zip_extractors(_SEVEN_ZIP["cells"]), _SEVEN_ZIP_DIR)
    seven_zip_extract(rctx, extractor, _INSTALLER, "extracted")
    if not rctx.path("extracted/" + rctx.attr.binary).exists:
        fail("{} holds no {}".format(rctx.attr.urls[0], rctx.attr.binary))
    rctx.delete(_INSTALLER)
    rctx.delete(_SEVEN_ZIP_DIR)
    rctx.file("BUILD.bazel", tool_build(rctx.attr.binary), executable = False)
    return rctx.repo_metadata(reproducible = True)

_installer_files = repository_rule(
    implementation = _installer_files_impl,
    doc = "Unpacks one pinned Windows installer that is a self-extracting 7-Zip archive, without running it.",
    attrs = {
        "binary": attr.string(mandatory = True, doc = "The browser's path inside the installer."),
        "sha256": attr.string(mandatory = True),
        "urls": attr.string_list(mandatory = True),
    },
)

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
            _installer_files(
                name = repository_name(tool, platform),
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
