"""The hermetic_launcher build and the toolchains of the native launchers on Windows."""

load("@dx_hermetic_launcher//launcher/private/rules:invocation.bzl", "invocation")

visibility("private")

_EXEC_TOOLS = Label("@rules_py//py/private/toolchain:exec_tools_toolchain_type")

_VENV_LAUNCHER = Label("//python/private/toolchain:venv_launcher_toolchain_type")

_KINDS = ["finalize-stub", "runfiles-stub", "runfiles-stub-large"]

_TARGETS = [
    "aarch64-linux",
    "aarch64-macos",
    "aarch64-windows.exe",
    "armv7-linux",
    "s390x-linux",
    "x86_64-linux",
    "x86_64-macos",
    "x86_64-windows.exe",
]

LAUNCHER_BINARIES = ["bin/{}-{}".format(kind, target) for kind in _KINDS for target in _TARGETS] + ["bin/SHA256SUMS.txt"]

def _launcher_binaries_impl(ctx):
    python = ctx.toolchains[_EXEC_TOOLS].exec_runtime
    args = ctx.actions.args()
    args.add(ctx.file.build_script)
    args.add(ctx.outputs.outs[0].dirname)
    ctx.actions.run(
        executable = python.interpreter,
        arguments = [args],
        env = {
            "HL_CLANG": ctx.file.clang.path,
            "HL_DLLTOOL": ctx.file.dlltool.path,
            "HL_LLD": ctx.file.lld.path,
            "HL_STRIP": ctx.file.strip.path,
        },
        inputs = depset([ctx.file.build_script] + ctx.files.srcs, transitive = [python.files]),
        tools = [ctx.file.clang, ctx.file.dlltool, ctx.file.lld, ctx.file.strip],
        outputs = ctx.outputs.outs,
        mnemonic = "DxVenvLauncherBuild",
        progress_message = "Building the Windows launchers",
        toolchain = _EXEC_TOOLS,
    )

launcher_binaries = rule(
    implementation = _launcher_binaries_impl,
    doc = "Builds every hermetic_launcher binary from source with its release script.",
    attrs = {
        "build_script": attr.label(allow_single_file = True, mandatory = True),
        "clang": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
        "dlltool": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
        "lld": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
        "outs": attr.output_list(mandatory = True),
        "srcs": attr.label_list(allow_files = True, mandatory = True),
        "strip": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
    },
    toolchains = [_EXEC_TOOLS],
)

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

def _stub_toolchain_impl(ctx):
    return platform_common.ToolchainInfo(
        finalizer_info = struct(finalizer = ctx.file.finalizer),
        templatetoolchaininfo = struct(
            large_template_exe = ctx.file.large_template,
            template_exe = ctx.file.template,
        ),
    )

stub_toolchain = rule(
    implementation = _stub_toolchain_impl,
    doc = "Provides our launcher templates, and the one finalizer that accepts them, to the rules that use the hermetic_launcher module.",
    attrs = {
        "finalizer": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
        "large_template": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
        "template": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
    },
)
