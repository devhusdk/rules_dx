"""Go API reference shards built with go/doc from the pinned Go SDK."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest")

visibility("private")

def go_shard_action(ctx, info, importpath, stem, driver_tool, extract_tool, goos, goarch, tags):
    """Runs the go/doc driver and the extractor for one Go library."""
    srcs = [src for src in info.srcs if src.extension == "go"]
    manifest = srcs_manifest(ctx, stem, srcs)
    json = ctx.actions.declare_file(stem + ".godoc.json")
    driver = ctx.actions.args()
    driver.add("--importpath", importpath)
    driver.add("--goos", goos)
    driver.add("--goarch", goarch)
    driver.add("--tags", ",".join(tags))
    driver.add("--srcs-file", manifest)
    driver.add("--out", json)
    ctx.actions.run(
        executable = driver_tool,
        arguments = [driver],
        inputs = [manifest] + srcs,
        outputs = [json],
        mnemonic = "DxDocsGoDriver",
        progress_message = "Reading Go API docs for %{label}",
    )
    shard = extract_shard_action(ctx, extract_tool, stem, "go_extract", "Go", [("--json", json)], [json])
    return struct(json = json, manifest = manifest, shard = shard)
