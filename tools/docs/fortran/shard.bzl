"""Fortran API reference shards parsed by the pinned FORD on the hermetic Python toolchain."""

load("//core:rlocation.bzl", "repo_relative_path")
load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest_line")

visibility(["//tools/docs/fortran"])

FORTRAN_SOURCE_EXTENSIONS = ["f", "for", "f90", "f95", "f03", "f08", "F", "FOR", "fpp", "FPP", "F90", "F95", "F03", "F08"]

def fortran_shard_action(ctx, own, package, stem, driver_tool, extract_tool):
    """Runs FORD and the extractor for one Fortran library."""
    own = sorted(own, key = lambda f: f.path)
    links = []
    lines = []
    staged = {}
    for src in own:
        rel = repo_relative_path(src.short_path)
        if rel in staged:
            fail(str(ctx.label) + ": " + staged[rel].path + " and " + src.path + " both stage as " + rel)
        staged[rel] = src
        link = ctx.actions.declare_file(stem + ".fortran_root/" + rel)
        ctx.actions.symlink(output = link, target_file = src)
        links.append(link)
        lines.append(srcs_manifest_line(src.path, rel, not src.is_source))
    prefix = ctx.bin_dir.path + "/" + (ctx.label.package + "/" if ctx.label.package else "")
    root = prefix + stem + ".fortran_root"
    manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    ctx.actions.write(manifest, "".join(sorted(lines)))

    json = ctx.actions.declare_file(stem + ".ford.json")
    driver = ctx.actions.args()
    driver.add("--root", root)
    driver.add("--out", json)
    ctx.actions.run(
        executable = driver_tool,
        arguments = [driver],
        inputs = links,
        outputs = [json],
        mnemonic = "DxDocsFord",
        progress_message = "Reading Fortran API docs for %{label}",
        use_default_shell_env = False,
    )

    shard = extract_shard_action(ctx, extract_tool, stem, "fortran_extract", "Fortran", [("--json", json), ("--package", package)], [json])
    return struct(groups = {"ford_json": depset([json]), "srcs_manifest": depset([manifest])}, shard = shard)
