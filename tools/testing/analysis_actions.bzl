"""Action lookups shared by Starlark analysis tests."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "strip_exe")

visibility(["//..."])

_BATCH_REFUSED = ["\n", "\r", "\"", "&", "|", "<", ">", "^", "%", "!"]

def batch_refused_arguments(action):
    """Returns the arguments of the action that Bazel refuses to pass if its executable is a Windows batch file."""
    return [arg for arg in action.argv[1:] if any([char in arg for char in _BATCH_REFUSED])]

def actions_with_mnemonic(env, mnemonic):
    """Returns the actions of the target under test with the given mnemonic."""
    return [a for a in analysistest.target_actions(env) if a.mnemonic == mnemonic]

def single_action(env, mnemonic):
    """Asserts exactly one action has the mnemonic and returns it, or None."""
    found = actions_with_mnemonic(env, mnemonic)
    asserts.equals(env, 1, len(found), "expected one %s action, got %s" % (mnemonic, [a.mnemonic for a in analysistest.target_actions(env)]))
    return found[0] if len(found) == 1 else None

def launch_descriptor_lines(env):
    """Returns the lines of the last `.launch` descriptor the target writes, or an empty list."""
    lines = []
    for action in analysistest.target_actions(env):
        if any([output.basename.endswith(".launch") for output in action.outputs.to_list()]):
            lines = action.content.splitlines()
    return lines

def _runtime_launcher_impl(ctx):
    env = analysistest.begin(ctx)
    lines = launch_descriptor_lines(env)
    asserts.true(env, len(lines) >= 2, str(lines))
    if len(lines) >= 2:
        asserts.true(env, lines[0].startswith("program=") and strip_exe(lines[0]).endswith("cli/runtime/dx_runtime"), str(lines))
        asserts.equals(env, "env=DX_RUNTIME_TOOL\t" + ctx.attr.tool, lines[1])
    for line in ctx.attr.lines:
        asserts.true(env, line in lines, "no {} line in {}".format(line, lines))
    return analysistest.end(env)

runtime_launcher_test = analysistest.make(
    _runtime_launcher_impl,
    attrs = {
        "lines": attr.string_list(mandatory = True, doc = "Lines the descriptor must hold."),
        "tool": attr.string(mandatory = True, doc = "The dx-runtime tool the launcher runs."),
    },
)

def file_writes_named(env, suffix):
    """Returns the FileWrite actions whose first output basename ends with the suffix."""
    return [a for a in actions_with_mnemonic(env, "FileWrite") if a.outputs.to_list()[0].basename.endswith(suffix)]

def sole_file_write(env):
    """Returns the content of the single FileWrite action, or an empty string."""
    action = single_action(env, "FileWrite")
    return action.content if action else ""

def flag_values(argv):
    """Maps each `--flag` in a `--flag value` argv to the list of its values, in argv order."""
    values = {}
    for i in range(0, len(argv) - 1, 2):
        values.setdefault(argv[i], []).append(argv[i + 1])
    return values

def _shard_argv_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, ctx.attr._mnemonic)
    if action == None:
        return analysistest.end(env)
    argv = action.argv
    asserts.true(env, strip_exe(argv[0]).endswith("/" + ctx.attr._writer), "action runs " + argv[0])
    asserts.equals(env, ctx.attr._writer, argv[1], "the subcommand")
    flags = flag_values(argv[2:])
    group_flag = "--" + ctx.attr._group
    asserts.equals(env, [ctx.attr.producer], flags.get("--producer"), "--producer")
    asserts.equals(env, [getattr(ctx.attr, ctx.attr._group)], flags.get(group_flag), group_flag)
    asserts.equals(env, sorted(ctx.attr.entries), sorted(flags.get("--entry", [])), "--entry set")
    outputs = flags.get("--output", [])
    asserts.true(env, len(outputs) == 1 and outputs[0].endswith("/" + ctx.attr.output), "--output %s" % outputs)
    return analysistest.end(env)

def shard_argv_test(mnemonic, writer, group):
    """Makes an analysis test of the one shard-writer action a plan target runs, comparing its entries in any order."""
    return analysistest.make(
        _shard_argv_impl,
        attrs = {
            group: attr.string(mandatory = True),
            "entries": attr.string_list(mandatory = True),
            "output": attr.string(mandatory = True),
            "producer": attr.string(mandatory = True),
            "_group": attr.string(default = group),
            "_mnemonic": attr.string(default = mnemonic),
            "_writer": attr.string(default = writer),
        },
    )
