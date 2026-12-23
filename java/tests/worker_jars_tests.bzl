"""Tests that a JVM worker owns the jars its class loader keeps open."""

load("//core/quality:real_core.bzl", "real_exec_run")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//java/private/quality:jvm_check.bzl", "run_jvm_check")

visibility("private")

def _file(path):
    return struct(path = path, basename = path.split("/")[-1])

def _fake_args():
    """Returns an Args stand-in that keeps the lines it is given."""
    lines = []

    def _line(value, format):
        return (format or "%s").replace("%s", getattr(value, "path", value))

    def _add(value, *values, format = None):
        lines.extend([_line(v, format) for v in [value] + list(values)])

    def _add_all(values, map_each = None, format_each = None):
        for value in values.to_list() if type(values) == "depset" else values:
            mapped = map_each(value) if map_each else value
            if mapped != None:
                lines.append(_line(mapped, format_each))

    def _add_joined(values, join_with, format_joined, omit_if_empty):
        joined = join_with.join([f.path for f in values.to_list()])
        if joined or not omit_if_empty:
            lines.append(_line(joined, format_joined))

    return struct(
        add = _add,
        add_all = _add_all,
        add_joined = _add_joined,
        lines = lines,
        set_param_file_format = lambda _format: None,
        use_param_file = lambda _format, use_always: None,
    )

def _values(args, key):
    """Returns the values of the request lines `key=`."""
    return [line[len(key) + 1:] for line in args.lines if line.startswith(key + "=")]

def _tool_paths(tools):
    """Returns the paths of the depsets among an action's tools."""
    return [f.path for tool in tools if type(tool) == "depset" for f in tool.to_list()]

def _hosted_run():
    """Returns the exec run of one shard that hosts two tools."""
    ctx = struct(
        actions = struct(args = _fake_args),
        attr = struct(_quality_exec = {DefaultInfo: struct(files_to_run = "quality_exec")}),
        executable = struct(_jvm_host = _file("jvm_host"), _quality_exec = _file("quality_exec")),
    )
    hosted = {
        tool: struct(binary = _file(tool), entry = tool + ".Main.main", classpath = depset([_file(tool + "/0/cli.jar"), _file(tool + "/1/lib.jar")]))
        for tool in ["ktfmt", "detekt"]
    }
    return real_exec_run(ctx, "hosted", [(_file("plan.json"), _file("capture.json"))], hosted, [])

def _hosted_checks():
    run = _hosted_run()
    loaded = [jar for line in _values(run.args[0], "classpath") for jar in line.split("\t")]
    return [
        expect_equal("the host loads the jars of every hosted tool", sorted(loaded), ["detekt/0/cli.jar", "detekt/1/lib.jar", "ktfmt/0/cli.jar", "ktfmt/1/lib.jar"]),
        expect_equal("the host's worker owns every jar it loads", [jar for jar in loaded if jar not in _tool_paths(run.tools)], []),
    ]

def _library_jar(file):
    return file.path if file.basename.endswith(".jar") else None

def _compiler_checks():
    runs = []
    args = _fake_args()
    ctx = struct(
        actions = struct(run = lambda **kwargs: runs.append(kwargs)),
        attr = struct(_kotlinc_check = struct(files_to_run = "kotlinc_check")),
    )
    home = depset([_file("lib/kotlin-compiler.jar"), _file("lib/kotlin-stdlib.jar"), _file("build.txt")])
    run_jvm_check(ctx, "kotlinc", _file("log.json"), args, depset(), compiler = home, compiler_jar = _library_jar)
    loaded = _values(args, "compiler")
    return [
        expect_equal("a compiler check loads the jars of its compiler", loaded, ["lib/kotlin-compiler.jar", "lib/kotlin-stdlib.jar"]),
        expect_equal("a compiler check's worker owns every jar it loads", [jar for run in runs for jar in loaded if jar not in _tool_paths(run.get("tools", []))], []),
    ]

worker_jars_tests = load_tests(_hosted_checks, _compiler_checks)
