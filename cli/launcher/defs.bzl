"""Shared pieces for rules that run the native launcher."""

load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "strip_exe", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")

visibility(["//..."])

def _native_launcher_attrs(cfg):
    """Returns the attributes of a rule that runs the native launcher for the configuration `cfg`."""
    return {
        "_exec_launcher": attr.label(default = Label("@dx_prebuilt//:launcher"), executable = True, cfg = cfg, doc = "The native launcher."),
        "_windows_os": windows_os_attr(),
    }

NATIVE_LAUNCHER_ATTRS = _native_launcher_attrs(no_coverage_transition)

DxLaunchInfo = provider(
    doc = "The descriptor of a native launcher, for a rule that runs the launcher from another path.",
    fields = {"descriptor": "File: the launch descriptor, which the launcher reads at native_launch_descriptor_path of its own path."},
)

ImageLaunchInfo = provider(
    doc = "How an image starts a program whose own launcher needs more than the image holds.",
    fields = {
        "interpreter": "String: runfiles key of the program the image checks it can load.",
        "lines": "List of String: the launch descriptor lines.",
    },
)

def native_launch_descriptor_path(exe_path):
    """Returns the launcher descriptor path for `exe_path`."""
    return strip_exe(exe_path) + ".launch"

def _tool_runfiles(tool):
    target = tool[0] if type(tool) == "list" else tool
    return target[DefaultInfo].default_runfiles

def write_native_launcher(ctx, descriptor_text, launcher_name = None):
    """Writes the native launcher and its descriptor."""
    launcher = ctx.actions.declare_file(exe_name(launcher_name or ctx.label.name, target_is_windows(ctx)))
    descriptor = ctx.actions.declare_file(ctx.label.name + ".launch")
    ctx.actions.write(descriptor, descriptor_text)
    ctx.actions.symlink(output = launcher, target_file = ctx.executable._exec_launcher, is_executable = True)
    runfiles = ctx.runfiles(files = [launcher, descriptor]).merge(_tool_runfiles(ctx.attr._exec_launcher))
    return launcher, descriptor, runfiles

def script_launcher(ctx, program, script, runtime):
    """Returns the DefaultInfo of a launcher that runs the file `script` with the interpreter `program`, which needs the files of the depset `runtime`."""
    launcher, _, runfiles = write_native_launcher(ctx, "real_program={}\npath={}\n".format(rlocation_path(ctx, program), rlocation_path(ctx, script)))
    return DefaultInfo(
        executable = launcher,
        files = depset([launcher]),
        runfiles = runfiles.merge(ctx.runfiles(files = [program, script], transitive_files = runtime)),
    )

def _runtime_launcher_attrs(cfg):
    return {
        "_runtime": attr.label(default = Label("@dx_prebuilt//:runtime"), executable = True, cfg = cfg, doc = "dx-runtime, whose helper the launcher runs."),
    } | _native_launcher_attrs(cfg)

RUNTIME_LAUNCHER_ATTRS = _runtime_launcher_attrs(no_coverage_transition)

EXEC_RUNTIME_LAUNCHER_ATTRS = _runtime_launcher_attrs("exec")

def runtime_descriptor(ctx, runtime, tool, lines):
    """Returns the launch descriptor text that runs the `tool` helper of the dx-runtime file `runtime` with the descriptor lines."""
    return "\n".join([
        "program=" + rlocation_path(ctx, runtime),
        "env=DX_RUNTIME_TOOL\t" + tool,
    ] + lines) + "\n"

def runtime_launcher(ctx, tool, lines, runfiles = [], files = None):
    """Returns the DefaultInfo of a launcher that runs dx-runtime's `tool` helper with the descriptor lines."""
    launcher, _, launcher_runfiles = write_native_launcher(ctx, runtime_descriptor(ctx, ctx.executable._runtime, tool, lines))
    return DefaultInfo(
        files = files,
        executable = launcher,
        runfiles = launcher_runfiles.merge_all([_tool_runfiles(ctx.attr._runtime)] + runfiles),
    )

def multicall_link(ctx, name, program, windows):
    """Declares the file `name` that runs `program` under that name: a symlink, and on Windows the launcher beside its descriptor, so no copy of `program` is made."""
    link = ctx.actions.declare_file(exe_name(name, windows))
    if not windows:
        ctx.actions.symlink(output = link, target_file = program, is_executable = True)
        return struct(link = link, files = [link])
    descriptor = ctx.actions.declare_file(native_launch_descriptor_path(link.basename), sibling = link)
    up = "../" * len(link.dirname.split("/"))
    paths = [program.path]
    if not program.is_source:
        # Why: a path mapped action stages outputs below bazel-out/cfg, and the text of a written file is not mapped.
        paths.append("bazel-out/cfg" + program.path[len("/".join(program.root.path.split("/")[:2])):])
    ctx.actions.write(descriptor, "".join(["multicall={}{}\n".format(up, path) for path in paths]))
    ctx.actions.symlink(output = link, target_file = ctx.executable._exec_launcher, is_executable = True)
    return struct(link = link, files = [link, descriptor, program])

def subcommand_descriptor(program_key, subcommand, path_args = [], args = []):
    """Returns the launch descriptor text that runs `program_key subcommand [ARG]... [FLAG=PATH]...`."""
    lines = ["program=" + program_key, "arg=" + subcommand]
    lines.extend(["arg=" + arg for arg in args])
    lines.extend(["prefixed=" + flag + "=\t" + key for flag, key in path_args])
    return "\n".join(lines) + "\n"

def _dx_subcommand_impl(ctx):
    dx = ctx.executable.dx
    path_args = []
    for flag in sorted(ctx.attr.path_args.keys()):
        target = ctx.attr.path_args[flag][DefaultInfo]
        program = target.files_to_run.executable
        files = [program] if program else target.files.to_list()
        if len(files) != 1:
            fail("path_args[{}] must be exactly one file, got {}".format(flag, len(files)))
        path_args.append((flag, rlocation_path(ctx, files[0])))
    launcher, descriptor, runfiles = write_native_launcher(ctx, subcommand_descriptor(rlocation_path(ctx, dx), ctx.attr.subcommand, path_args, ctx.attr.subcommand_args))
    targets = [ctx.attr.dx] + ctx.attr.data + ctx.attr.path_args.values()
    runfiles = runfiles.merge_all(
        [ctx.runfiles(files = [dx])] +
        [ctx.runfiles(transitive_files = target.files) for target in targets[1:]] +
        [target[DefaultInfo].default_runfiles for target in targets],
    )
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles),
        DxLaunchInfo(descriptor = descriptor),
    ]

_dx_subcommand = rule(
    implementation = _dx_subcommand_impl,
    doc = "Runs `dx <subcommand> [ARG]...` from the prebuilt dx through the native launcher.",
    executable = True,
    attrs = dict({
        "data": attr.label_list(allow_files = True, doc = "Files the subcommand reads at run time."),
        "dx": attr.label(mandatory = True, executable = True, cfg = "target", doc = "The dx that runs the subcommand."),
        "path_args": attr.string_keyed_label_dict(allow_files = True, cfg = "target", doc = "Flag to a program or a one-file target; dx gets `FLAG=<absolute path>` after the subcommand."),
        "subcommand": attr.string(mandatory = True, doc = "The dx multicall subcommand."),
        "subcommand_args": attr.string_list(doc = "Literal arguments after the subcommand, before the `path_args` flags."),
    }, **NATIVE_LAUNCHER_ATTRS),
)

def dx_subcommand(name, subcommand, dx = None, **kwargs):
    """Declares a `dx <subcommand>` launcher whose dx defaults to the hub label `@dx_prebuilt//dx:<subcommand>`."""
    _dx_subcommand(name = name, subcommand = subcommand, dx = dx or Label("@dx_prebuilt//dx:" + subcommand), **kwargs)
