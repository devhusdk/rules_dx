"""The launcher lines that start an interpreted program in an image, which has no shell to run its script."""

load("//cli/launcher:defs.bzl", "ImageLaunchInfo")
load("//core/quality:sources.bzl", "single_target")

visibility(["//deploy/private"])

InterpreterInfo = provider(
    doc = "How the launcher of an image starts the interpreter of a program.",
    fields = {
        "interpreter": "String: runfiles key of the interpreter, or None when the program starts without this launcher.",
        "lines": "List of String: the launch descriptor lines.",
    },
)

_JULIA_KEYS = ["{interpreter}", "{entrypoint}", "{init_depot}", "{init_directory}", "{julia_flags}", "{config}", "{main}", "{sysimage}"]

_PERL_KEYS = ["{interpreter}", "{entrypoint}", "{config}", "{main}"]

_RUBY_KEYS = ["{ruby}", "{binary}", "{bundler_command}", "{runfiles_helper}", "{java_bin}"]

_PWSH_KEYS = ["{PWSH_INTERPRETER}", "{PROCESS_WRAPPER}", "{CONFIG}", "{MAIN}"]

def _parent(key):
    return key.rpartition("/")[0]

def julia_launch_lines(values, environment):
    """Returns the descriptor lines for the substitutions of a rules_julia launcher script and its run environment."""
    lines = [
        "program=" + values["{interpreter}"],
        "env=JULIA_DEPOT_PATH\t/tmp/rules_julia_depot:",
        "env=JULIA_LOAD_PATH\t@:@stdlib",
        "env=JULIA_PKG_PRECOMPILE_AUTO\t0",
        "env_default=HOME\t/tmp",
    ]
    lines += ["env=%s\t%s" % (name, value) for name, value in environment.items()]
    if values["{sysimage}"]:
        lines += ["arg=--sysimage", "path=" + values["{sysimage}"]]
    flags = values["{julia_flags}"][1:-1]
    lines += ["arg=" + flag.replace("'\\''", "'") for flag in (flags.split("' '") if flags else [])]
    depot = values["{init_depot}"]
    return lines + [
        "arg=--compiled-modules=yes",
        "path=" + values["{entrypoint}"],
        "path=" + depot if depot else "arg=",
        "arg=" + values["{init_directory}"],
        "path=" + values["{config}"],
        "path=" + values["{main}"],
        "arg=--",
    ]

def perl_launch_lines(values):
    """Returns the descriptor lines for the substitutions of a rules_perl launcher script."""
    return [
        "program=" + values["{interpreter}"],
        "path=" + values["{entrypoint}"],
        "path=" + values["{config}"],
        "path=" + values["{main}"],
        "arg=--",
    ]

def ruby_launch_lines(values, environment, load_dirs):
    """Returns the descriptor lines for the substitutions of a rules_ruby launcher script, its run environment and its load path folders."""
    ruby = values["{ruby}"]
    bundle = values["{bundler_command}"] != ""
    lines = ["program=" + ruby, "path_dir=" + ruby, "env_default=HOME\t/tmp"]
    lines += ["env_path=RUBYLIB\t" + path for path in [_parent(_parent(values["{runfiles_helper}"]))] + load_dirs]
    for name, value in environment.items():
        if name == "RUBYLIB":
            continue
        if bundle and name in ["BUNDLE_GEMFILE", "BUNDLE_PATH"]:
            lines.append("env_path=%s\t%s" % (name, value))
        else:
            lines.append("env=%s\t%s" % (name, value))
    if bundle:
        lines += ["path=" + _parent(ruby) + "/bundle", "arg=exec", "arg=ruby"]
    if values["{binary}"]:
        lines.append("path=" + values["{binary}"])
    return lines

def pwsh_launch_lines(values, environment):
    """Returns the descriptor lines for the substitutions of a rules_powershell launcher script and its run environment."""
    lines = [
        "program=" + values["{PWSH_INTERPRETER}"],
        "arg=-NoProfile",
        "arg=-File",
        "path=" + values["{PROCESS_WRAPPER}"],
        "env_path=RULES_POWERSHELL_CONFIG\t" + values["{CONFIG}"],
        "env_path=RULES_POWERSHELL_MAIN\t" + values["{MAIN}"],
        "env_default=HOME\t/tmp",
        "env_default=DOTNET_SYSTEM_GLOBALIZATION_INVARIANT\t1",
    ]
    return lines + ["env=%s\t%s" % (name, value) for name, value in environment.items()]

def _substitutions(target, keys):
    for action in target.actions:
        values = getattr(action, "substitutions", None)
        if values and all([key in values for key in keys]):
            return values
    return None

def _interpreter_aspect_impl(target, ctx):
    if ctx.rule.kind == "_shell_binary":
        fail("%s: an image cannot run a shell script, because the base images have no shell." % target.label)
    if ImageLaunchInfo in target:
        launch = target[ImageLaunchInfo]
        return [InterpreterInfo(interpreter = launch.interpreter, lines = launch.lines)]
    pwsh = _substitutions(target, _PWSH_KEYS)
    if pwsh:
        environment = target[RunEnvironmentInfo].environment if RunEnvironmentInfo in target else {}
        return [InterpreterInfo(interpreter = pwsh["{PWSH_INTERPRETER}"], lines = pwsh_launch_lines(pwsh, environment))]
    julia = _substitutions(target, _JULIA_KEYS)
    if julia:
        environment = target[RunEnvironmentInfo].environment if RunEnvironmentInfo in target else {}
        return [InterpreterInfo(interpreter = julia["{interpreter}"], lines = julia_launch_lines(julia, environment))]
    perl = _substitutions(target, _PERL_KEYS)
    if perl:
        return [InterpreterInfo(interpreter = perl["{interpreter}"], lines = perl_launch_lines(perl))]
    ruby = _substitutions(target, _RUBY_KEYS)
    if ruby:
        if ruby["{java_bin}"]:
            fail("%s: an image cannot run a JRuby program." % target.label)
        toolchain = getattr(ctx.rule.attr, "ruby", None)
        load_dirs = getattr(toolchain[platform_common.ToolchainInfo], "dx_load_dirs", []) if toolchain else []
        environment = target[RunEnvironmentInfo].environment
        return [InterpreterInfo(interpreter = ruby["{ruby}"], lines = ruby_launch_lines(ruby, environment, load_dirs))]
    upstream = single_target(getattr(ctx.rule.attr, "upstream", None))
    if upstream != None and InterpreterInfo in upstream:
        return [upstream[InterpreterInfo]]
    return [InterpreterInfo(interpreter = None, lines = [])]

interpreter_aspect = aspect(
    implementation = _interpreter_aspect_impl,
    attr_aspects = ["upstream"],
    doc = "Collects how to start the interpreter of a Julia, Perl, Ruby or PowerShell program without its launcher script.",
)
