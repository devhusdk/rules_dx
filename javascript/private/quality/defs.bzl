r"""Platform-correct launchers for the generated JavaScript tool binaries."""

load("@bazel_lib//lib:directory_path.bzl", "DirectoryPathInfo")
load("//core:platform_key.bzl", "exe_name", "on_windows", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "runfiles_path")

visibility(["//core/quality/testdata", "//javascript/private/quality/bin"])

_NODE_OPTIONS = ["--preserve-symlinks-main"]

def _generated_script(executable):
    """Returns the script the generated launcher runs."""
    short_path = executable.short_path
    for suffix in (".bat", ".exe", ".cmd"):
        if short_path.endswith(suffix):
            return short_path[:-len(suffix)]
    return short_path

def _entry_point_path(entry_point):
    """Returns the normalized runfiles-relative path of the node entry point."""
    if DirectoryPathInfo in entry_point:
        info = entry_point[DirectoryPathInfo]
        path = info.directory.short_path + "/" + info.path
    else:
        files = entry_point[DefaultInfo].files.to_list()
        if len(files) != 1:
            fail("js_tool_binary entry_point must be a single file or provide DirectoryPathInfo")
        path = files[0].short_path
    return path.replace("/./", "/")

def _key(ctx, path):
    """Returns the slash-normalized runfiles key naming one short path."""
    return runfiles_path(ctx.workspace_name, path).replace("\\", "/")

def _one_key(ctx, files, matches, what):
    """Returns the runfiles key of the single file matching a predicate."""
    found = []
    for f in files:
        if matches(f):
            key = _key(ctx, f.short_path)
            if key not in found:
                found.append(key)
    if len(found) != 1:
        fail("js_tool_binary " + ctx.label.name + ": want one " + what + ", have " + str(len(found)))
    return found[0]

_NODE_WRAPPERS = ("node_bin/node", "node_bin_windows/node.bat")

def _is_node_wrapper(f):
    return f.short_path.replace("\\", "/").endswith(_NODE_WRAPPERS)

def _js_tool_binary_impl(ctx):
    target = ctx.attr.js_binary[DefaultInfo]
    generated = target.files_to_run
    if not target_is_windows(ctx):
        script = _generated_script(generated.executable)
        link = ctx.actions.declare_symlink(ctx.label.name + ".sh")
        ctx.actions.symlink(
            output = link,
            target_path = script.split(ctx.label.package + "/", 1)[-1],
        )
        return [DefaultInfo(
            executable = link,
            files = depset([link, generated.executable]),
            runfiles = target.default_runfiles,
        )]

    entry = _entry_point_path(ctx.attr.entry_point)
    files = target.default_runfiles.files.to_list()
    lines = [
        "entry=" + _key(ctx, entry),
        "node=" + _one_key(ctx, files, lambda f: f.basename == "node.exe", "node runtime"),
        "require=" + _one_key(ctx, files, lambda f: f.basename == "bootstrap.cjs", "node bootstrap"),
        "wrapper=" + _one_key(ctx, files, _is_node_wrapper, "node wrapper"),
    ]
    lines.extend(["node_option=" + option for option in _NODE_OPTIONS])
    descriptor = ctx.actions.declare_file(ctx.label.name + ".launcher.txt")
    ctx.actions.write(descriptor, "\n".join(lines) + "\n")
    launcher = ctx.executable.windows_launcher
    link = ctx.actions.declare_file(exe_name(ctx.label.name, True))
    ctx.actions.symlink(output = link, target_file = launcher, is_executable = True)
    return [DefaultInfo(
        executable = link,
        files = depset([link, descriptor]),
        runfiles = target.default_runfiles.merge(ctx.runfiles(files = [descriptor])),
    )]

js_tool_binary = rule(
    doc = "Runs a generated JavaScript tool binary on every host.",
    implementation = _js_tool_binary_impl,
    attrs = {
        "entry_point": attr.label(
            allow_files = True,
            doc = "Single file or DirectoryPathInfo naming the node entry point.",
            mandatory = True,
        ),
        "js_binary": attr.label(
            cfg = "target",
            doc = "Generated JavaScript tool binary to wrap.",
            mandatory = True,
            allow_files = True,
        ),
        "windows_launcher": attr.label(
            cfg = "exec",
            doc = "Launcher run on Windows hosts; js_tool leaves it unset elsewhere so other hosts never build it.",
            executable = True,
        ),
        "_windows_os": windows_os_attr(),
    },
    executable = True,
)

def js_tool(name, js_binary, entry_point, **kwargs):
    """Declares one platform-correct wrapper around a generated JavaScript tool."""
    js_tool_binary(
        name = name,
        entry_point = entry_point,
        js_binary = js_binary,
        windows_launcher = on_windows("//javascript/private/quality/launcher:js_launcher", None),
        **kwargs,
    )
