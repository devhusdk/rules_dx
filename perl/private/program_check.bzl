"""The build check that a Perl program does not need C code of a CPAN distribution that was not compiled."""

load("@rules_perl//perl:defs.bzl", "PerlInfo")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:wrapper.bzl", "dx_run_environment", "dx_upstream_tags")

visibility(["//perl/private/..."])

PERL = Label("//perl:toolchain_type")
EXEC_PERL = Label("//perl:exec_toolchain_type")

def exec_runtime(ctx):
    """Returns the Perl of the target platform if a build action can run it, since whether a module loads depends on the Perl."""
    target = ctx.toolchains[PERL]
    runner = ctx.toolchains[EXEC_PERL]
    if not target or not runner or target.perl_runtime.interpreter != runner.perl_runtime.interpreter:
        return None
    return runner.perl_runtime

def include_dir(ctx, include, generated):
    """Returns the folder of a runfiles include path in the execroot."""
    workspace, _, path = include.partition("/")
    folder = "/".join([part for part in ["" if workspace == ctx.workspace_name else "external/" + workspace, path] if part])
    return "/".join([part for part in [ctx.bin_dir.path if generated else "", folder] if part]) or "."

def _program_check_impl(ctx):
    runtime = exec_runtime(ctx)
    if not runtime or ctx.attr.env_inherit:
        return []
    libraries = [dep[PerlInfo] for dep in ctx.attr.deps]
    sources = depset(transitive = [library.transitive_perl_sources for library in libraries])
    xs = {src.owner.package.split("/")[-1]: None for src in sources.to_list() if src.extension == "xs"}
    if not xs:
        return []
    includes = depset(transitive = [library.includes for library in libraries]).to_list()
    report = ctx.actions.declare_file(ctx.label.name + ".ok")
    params = ctx.actions.args()
    params.set_param_file_format("multiline")
    params.use_param_file("%s", use_always = True)
    params.add("--target", str(ctx.label.same_package_label(ctx.attr.program)).removeprefix("@@"))
    params.add("--main", ctx.file.main)
    params.add_all(runtime.perlopt + ctx.attr.perlopt, before_each = "--option")
    params.add_all([include_dir(ctx, include, generated) for include in includes for generated in [False, True]], before_each = "--include")
    params.add_all(xs.keys(), before_each = "--xs")
    args = ctx.actions.args()
    args.add_all([ctx.file._check, report])
    ctx.actions.run(
        mnemonic = "PerlXsCheck",
        executable = runtime.interpreter,
        arguments = [args, params],
        env = dx_run_environment(ctx, None).environment,
        inputs = depset([ctx.file.main], transitive = [sources, depset(ctx.files.srcs)]),
        tools = depset([ctx.file._check], transitive = [runtime.runtime]),
        outputs = [report],
        execution_requirements = {"block-network": "1"},
        progress_message = "Compiling Perl program " + ctx.attr.program,
        toolchain = EXEC_PERL,
    )
    return [OutputGroupInfo(_validation = depset([report]))]

_program_check = rule(
    implementation = _program_check_impl,
    doc = "Compiles a program with its own env when a dependency has C code. The env a user passes on is not known here, so env_inherit turns it off.",
    attrs = {
        "data": attr.label_list(allow_files = True, doc = "The files env can name."),
        "deps": attr.label_list(providers = [PerlInfo], doc = "The Perl libraries of the program."),
        "env": attr.string_dict(doc = "The environment of the program."),
        "env_inherit": attr.string_list(doc = "The variables the program takes from its caller."),
        "main": attr.label(allow_single_file = True, mandatory = True, doc = "The program."),
        "perlopt": attr.string_list(doc = "Arguments of the Perl interpreter."),
        "program": attr.string(mandatory = True, doc = "The name of the target that runs the program."),
        "srcs": attr.label_list(allow_files = True, doc = "The sources of the program."),
        "_check": attr.label(allow_single_file = True, default = Label("//perl/private:check_xs.pl")),
    },
    toolchains = [
        config_common.toolchain_type(PERL, mandatory = False),
        config_common.toolchain_type(EXEC_PERL, mandatory = False),
    ],
)

PROGRAM_CHECK_ATTRS = {"program_check": attr.label(doc = "The check of the program. A build of the target runs it.")}

def declare_program_check(name, kwargs):
    """Declares the check of the program `name` that starts with kwargs, and returns the kwargs that tie it to the target."""
    _program_check(
        name = name + "_xs_check",
        program = name,
        tags = dx_upstream_tags(kwargs.get("tags")),
        visibility = ["//visibility:private"],
        **dx_pick_kwargs(kwargs, ("data", "deps", "env", "env_inherit", "main", "perlopt", "srcs", "target_compatible_with", "testonly")),
    )
    return {"program_check": name + "_xs_check"}
