"""Ruby API reference shards parsed by the pinned YARD on the registered Ruby toolchain."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action", "scratch_path", "srcs_manifest", "srcs_manifest_row")

visibility(["//tools/docs/ruby"])

_RUBY_TOOLCHAIN = "@rules_ruby//ruby:toolchain_type"

RubyDocShardInfo = provider(
    doc = "The package and own files of one documented Ruby library, for the libraries that name it in docs_deps.",
    fields = {
        "files": "List[File]: the .rb files the shard documents.",
        "package": "Package segment of the shard's symbol ids.",
    },
)

def _rb_row(file):
    return srcs_manifest_row(file) if file.extension == "rb" else None

def ruby_shard_action(ctx, own, transitive_srcs, dep_infos, package, stem, yard_files, yard_rb, driver, extract_tool):
    """Runs YARD and the extractor for one Ruby library."""
    own = sorted(own, key = lambda f: f.path)
    own_paths = {f.path: True for f in own}
    dep_files = []
    dep_lines = []
    for info in dep_infos:
        if info.package == package:
            fail(str(ctx.label) + ": a library in docs_deps uses the same docs_package '" + package + "'")
        for f in info.files:
            if f.path in own_paths:
                continue
            dep_files.append(f)
            dep_lines.append(info.package + "\t" + f.path + "\n")

    own_manifest = srcs_manifest(ctx, stem, own)
    context_manifest = ctx.actions.declare_file(stem + ".context.tsv")
    context = ctx.actions.args()
    context.set_param_file_format("multiline")
    context.add_all(transitive_srcs, map_each = _rb_row, uniquify = True)
    context.add_all(dep_files, map_each = _rb_row)
    ctx.actions.write(context_manifest, context)
    deps_manifest = ctx.actions.declare_file(stem + ".deps.tsv")
    ctx.actions.write(deps_manifest, "".join(sorted(dep_lines)))

    toolchain = ctx.toolchains[_RUBY_TOOLCHAIN]
    yard_json = ctx.actions.declare_file(stem + ".yard.json")
    args = ctx.actions.args()
    args.add("--disable-gems")
    args.add("-I", yard_rb.dirname)
    args.add(driver)
    args.add("--own", own_manifest)
    args.add("--srcs", context_manifest)
    args.add("--deps", deps_manifest)
    args.add("--scratch", scratch_path(yard_json, stem, ".yard_home"))
    args.add("--out", yard_json)
    env = dict(toolchain.env)
    env.update({
        "GEM_HOME": "",
        "GEM_PATH": "",
        "LANG": "C.UTF-8",
        "LC_ALL": "C.UTF-8",
        "RUBYLIB": "",
        "RUBYOPT": "",
    })
    ctx.actions.run(
        executable = toolchain.ruby,
        arguments = [args],
        inputs = depset(
            own + dep_files + [own_manifest, context_manifest, deps_manifest, driver],
            transitive = [transitive_srcs, yard_files],
        ),
        tools = toolchain.files,
        outputs = [yard_json],
        mnemonic = "DxDocsYard",
        toolchain = _RUBY_TOOLCHAIN,
        progress_message = "Reading Ruby API docs for %{label}",
        use_default_shell_env = False,
        env = env,
    )

    shard = extract_shard_action(ctx, extract_tool, stem, "ruby_extract", "Ruby", [("--json", yard_json), ("--package", package)], [yard_json])
    return struct(groups = {"srcs_manifest": depset([own_manifest]), "yard_json": depset([yard_json])}, own = own, shard = shard)

def _ruby_doc_runtime_impl(ctx):
    toolchain = ctx.toolchains[_RUBY_TOOLCHAIN]
    return [DefaultInfo(
        files = depset([toolchain.ruby]),
        runfiles = ctx.runfiles(files = [toolchain.ruby] + list(toolchain.files)),
    )]

ruby_doc_runtime = rule(
    doc = "Exposes the Ruby interpreter the docs aspect runs YARD with, plus its files, as test data.",
    implementation = _ruby_doc_runtime_impl,
    toolchains = [_RUBY_TOOLCHAIN],
)
