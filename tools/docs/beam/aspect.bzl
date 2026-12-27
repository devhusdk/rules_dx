"""Elixir and Erlang documentation shard aspect."""

load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE")
load("//erlang/private:providers.bzl", "ErlangAppInfo")
load("//tools/docs/beam:shard.bzl", "ELIXIR_DUMP_TOOL", "ELIXIR_TOOLCHAIN", "ESCRIPT_TOOL", "OTP_TOOLCHAIN")
load("//tools/docs/elixir:defs.bzl", "elixir_shard_action")
load("//tools/docs/erlang:defs.bzl", "erlang_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")

visibility(["//core/quality/testdata", "//elixir/private", "//erlang/private"])

BEAM_DOCS_ATTRS = DOCS_ATTRS

def _real_beam_docs_aspect_impl(target, ctx):
    if ErlangAppInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.label.name.endswith("_upstream") or ctx.toolchains[OTP_TOOLCHAIN] == None:
        return []
    package = docs_option(ctx, "package", target[ErlangAppInfo].app_name)
    stem = "_dx_docs/" + ctx.label.name
    action = erlang_shard_action(ctx, target, package, stem + "_erlang", ctx.attr._escript[DefaultInfo].files_to_run, ctx.file._erlang_driver, ctx.executable._beam_extract)
    if action:
        return docs_shard_groups(ctx, action.shard, package = package)
    if ctx.toolchains[ELIXIR_TOOLCHAIN] == None:
        return []
    action = elixir_shard_action(ctx, target, package, stem + "_elixir", ctx.attr._elixir_dump[DefaultInfo].files_to_run, ctx.executable._beam_extract)
    return docs_shard_groups(ctx, action.shard, package = package) if action else []

real_beam_docs_aspect = aspect(
    implementation = _real_beam_docs_aspect_impl,
    doc = "Puts the Elixir or Erlang docs shard of an app in dx_results and dx_docs_shards.",
    required_providers = [ErlangAppInfo],
    attrs = {
        "_beam_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:beam_extract"),
            executable = True,
        ),
        "_elixir_dump": attr.label(
            cfg = "exec",
            default = ELIXIR_DUMP_TOOL,
            executable = True,
        ),
        "_erlang_driver": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/erlang:edoc_dump.escript"),
        ),
        "_escript": attr.label(
            cfg = "exec",
            default = ESCRIPT_TOOL,
            executable = True,
        ),
    },
    toolchains = [
        COREUTILS_TOOLCHAIN_TYPE,
        config_common.toolchain_type(ELIXIR_TOOLCHAIN, mandatory = False),
        config_common.toolchain_type(OTP_TOOLCHAIN, mandatory = False),
    ],
)

beam_library_docs = docs_rule(real_beam_docs_aspect)
