"""Fixtures and tests of the launchers js_tool_binary declares."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility("private")

def _ambiguous_nodes_impl(ctx):
    """Writes two node runtimes into one runfiles closure."""
    runtimes = []
    for name in ["node_a/node.exe", "node_b/node.exe"]:
        runtime = ctx.actions.declare_file("ambiguous_node/" + name)
        ctx.actions.write(runtime, "runtime\n")
        runtimes.append(runtime)
    return [DefaultInfo(
        files = depset(runtimes),
        runfiles = ctx.runfiles(files = runtimes),
        executable = runtimes[0],
    )]

ambiguous_nodes = rule(
    doc = "Stages two node runtimes in one runfiles closure.",
    implementation = _ambiguous_nodes_impl,
)

windows_failure_test = failure_test_rule({"//command_line_option:platforms": str(Label("@llvm//platforms:windows_x86_64"))})

def _windows_node_impl(ctx):
    """Writes one node runtime, its bootstrap and its wrapper into one runfiles closure."""
    files = []
    for name in ["node/node.exe", "node/bootstrap.cjs", "node_bin_windows/node.bat"]:
        f = ctx.actions.declare_file(ctx.label.name + "/" + name)
        ctx.actions.write(f, "stub\n")
        files.append(f)
    return [DefaultInfo(
        files = depset(files),
        runfiles = ctx.runfiles(files = files),
        executable = files[0],
    )]

windows_node = rule(
    doc = "Stages one node runtime closure a Windows js_tool_binary can describe.",
    implementation = _windows_node_impl,
)

def _stub_launcher_impl(ctx):
    launcher = ctx.actions.declare_file(ctx.label.name + ".exe")
    ctx.actions.write(launcher, "stub\n", is_executable = True)
    return [DefaultInfo(executable = launcher)]

stub_launcher = rule(
    doc = "Stands in for the Windows js_launcher.",
    implementation = _stub_launcher_impl,
    executable = True,
)

def _windows_tool_files_impl(env, target):
    info = target[DefaultInfo]
    executable = info.files_to_run.executable
    descriptor = executable.dirname + "/" + executable.basename[:-len(".exe")] + ".launcher.txt"
    files = [f.path for f in info.files.to_list()]
    asserts.true(env, executable.path in files, "files miss the launcher " + executable.path)
    asserts.true(env, descriptor in files, "files miss the descriptor the launcher reads beside itself, " + descriptor + ", have " + str(files))

windows_tool_files_test = platform_target_test(
    _windows_tool_files_impl,
    config_settings = {"//command_line_option:platforms": str(Label("@llvm//platforms:windows_x86_64"))},
)

def _unix_tool_files_impl(env, target):
    info = target[DefaultInfo]
    link = info.files_to_run.executable
    others = [f for f in info.files.to_list() if f != link]
    asserts.true(env, len(others) > 0, "files miss the script the link runs")
    for f in others:
        asserts.equals(env, link.dirname, f.dirname, "the link names its script by a path beside itself")

unix_tool_files_test = platform_target_test(
    _unix_tool_files_impl,
    config_settings = {"//command_line_option:platforms": str(Label("@llvm//platforms:linux_x86_64"))},
)
