"""Tests for sources that must not compile: they run the real compile action of a target and check its message."""

load("//cc/private/toolchain:compile_env.bzl", "cl_compile_env")
load("//cc/private/toolchain:select.bzl", "toolchain_transition")
load("//cc/private/toolchain:xcode.bzl", "XCODE_REPLAY_ATTRS", "xcode_replay")
load("//config:optional_cc.bzl", "OPTIONAL_CC_TOOLCHAINS")
load("//rust:defs.bzl", "rust_test")

visibility(["//cc/tests/...", "//cli/subcommand", "//core/tests/fixtures/warnings", "//cuda/tests/...", "//flutter/tests/...", "//haskell/tests/...", "//java/tests/...", "//julia/tests/...", "//ocaml/tests/...", "//rust/tests/...", "//scala/tests/..."])

_ActionsInfo = provider(doc = "The actions of one target.", fields = {"actions": "List of actions.", "cl_env": "Variables cl.exe needs that action.env of a compile leaves out."})

def _actions_aspect_impl(target, ctx):
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if type(upstream) == "list":
        upstream = upstream[0]
    if upstream and _ActionsInfo in upstream:
        return [upstream[_ActionsInfo]]
    return [_ActionsInfo(actions = target.actions, cl_env = cl_compile_env(ctx))]

_actions_aspect = aspect(
    implementation = _actions_aspect_impl,
    doc = "Returns the actions of a target, or of the target it wraps.",
    attr_aspects = ["upstream"],
    fragments = ["cpp"],
    toolchains = OPTIONAL_CC_TOOLCHAINS,
)

def _output_dir(file):
    return file.path if file.is_directory else file.dirname

def _compile_log_impl(ctx):
    target = ctx.attr.target[0]
    actions = [action for action in target[_ActionsInfo].actions if action.mnemonic == ctx.attr.mnemonic]
    if len(actions) > 1:
        actions = [action for action in actions if not any([".pic." in file.basename for file in action.outputs.to_list()])]
    if len(actions) != 1:
        fail("%s: want one %s action, got %d" % (target.label, ctx.attr.mnemonic, len(actions)))
    action = actions[0]
    inputs = action.inputs
    if ctx.files.absent:
        inputs = depset([file for file in inputs.to_list() if file not in ctx.files.absent])
    log = ctx.actions.declare_file(ctx.label.name + ".txt")
    args = ctx.actions.args()
    args.add(log)
    args.add_all(action.outputs, expand_directories = False, map_each = _output_dir, uniquify = True)
    args.add("--")
    replay = xcode_replay(ctx, action, action.env | target[_ActionsInfo].cl_env | {"LC_ALL": "C"})
    ctx.actions.run(
        executable = ctx.executable._capture,
        arguments = [args] + action.args,
        inputs = inputs,
        outputs = [log],
        env = replay.env,
        execution_requirements = replay.execution_requirements,
        mnemonic = "CompileLog",
    )
    return [
        DefaultInfo(files = depset([log]), runfiles = ctx.runfiles(files = [log])),
        coverage_common.instrumented_files_info(ctx, dependency_attributes = []),
    ]

compile_log = rule(
    implementation = _compile_log_impl,
    doc = "Runs one action of a target and records its exit code and output, without building the target.",
    attrs = XCODE_REPLAY_ATTRS | {
        "absent": attr.label_list(doc = "Source files the target names that do not exist, left out of the inputs.", allow_files = True),
        "compiler": attr.string(doc = "C++ compiler flag value to build with, or empty to keep the command line value."),
        "mnemonic": attr.string(doc = "Mnemonic of the action to run.", mandatory = True),
        "platforms": attr.string_list(doc = "Target platform label to build for, or empty to keep the command line value."),
        "target": attr.label(
            doc = "Target with exactly one such action, not counting a second one for position independent code.",
            aspects = [_actions_aspect],
            cfg = toolchain_transition,
            mandatory = True,
            skip_validations = True,
        ),
        "_capture": attr.label(
            default = Label("//tools/testing/hermetic:compile_capture"),
            cfg = "exec",
            executable = True,
        ),
    },
)

def compile_failures_test(name, cases, absent = [], compiler = "", platforms = [], target_compatible_with = None):
    """Checks that each target of cases, a dict from label to (mnemonic, message), fails in that action with that message."""
    messages = {}
    logs = []
    for target, (mnemonic, message) in cases.items():
        log = "%s_%s" % (name, native.package_relative_label(target).name)
        compile_log(
            name = log,
            testonly = True,
            absent = absent,
            compiler = compiler,
            mnemonic = mnemonic,
            platforms = platforms,
            target = target,
            target_compatible_with = target_compatible_with,
        )
        logs.append(log)
        messages["$(rootpath %s)" % log] = message
    rust_test(
        name = name,
        size = "small",
        crate = Label("//tools/testing/hermetic:compile_failures_test_crate"),
        data = logs,
        env = {"DX_COMPILE_FAILURES": json.encode(messages)},
        target_compatible_with = target_compatible_with,
        deps = [
            Label("//core/quality/tool_sys:dx_tool_sys"),
            Label("//tools/testing:dx_testing"),
            Label("@dx_crates//serde_json"),
        ],
    )
