"""Checks of the standard library bytecode in the interpreter repositories."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

def _name_and_path(file):
    return [file.short_path, file.path]

def _stdlib_bytecode_digest_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".sha256")
    bytecode = [file for file in ctx.files.interpreter if file.extension == "pyc"]
    if not bytecode:
        fail("{} has no bytecode".format(ctx.attr.interpreter.label))
    files = ctx.actions.args()
    files.use_param_file("%s", use_always = True)
    files.set_param_file_format("multiline")
    files.add_all(bytecode, map_each = _name_and_path)
    ctx.actions.run(
        outputs = [out],
        inputs = bytecode,
        executable = ctx.executable._digest,
        arguments = [files, ctx.actions.args().add(out)],
        mnemonic = "StdlibBytecodeDigest",
    )
    return [DefaultInfo(files = depset([out]))]

stdlib_bytecode_digest = rule(
    implementation = _stdlib_bytecode_digest_impl,
    doc = "One digest over the bytecode of an interpreter repository, which must not depend on the host that compiled it.",
    attrs = {
        "interpreter": attr.label(mandatory = True, doc = "The interpreter's files."),
        "_digest": attr.label(
            default = "//python/tests:stdlib_bytecode_digest",
            cfg = "exec",
            executable = True,
        ),
    },
)

def _one_bytecode_file_check(env, target):
    argparse = [
        file.short_path
        for file in target[DefaultInfo].default_runfiles.files.to_list()
        if file.basename.startswith("argparse.") and file.extension == "pyc"
    ]
    asserts.equals(env, 1, len(argparse), str(argparse))

precompiled_stdlib_test = target_test(
    _one_bytecode_file_check,
    config_settings = {str(Label("@rules_py//py:precompile")): "pycache"},
)
