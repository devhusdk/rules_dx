"""Builds a CPAN distribution, its C code included, with its Makefile.PL, GNU make and the Bazel C toolchain."""

load("@rules_cc//cc:action_names.bzl", "CPP_LINK_DYNAMIC_LIBRARY_ACTION_NAME", "C_COMPILE_ACTION_NAME")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_perl//perl:defs.bzl", "PerlInfo")
load("//perl/private:program_check.bzl", "EXEC_PERL", "PERL", "exec_runtime", "include_dir")

visibility(["//perl/private/lock"])

def _tool(feature_configuration, action_name, variables):
    """Returns the command line and environment of one C toolchain action."""
    return struct(
        path = cc_common.get_tool_for_action(feature_configuration = feature_configuration, action_name = action_name),
        flags = cc_common.get_memory_inefficient_command_line(feature_configuration = feature_configuration, action_name = action_name, variables = variables),
        env = cc_common.get_environment_variables(feature_configuration = feature_configuration, action_name = action_name, variables = variables),
    )

def _c_tools(ctx, cc_toolchain):
    feature_configuration = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    compile = cc_common.create_compile_variables(
        feature_configuration = feature_configuration,
        cc_toolchain = cc_toolchain,
        user_compile_flags = ctx.fragments.cpp.copts + ctx.fragments.cpp.conlyopts,
        use_pic = True,
    )
    link = cc_common.create_link_variables(
        feature_configuration = feature_configuration,
        cc_toolchain = cc_toolchain,
        is_using_linker = True,
        is_linking_dynamic_library = True,
        user_link_flags = ctx.fragments.cpp.linkopts,
    )
    return struct(
        cc = _tool(feature_configuration, C_COMPILE_ACTION_NAME, compile),
        ld = _tool(feature_configuration, CPP_LINK_DYNAMIC_LIBRARY_ACTION_NAME, link),
    )

def _cpan_xs_build_impl(ctx):
    runtime = exec_runtime(ctx)
    cc_toolchain = find_cc_toolchain(ctx, mandatory = False)
    if ctx.target_platform_has_constraint(ctx.attr._windows[platform_common.ConstraintValueInfo]) or not runtime or not runtime.supports_xs or not cc_toolchain:
        return [DefaultInfo(files = depset(ctx.files.uncompiled))]

    blib = ctx.actions.declare_directory(ctx.label.name)
    libraries = [dep[PerlInfo] for dep in ctx.attr.deps]
    includes = depset(transitive = [library.includes for library in libraries]).to_list()
    tools = _c_tools(ctx, cc_toolchain)
    macos = ctx.target_platform_has_constraint(ctx.attr._macos[platform_common.ConstraintValueInfo])
    root = "/".join([part for part in [ctx.label.workspace_root, ctx.label.package] if part]) + "/"
    config = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(config, json.encode(struct(
        cc = tools.cc,
        files = {src.path.removeprefix(root): src.path for src in ctx.files.srcs},
        includes = [include_dir(ctx, include, generated) for include in includes for generated in [False, True]],
        ld = tools.ld,
        lddlflags = "-undefined dynamic_lookup" if macos else "",
        make = ctx.executable._make.path,
        out = blib.path,
    )))
    ctx.actions.run(
        mnemonic = "PerlXsBuild",
        executable = runtime.interpreter,
        arguments = [ctx.file._build.path, config.path],
        inputs = depset(
            ctx.files.srcs + [config],
            transitive = [library.transitive_perl_sources for library in libraries],
        ),
        tools = depset(
            [ctx.file._build],
            transitive = [runtime.runtime, runtime.xs_headers, cc_toolchain.all_files, depset([ctx.executable._make])],
        ),
        outputs = [blib],
        env = tools.cc.env | tools.ld.env | {"LC_ALL": "C"},
        execution_requirements = {"block-network": "1"},
        progress_message = "Building the CPAN distribution of %{label}",
        toolchain = EXEC_PERL,
    )
    return [DefaultInfo(files = depset([blib]))]

cpan_xs_build = rule(
    implementation = _cpan_xs_build_impl,
    doc = "Outputs the blib directory of a distribution, or uncompiled where the target Perl cannot load or a build cannot run it: a static Perl, Windows, or a cross build.",
    attrs = {
        "deps": attr.label_list(providers = [PerlInfo], doc = "The distributions Makefile.PL can load."),
        "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "The files of the distribution."),
        "uncompiled": attr.label_list(allow_files = True, doc = "The Perl files of the distribution."),
        "_build": attr.label(allow_single_file = True, default = Label("//perl/private:xs_build.pl")),
        "_macos": attr.label(default = Label("@platforms//os:macos")),
        "_make": attr.label(executable = True, cfg = "exec", default = Label("@make//:make")),
        "_windows": attr.label(default = Label("@platforms//os:windows")),
    },
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(mandatory = False) + [
        config_common.toolchain_type(PERL, mandatory = False),
        config_common.toolchain_type(EXEC_PERL, mandatory = False),
    ],
)
