"""The toolchain that writes the launchers of a Windows venv."""

load("@dx_hermetic_launcher//launcher/private/rules:invocation.bzl", "invocation")

visibility("private")

_VENV_LAUNCHER = Label("//python/private/toolchain:venv_launcher_toolchain_type")

def _compile(ctx, *, output_file, args, transformed_args, env):
    toolchain = ctx.toolchains[_VENV_LAUNCHER]
    spec = invocation(
        ctx,
        args = args,
        transformed_args = transformed_args,
        templated_args = [],
        embedded_env = env,
        transformed_env = env.keys(),
        templated_env = [],
        prepend_env = [],
        append_env = [],
        windows = True,
        export_runfiles_env = "auto",
        prefer_own_runfiles = True,
        direct = False,
        search = False,
        data = [],
        targets = [],
        expand = False,
    )
    config = ctx.actions.declare_file(output_file.basename + ".launcher.config", sibling = output_file)
    ctx.actions.write(config, spec.payload)
    arguments = ctx.actions.args()
    arguments.add("--template", toolchain.template)
    arguments.add("-o", output_file)
    arguments.add("--config", config)
    ctx.actions.run(
        executable = toolchain.finalizer,
        arguments = [arguments],
        inputs = [toolchain.template, config],
        outputs = [output_file],
        mnemonic = "DxVenvLauncher",
        progress_message = "Writing venv launcher %{output}",
        toolchain = _VENV_LAUNCHER,
    )

def _venv_launcher_toolchain_impl(ctx):
    return platform_common.ToolchainInfo(
        compile = _compile,
        finalizer = ctx.file.finalizer,
        template = ctx.file.template,
    )

venv_launcher_toolchain = rule(
    implementation = _venv_launcher_toolchain_impl,
    doc = "Provides the `compile` function that writes a launcher which starts a Windows venv's interpreter.",
    attrs = {
        "finalizer": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
        "template": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
    },
)
