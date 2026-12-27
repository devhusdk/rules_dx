"""Perl API reference shards read from POD and package declarations by the pinned perl."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest")

visibility(["//tools/docs/perl"])

_PERL_TOOLCHAIN = "@rules_perl//perl:exec_toolchain_type"

def perl_shard_action(ctx, own, package, stem, driver, extract_tool):
    """Runs the POD driver on the pinned perl and the extractor for one Perl library."""
    toolchain = ctx.toolchains[_PERL_TOOLCHAIN]
    if toolchain == None:
        return None
    runtime = toolchain.perl_runtime
    own = sorted(own, key = lambda f: f.path)
    manifest = srcs_manifest(ctx, stem, own)
    pod_json = ctx.actions.declare_file(stem + ".pod.json")
    args = ctx.actions.args()
    args.add_all(runtime.perlopt)
    args.add(driver)
    args.add("--own", manifest)
    args.add("--out", pod_json)
    ctx.actions.run(
        executable = runtime.interpreter,
        arguments = [args],
        inputs = own + [manifest, driver],
        tools = runtime.runtime,
        outputs = [pod_json],
        mnemonic = "DxDocsPod",
        toolchain = _PERL_TOOLCHAIN,
        progress_message = "Reading Perl API docs for %{label}",
        use_default_shell_env = False,
        env = {"LC_ALL": "C", "PERL5LIB": "", "PERL5OPT": "", "PERLLIB": ""},
    )
    shard = extract_shard_action(ctx, extract_tool, stem, "perl_extract", "Perl", [("--json", pod_json), ("--package", package)], [pod_json])
    return struct(groups = {"pod_json": depset([pod_json]), "srcs_manifest": depset([manifest])}, shard = shard)
