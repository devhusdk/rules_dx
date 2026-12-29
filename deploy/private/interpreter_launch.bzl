"""The launcher lines that start a Perl or Ruby program in an image, which has no shell to run its script."""

load("//core/quality:sources.bzl", "single_target")

visibility(["//deploy/private"])

InterpreterInfo = provider(
    doc = "How the launcher of an image starts the interpreter of a program.",
    fields = {
        "interpreter": "String: runfiles key of the interpreter, or None when the program starts without this launcher.",
        "lines": "List of String: the launch descriptor lines.",
    },
)

_PERL_KEYS = ["{interpreter}", "{entrypoint}", "{config}", "{main}"]

_RUBY_KEYS = ["{ruby}", "{binary}", "{bundler_command}", "{runfiles_helper}", "{java_bin}"]

def _parent(key):
    return key.rpartition("/")[0]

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

def _substitutions(target, keys):
    for action in target.actions:
        values = getattr(action, "substitutions", None)
        if values and all([key in values for key in keys]):
            return values
    return None

def _interpreter_aspect_impl(target, ctx):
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
    doc = "Collects how to start the interpreter of a Perl or Ruby program without its launcher script.",
)
