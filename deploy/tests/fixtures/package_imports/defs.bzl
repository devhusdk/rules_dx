"""Runs the import check of a package that must fail and keeps its message."""

visibility(["//appimage/tests"])

_MNEMONIC = "DxProgramImports"

def _refusal_aspect_impl(target, ctx):
    checks = [action for action in target.actions if action.mnemonic == _MNEMONIC]
    if len(checks) != 1:
        fail(str(target.label) + " has " + str(len(checks)) + " " + _MNEMONIC + " actions, want one")
    message = ctx.actions.declare_file(target.label.name + ".refusal.txt")
    ctx.actions.run_shell(
        outputs = [message],
        inputs = checks[0].inputs,
        tools = [ctx.rule.executable._archiver],
        arguments = [message.path] + checks[0].args,
        command = 'message=$1; shift; ! "$@" 2> "$message"',
        mnemonic = "ImportRefusal",
    )
    return [OutputGroupInfo(import_refusal = depset([message]))]

_refusal_aspect = aspect(
    implementation = _refusal_aspect_impl,
    doc = "Runs the import check of a package and fails when it passes.",
)

def _import_refusal_impl(ctx):
    return [DefaultInfo(files = ctx.attr.package[OutputGroupInfo].import_refusal)]

import_refusal = rule(
    implementation = _import_refusal_impl,
    doc = "Writes the message of an import check that must fail.",
    attrs = {
        "package": attr.label(
            aspects = [_refusal_aspect],
            cfg = "exec",
            doc = "Target whose import check must fail, built as a tool so that Bazel does not run the check itself.",
            mandatory = True,
        ),
    },
)
