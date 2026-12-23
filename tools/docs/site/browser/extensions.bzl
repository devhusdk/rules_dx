"""Module extension for tools/docs/site/browser."""

load("@apple_support//tools/http_dmg:http_dmg.bzl", "http_dmg")
load("//core:pinned_archive.bzl", "pinned_archive")
load("//core:repo.bzl", "hub_repo")
load(":repos.bzl", "artifact_errors", "hub_build", "repository_name", "tool_build")

visibility("private")

_HUB_NAME = "dx_firefox"

def _firefox_impl(module_ctx):
    if len(module_ctx.modules) == 0:
        fail("firefox: the extension is only reachable from a module graph")
    pins = json.decode(module_ctx.read(Label(":pins.json")))
    errors = artifact_errors(pins)
    if len(errors) > 0:
        fail("firefox: " + "; ".join(errors))
    for platform in sorted(pins["cells"].keys()):
        cell = pins["cells"][platform]
        if cell["type"] == "dmg":
            http_dmg(
                name = repository_name(platform),
                add_prefix = "extracted",
                build_file_content = tool_build(cell["binary"]),
                canonical_id = "dx-firefox-archive:" + cell["urls"][0],
                sha256 = cell["sha256"],
                urls = cell["urls"],
            )
            continue
        pinned_archive(
            name = repository_name(platform),
            extract_to = "extracted",
            files = {"BUILD.bazel": tool_build(cell["binary"])},
            required = ["extracted/" + cell["binary"]],
            sha256 = cell["sha256"],
            type = cell["type"],
            urls = cell["urls"],
        )
    hub_repo(name = _HUB_NAME, files = {"BUILD.bazel": hub_build(pins)})
    return module_ctx.extension_metadata(reproducible = True)

firefox = module_extension(
    implementation = _firefox_impl,
)
