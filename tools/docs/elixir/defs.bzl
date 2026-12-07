"""Elixir API reference shards read by the pinned Code.fetch_docs on the pinned Elixir on the registered Elixir and OTP toolchain."""

load("@rules_erlang//:erlang_app_info.bzl", "ErlangAppInfo")
load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE")
load("//tools/docs/beam:shard.bzl", "ELIXIR_DUMP_TOOL", "beam_dirs", "beam_shard_action", "beam_sources")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo")

visibility(["//..."])

def elixir_shard_action(ctx, app, package, stem, runner, extract_tool):
    """Runs Code.fetch_docs on the pinned Elixir and the extractor for one Elixir app."""
    srcs = beam_sources(app, ["ex"])
    if not srcs:
        return None
    return beam_shard_action(ctx, "elixir", srcs, beam_dirs(app), package, stem, runner, extract_tool)

def _impl(ctx):
    app = ctx.attr.app
    package = ctx.attr.package or app[ErlangAppInfo].app_name
    action = elixir_shard_action(ctx, app, package, ctx.label.name, ctx.attr._runner[DefaultInfo].files_to_run, ctx.executable._extract)
    if not action:
        fail("elixir_doc_shard " + str(ctx.label) + ": app lists no .ex srcs")
    return [
        DefaultInfo(files = depset([action.shard])),
        OutputGroupInfo(srcs_manifest = depset([action.manifest]), dump_json = depset([action.json]), scratch = depset([action.scratch])),
        DocsShardInfo(language = "elixir", package = package, shard = action.shard),
    ]

docs_elixir_shard = rule(
    doc = "Converts one Elixir app's public API into a DocIr shard with Code.fetch_docs on the pinned Elixir.",
    implementation = _impl,
    attrs = {
        "app": attr.label(mandatory = True, providers = [ErlangAppInfo], doc = "The documented elixir_app; its .ex srcs are documented."),
        "package": attr.string(doc = "Package segment of the symbol ids; defaults to the app name."),
        "_runner": attr.label(cfg = "exec", default = ELIXIR_DUMP_TOOL, executable = True),
        "_extract": attr.label(cfg = "exec", default = Label("@dx_prebuilt//dx:beam_extract"), executable = True),
    },
    provides = [DocsShardInfo],
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
)

def elixir_doc_shard(name, app, package = "", **kwargs):
    """Declares the DocIr shard of one Elixir app."""
    docs_elixir_shard(name = name, app = app, package = package, **kwargs)
