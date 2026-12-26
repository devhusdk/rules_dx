"""Analysis tests for the inputs and environment of OCaml build actions."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//ocaml:defs.bzl", "ocaml_module")
load("//tools/testing:action_input.bzl", "LINUX_X86_64", "action_input_test")
load("//tools/testing:analysis_actions.bzl", "single_action")
load("//tools/testing:path_mapping.bzl", "path_mapped_actions_rule")

visibility("private")

_EMITTER = str(Label("//ocaml/private/toolchain:emitter"))

def ocaml_compile_input_test(name, target, file, present):
    """Checks whether the module's compile action receives file as an input."""
    action_input_test(name, target, "CompileOCamlModule", file, present)

def ocaml_undeclared_dep_test(name, src, file):
    """Checks that a module whose `src` uses file, without a dep on it, does not receive it as an input."""
    ocaml_module(
        name = name + "_module",
        src = src,
        tags = ["manual"],
    )
    ocaml_compile_input_test(name, name + "_module_upstream", file, False)

def _hermetic_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic.startswith("LinkOCaml")]
    asserts.true(env, len(actions) > 0, "no link action")
    for action in actions:
        for name in ["CONDA_OCAML_AR", "CONDA_OCAML_AS", "CONDA_OCAML_CC", "CONDA_OCAML_MKEXE"]:
            value = action.env.get(name, "")
            asserts.true(env, value.startswith("external/"), name + "=" + value)
        path = action.env.get("PATH", "")
        asserts.true(env, path.startswith("external/") or (path.startswith("bazel-out/") and "/bin/external/" in path), "PATH=" + path)
    return analysistest.end(env)

_hermetic_test = analysistest.make(
    _hermetic_impl,
    config_settings = {_EMITTER: "sys"},
)

def ocaml_hermetic_link_test(name, target):
    """Checks the native link action names hermetic C tools and no host path."""
    _hermetic_test(
        name = name,
        size = "small",
        target_under_test = target,
        target_compatible_with = LINUX_X86_64,
    )

def _link_archive_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic.startswith("LinkOCaml")]
    asserts.true(env, len(actions) > 0, "no link action")
    argv = [arg for action in actions for arg in action.argv]
    found = [arg for arg in argv if arg.endswith("/" + ctx.attr.archive)]
    asserts.true(env, len(found) > 0, "argv: " + str(argv))
    return analysistest.end(env)

_link_archive_test = analysistest.make(
    _link_archive_impl,
    attrs = {"archive": attr.string()},
    config_settings = {_EMITTER: "sys"},
)

def ocaml_link_archive_test(name, target, archive):
    """Checks the native link action passes the C stub archive on its command line."""
    _link_archive_test(
        name = name,
        size = "small",
        target_under_test = target,
        archive = archive,
        target_compatible_with = LINUX_X86_64,
    )

def _archive_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic == "ArchiveOCamlLibrary"]
    asserts.equals(env, 1, len(actions))
    asserts.equals(env, ctx.attr.members, [arg.rpartition("/")[2] for arg in actions[0].argv if arg.endswith(".cmx")])
    asserts.equals(env, ctx.attr.outs, sorted([f.basename for f in actions[0].outputs.to_list()]))
    return analysistest.end(env)

_archive_test = analysistest.make(
    _archive_impl,
    attrs = {"members": attr.string_list(), "outs": attr.string_list()},
    config_settings = {_EMITTER: "sys"},
)

def ocaml_archive_test(name, target, members, outs):
    """Checks the native archive of a library holds exactly members, in link order, and declares outs."""
    _archive_test(
        name = name,
        size = "small",
        target_under_test = target,
        members = members,
        outs = outs,
        target_compatible_with = LINUX_X86_64,
    )

def _toolchain_options_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "CompileOCamlModule")
    argv = action.argv if action else []
    options = ["-bin-annot", "-g", "-noassert", "-opaque", "-short-paths"]
    asserts.equals(env, ctx.attr.expected, [arg for option in options for arg in [option, "-no" + option] if arg in argv])
    return analysistest.end(env)

_toolchain_options_test = analysistest.make(
    _toolchain_options_impl,
    attrs = {"expected": attr.string_list()},
    config_settings = {"//command_line_option:compilation_mode": "opt"},
)

def ocaml_toolchain_options_test(name, target, expected):
    """Checks which options with a -no form reach the compiler of a module in an optimized build."""
    _toolchain_options_test(
        name = name,
        size = "small",
        target_under_test = target,
        expected = expected,
        target_compatible_with = LINUX_X86_64,
    )

_bytecode_path_mapped_test = path_mapped_actions_rule({_EMITTER: "vm"})

def ocaml_bytecode_path_mapped_test(name, target, mnemonic):
    """Checks the bytecode action with mnemonic is path mapped."""
    _bytecode_path_mapped_test(
        name = name,
        size = "small",
        target_under_test = target,
        mnemonics = [mnemonic],
        target_compatible_with = LINUX_X86_64,
    )

_native_path_mapped_test = path_mapped_actions_rule({_EMITTER: "sys"})

def ocaml_native_path_mapped_test(name, target, mnemonic):
    """Checks the native action with mnemonic is path mapped."""
    _native_path_mapped_test(
        name = name,
        size = "small",
        target_under_test = target,
        mnemonics = [mnemonic],
        target_compatible_with = LINUX_X86_64,
    )
