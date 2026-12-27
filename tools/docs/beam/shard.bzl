"""Shared actions of the Elixir and Erlang API doc shards: the pinned runtime reads the docs, beam_extract writes DocIr."""

load("//core/coreutils:defs.bzl", "coreutils")
load("//erlang/private:providers.bzl", "ErlangAppInfo")
load("//tools/docs/ir:shard.bzl", "extract_shard_action", "scratch_path", "srcs_manifest")

visibility(["//tools/docs/beam"])

OTP_TOOLCHAIN = Label("//erlang:exec_toolchain_type")
ELIXIR_TOOLCHAIN = Label("//elixir:toolchain_type")

ESCRIPT_TOOL = Label("//erlang/private/tools:escript_bin")
ELIXIR_DUMP_TOOL = Label("//tools/docs/elixir:elixir_dump")

def _beam_sources(app, extensions):
    files = [f for f in app[ErlangAppInfo].srcs if f.extension in extensions and f.owner != None and f.owner.repo_name == ""]
    return sorted(files, key = lambda f: f.path)

def _beam_dirs(app):
    files = []
    for dep in app[ErlangAppInfo].deps:
        files.extend(dep[ErlangAppInfo].beam)
    return files

def _beam_shard_action(ctx, language, srcs, dep_beams, package, stem, runner, extract_tool, driver = None):
    manifest = srcs_manifest(ctx, stem, srcs)
    json = ctx.actions.declare_file(stem + ".dump.json")
    applets = coreutils(ctx)
    args = ctx.actions.args()
    inputs = srcs + dep_beams + [manifest]
    if language == "elixir":
        for f in dep_beams:
            args.add("--pa", f.path if f.is_directory else f.dirname)
        args.add("--srcs", manifest)
        args.add("--scratch", scratch_path(json, stem, ".beam_scratch"))
        args.add("--out", json)
    else:
        inputs.append(driver)
        args.add(driver)
        args.add(manifest)
        args.add(json)
    ctx.actions.run(
        executable = runner,
        arguments = [args],
        inputs = depset(inputs, transitive = [applets.files]),
        outputs = [json],
        env = {"LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "PATH": applets.path},
        mnemonic = "DxDocs" + language.capitalize(),
        progress_message = "Reading " + language.capitalize() + " API docs for %{label}",
        use_default_shell_env = False,
        toolchain = None,
    )
    shard = extract_shard_action(ctx, extract_tool, stem, "beam_extract", language.capitalize(), [("--json", json), ("--package", package)], [json])
    return struct(groups = {"dump_json": depset([json]), "srcs_manifest": depset([manifest])}, shard = shard)

def elixir_shard_action(ctx, app, package, stem, runner, extract_tool):
    """Runs Code.fetch_docs on the pinned Elixir and the extractor for one Elixir app, or returns None without .ex sources."""
    srcs = _beam_sources(app, ["ex"])
    if not srcs:
        return None
    return _beam_shard_action(ctx, "elixir", srcs, _beam_dirs(app), package, stem, runner, extract_tool)

def erlang_shard_action(ctx, app, package, stem, runner, driver, extract_tool):
    """Runs edoc from the pinned OTP and the extractor for one Erlang app, or returns None without .erl sources."""
    srcs = _beam_sources(app, ["erl"])
    if not srcs:
        return None
    return _beam_shard_action(ctx, "erlang", srcs, [], package, stem, runner, extract_tool, driver = driver)
