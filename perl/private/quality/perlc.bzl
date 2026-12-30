"""Compiles the Perl sources of a target with `perl -c` and records the output."""

load("@rules_perl//perl:defs.bzl", "PerlInfo")
load("//core:resources.bzl", "dx_medium_resources")
load("//core/quality:sources.bzl", "forwarded_upstream", "language_helper_admits")
load("//perl/private:program_check.bzl", "EXEC_PERL", "PERL", "exec_runtime", "include_dir")
load("//perl/private:source_specs.bzl", "PERL_SOURCE_EXTS")

visibility(["//perl/private/quality"])

PerlcInfo = provider(
    doc = "perl -c output from compiling the sources of one Perl target.",
    fields = {
        "logs": "list of File: perl -c output per Perl target.",
        "names": "list of string: the target name per entry.",
        "statuses": "list of File: whether a source of the entry did not compile.",
    },
)

_KINDS = ["perl_binary", "perl_library", "perl_test"]

def _sources(ctx):
    """Returns the workspace files that are compiled: the srcs that have a Perl extension and the main script."""
    files = [f for f in ctx.rule.files.srcs if "." + f.extension in PERL_SOURCE_EXTS]
    if ctx.rule.kind != "perl_library":
        files += ctx.rule.files.main or ctx.rule.files.srcs[:1]
    return {f.path: f for f in files if f.is_source and f.owner.repo_name == ""}.values()

def _perlc_impl(target, ctx):
    if ctx.rule.kind not in _KINDS:
        upstream = forwarded_upstream(ctx.rule.attr, PerlcInfo)
        return [upstream[PerlcInfo]] if upstream else []
    runtime = exec_runtime(ctx)
    sources = _sources(ctx)
    if not runtime or not sources:
        return []

    deps = [dep for dep in ctx.rule.attr.deps if PerlInfo in dep]
    if PerlInfo in target:
        includes = target[PerlInfo].includes.to_list()
    else:
        includes = [ctx.workspace_name] + depset(transitive = [dep[PerlInfo].includes for dep in deps]).to_list()
    inputs = depset(
        ctx.rule.files.srcs + sources + ctx.rule.files.data,
        transitive = [dep[PerlInfo].transitive_perl_sources for dep in deps] + [dep[DefaultInfo].default_runfiles.files for dep in deps],
    )

    name = target.label.name
    log = ctx.actions.declare_file("dx_perlc/%s/%s.log" % (name, name))
    status = ctx.actions.declare_file("dx_perlc/%s/%s.exit" % (name, name))
    params = ctx.actions.args()
    params.set_param_file_format("multiline")
    params.use_param_file("%s", use_always = True)
    params.add("--log", log)
    params.add("--status", status)
    params.add_all(runtime.perlopt + getattr(ctx.rule.attr, "perlopt", []), before_each = "--option")
    params.add_all({include_dir(ctx, include, generated): True for include in includes for generated in [False, True]}.keys(), before_each = "--include")
    params.add_all(inputs, map_each = _workspace_input, before_each = "--input")
    params.add_all(sources, before_each = "--source")
    args = ctx.actions.args()
    args.add(ctx.file._driver)
    ctx.actions.run(
        mnemonic = "PerlCompileCheck",
        progress_message = "perl -c %{label}",
        executable = runtime.interpreter,
        arguments = [args, params],
        inputs = inputs,
        tools = depset([ctx.file._driver], transitive = [runtime.runtime]),
        outputs = [log, status],
        execution_requirements = {"block-network": "1"},
        resource_set = dx_medium_resources,
        toolchain = EXEC_PERL,
    )
    return [PerlcInfo(logs = [log], names = [name], statuses = [status])]

def _workspace_input(f):
    return None if f.owner.repo_name else f.path

perlc_aspect = aspect(
    implementation = _perlc_impl,
    doc = "Compiles the Perl sources of a target with `perl -c` and records the output.",
    attr_aspects = ["upstream"],
    propagation_predicate = language_helper_admits("perl"),
    attrs = {
        "_driver": attr.label(default = Label("//perl/private/quality:perlc.pl"), allow_single_file = True),
    },
    toolchains = [
        config_common.toolchain_type(PERL, mandatory = False),
        config_common.toolchain_type(EXEC_PERL, mandatory = False),
    ],
)
