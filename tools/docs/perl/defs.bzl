"""Perl API reference shards read from POD and package declarations by the pinned perl."""

load("@rules_perl//perl:defs.bzl", "PerlInfo")
load("//core:rlocation.bzl", "repo_relative_path")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "direct_srcs", "direct_srcs_aspect", "srcs_manifest_line")

visibility(["//..."])

_PERL_TOOLCHAIN = "@rules_perl//perl:exec_toolchain_type"

_PERL_EXTENSIONS = ["pm", "pl"]

PERL_POD_ATTRS = {
    "_perl_pod": attr.label(
        cfg = "exec",
        default = Label("//perl/private:pod"),
        providers = [PerlInfo],
    ),
}

def _repository_root(file):
    return file.owner.workspace_root

def perl_shard_action(ctx, own, package, stem, driver, extract_tool):
    """Runs the POD driver on the pinned perl and the extractor for one Perl library."""
    toolchain = ctx.toolchains[_PERL_TOOLCHAIN]
    if toolchain == None:
        return None
    runtime = toolchain.perl_runtime
    own = sorted(own, key = lambda f: f.path)
    if not own:
        fail("perl_doc_shard " + str(ctx.label) + ": lib lists no .pm or .pl srcs")
    manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    ctx.actions.write(manifest, "".join([srcs_manifest_line(f.path, repo_relative_path(f.short_path), not f.is_source) for f in own]))
    pod_json = ctx.actions.declare_file(stem + ".pod.json")
    args = ctx.actions.args()
    args.add_all(runtime.perlopt)
    pod = ctx.attr._perl_pod[PerlInfo].transitive_perl_sources
    args.add_all(pod, map_each = _repository_root, format_each = "-I%s", uniquify = True)
    args.add(driver)
    args.add("--own", manifest)
    args.add("--out", pod_json)
    ctx.actions.run(
        executable = runtime.interpreter,
        arguments = [args],
        inputs = depset(own + [manifest, driver], transitive = [pod]),
        tools = runtime.runtime,
        outputs = [pod_json],
        mnemonic = "DxDocsPod",
        toolchain = _PERL_TOOLCHAIN,
        progress_message = "Reading Perl API docs for %{label}",
        use_default_shell_env = False,
        env = {"LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "PERL5LIB": "", "PERL5OPT": "", "PERLLIB": ""},
    )
    shard = ctx.actions.declare_file(stem + ".ir.pb")
    extract = ctx.actions.args()
    extract.add("perl_extract")
    extract.add("--json", pod_json)
    extract.add("--package", package)
    extract.add("--out", shard)
    ctx.actions.run(
        executable = extract_tool,
        arguments = [extract],
        inputs = [pod_json],
        outputs = [shard],
        mnemonic = "DxDocsPerlExtract",
        toolchain = None,
        progress_message = "Extracting Perl API docs for %{label}",
    )
    return struct(shard = shard, pod_json = pod_json, manifest = manifest)

def _perl_doc_shard_impl(ctx):
    lib = ctx.attr.lib
    package = ctx.attr.package or lib.label.name
    action = perl_shard_action(ctx, direct_srcs(lib, _PERL_EXTENSIONS), package, ctx.label.name, ctx.file._driver, ctx.executable._extract)
    if action == None:
        fail("perl_doc_shard " + str(ctx.label) + ": no pinned perl for this execution platform")
    return [
        DefaultInfo(files = depset([action.shard])),
        OutputGroupInfo(
            pod_json = depset([action.pod_json]),
            srcs_manifest = depset([action.manifest]),
        ),
        DocsShardInfo(language = "perl", package = package, shard = action.shard),
    ]

docs_perl_shard = rule(
    doc = "Converts one Perl library's public API into a DocIr shard from its POD.",
    implementation = _perl_doc_shard_impl,
    attrs = {
        "lib": attr.label(
            mandatory = True,
            aspects = [direct_srcs_aspect],
            doc = "The documented perl_library; its direct .pm and .pl srcs are documented.",
        ),
        "package": attr.string(doc = "Package segment of the symbol ids; defaults to the name of lib."),
        "_driver": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/perl:pod_dump.pl"),
        ),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:perl_extract"),
            executable = True,
        ),
    } | PERL_POD_ATTRS,
    provides = [DocsShardInfo],
    toolchains = [config_common.toolchain_type(_PERL_TOOLCHAIN, mandatory = False)],
)

def perl_doc_shard(name, lib, package = "", **kwargs):
    """Declares the DocIr shard of one Perl library."""
    docs_perl_shard(
        name = name,
        lib = lib,
        package = package,
        **kwargs
    )
