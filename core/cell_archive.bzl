"""The repository rule that downloads one cell of a dx_pins.pin tool."""

load(":fetch.bzl", "fetch_pin", "gem_extract")
load(":ghcr.bzl", "ghcr_headers")

visibility("//...")

def cell_repo(name, cell):
    """Returns the name of the repository holding one cell of a pin."""
    return name + "__" + cell

def cell_fetch(rctx, tool, pin, build):
    """Downloads one cell's archive and its overlays into the repository and writes its files and BUILD file."""
    build = build or rctx.read(rctx.attr.build_file)
    binary = pin["binary"]
    if "stub" in pin:
        rctx.file(binary, pin["stub"], executable = True)
    elif pin.get("type") == "gem":
        gem_extract(
            rctx,
            url = pin["urls"],
            sha256 = pin["sha256"],
            canonical_id = "dx-gem:" + pin["urls"][0],
            output = ".",
            required = [binary],
        )
    else:
        archive_type = pin.get("type", "")
        strip_prefix = pin.get("strip_prefix", "")
        if not pin.get("ghcr_scope") or not fetch_pin(rctx, pin, type = archive_type, strip_prefix = strip_prefix, allow_fail = True).success:
            headers = ghcr_headers(rctx, pin["ghcr_scope"]) if pin.get("ghcr_scope") else {}
            fetch_pin(rctx, pin, type = archive_type, strip_prefix = strip_prefix, headers = headers)
        for overlay in pin.get("overlays", []):
            fetch_pin(rctx, overlay, type = overlay.get("type", ""), strip_prefix = overlay.get("strip_prefix", ""))
        for path, content in pin.get("files", {}).items():
            rctx.file(path, content, executable = False)
        dropped = pin.get("dropped", [])
        missing = [path for path in [binary] + dropped if not rctx.path(path).exists]
        if missing:
            fail("{} archive {} has no {}".format(tool, pin["urls"][0], ", ".join(missing)))
        for path in dropped:
            rctx.delete(path)
        if pin.get("executable"):
            rctx.file(binary, rctx.read(binary), executable = True)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", build.replace("{binary}", binary))
    return rctx.repo_metadata(reproducible = True)

def _cell_archive_impl(rctx):
    return cell_fetch(rctx, rctx.attr.tool, json.decode(rctx.attr.pin), rctx.attr.build)

cell_archive_rule = repository_rule(
    implementation = _cell_archive_impl,
    doc = "Downloads the pinned archive of one cell and writes its BUILD file.",
    attrs = {
        "build": attr.string(doc = "BUILD file content; {binary} is replaced by the cell's binary path. Set this or build_file."),
        "build_file": attr.label(allow_single_file = True, doc = "BUILD file read by the repository rule, so the extension records no file; {binary} is replaced by the cell's binary path."),
        "pin": attr.string(mandatory = True, doc = "JSON object of the cell's urls, sha256, binary and optional strip_prefix, type, ghcr_scope, overlays, archives extracted over it, files, the content of each path written after them, and dropped, the paths deleted last."),
        "tool": attr.string(mandatory = True, doc = "Tool name used in failure messages."),
    },
)
