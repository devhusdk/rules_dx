"""Runs a compiler check in build actions, so that a test reads the logs and starts no compiler."""

load("//core:no_coverage.bzl", "no_coverage_transition")

visibility("private")

def _check_logs_impl(ctx):
    compilers = []
    for jar in ctx.files.compiler:
        compilers.append("compiler=" + jar.path)
        if [name for name in ctx.attr.libraries if name in jar.path]:
            compilers.append("classpath=" + jar.path)
    logs = []
    for case, encoded in ctx.attr.cases.items():
        spec = json.decode(encoded)
        files = []
        args = ctx.actions.args()
        args.use_param_file("@%s", use_always = True)
        args.set_param_file_format("multiline")
        for line, content in spec["files"]:
            key, _, name = line.partition("=")
            file = ctx.actions.declare_file("%s/%s/%s" % (ctx.label.name, case, name))
            ctx.actions.write(file, content)
            files.append(file)
            args.add(file, format = key + "=%s")
        args.add_all([ctx.expand_location(option, ctx.attr.data) for option in spec["options"]])
        args.add_all(compilers)
        log = ctx.actions.declare_file("%s/%s.json" % (ctx.label.name, case))
        args.add(log, format = "output=%s")
        ctx.actions.run(
            executable = ctx.executable.check,
            arguments = [args],
            inputs = depset(files + ctx.files.compiler + ctx.files.data),
            outputs = [log],
            mnemonic = "CompilerCheckLog",
            execution_requirements = {"requires-worker-protocol": "json", "supports-workers": "1"},
            progress_message = "Checking %s of %%{label}" % case,
        )
        logs.append(log)
    return [DefaultInfo(files = depset(logs), runfiles = ctx.runfiles(files = logs))]

_check_logs = rule(
    implementation = _check_logs_impl,
    doc = "Runs a compiler check once per case and keeps each log.",
    attrs = {
        "cases": attr.string_dict(mandatory = True, doc = "The files and options of each case, as JSON."),
        "check": attr.label(mandatory = True, executable = True, cfg = "exec", doc = "The check to run."),
        "compiler": attr.label_list(mandatory = True, allow_files = [".jar"], doc = "The compiler jars."),
        "data": attr.label_list(allow_files = True, cfg = no_coverage_transition, doc = "The files the options name with $(execpath), built without coverage: a compiler that loads an instrumented annotation processor has no JaCoCo runtime."),
        "libraries": attr.string_list(mandatory = True, doc = "Parts of the paths of the compiler jars that are also on the classpath."),
    },
)

def check_case(files, options = []):
    """One check: files maps a request line, such as source=A.kt, to the content of its file; options are further request lines."""
    return json.encode({"files": files.items(), "options": options})

def check_logs(name, cases, **kwargs):
    """Writes <name>/<case>.json for each of cases, a dict from a name to a check_case."""
    _check_logs(name = name, cases = cases, testonly = True, **kwargs)
