"""A test that replays the spawn actions of targets once and compares their outputs with the ones Bazel wrote."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "runfiles_path")
load("//rust:defs.bzl", "rust_test")

visibility("private")

_ReplayInfo = provider(
    doc = "Spawn actions an aspect collected.",
    fields = {
        "actions": "Depset of structs of an action's mnemonic, its JSON record and the depset of files it reads and writes.",
    },
)

_PARAM_FILES = {
    "JavaDeployJar": {"head": 0, "prefix": "@", "tail": 0},
    "JavaLauncherMaker": {"head": 1, "prefix": "", "tail": 1},
}

_EDGES = ["actual", "binary", "deps", "upstream"]

_STAGED = "_replay_files"

def _is_runfiles_tree(file):
    """Returns whether file is the runfiles tree of a tool."""
    return not file.is_source and file.path.endswith(".runfiles")

def _action_inputs(target, action):
    """Returns the inputs of action, with the headers a C++ compile discovers only when it runs."""
    if action.mnemonic == "CppCompile" and CcInfo in target:
        return depset(transitive = [action.inputs, target[CcInfo].compilation_context.headers])
    return action.inputs

def _replay_aspect_impl(target, ctx):
    """Collects the spawn actions of target and its deps."""
    records = []
    for action in target.actions:
        if action.argv == None:
            continue
        action_inputs = _action_inputs(target, action)
        inputs = action_inputs.to_list()
        trees = [runfiles_path(ctx.workspace_name, f.short_path)[:-len(".runfiles")] for f in inputs if _is_runfiles_tree(f)]
        inputs = [f for f in inputs if not _is_runfiles_tree(f)]
        outputs = action.outputs.to_list()
        records.append(struct(
            files = depset(inputs + [f for f in outputs if not f.is_directory]),
            mnemonic = action.mnemonic,
            record = json.encode({
                "argv": action.argv,
                "env": action.env,
                "inputs": [[f.path, runfiles_path(ctx.workspace_name, f.short_path), f.is_directory] for f in inputs],
                "label": str(target.label),
                "mnemonic": action.mnemonic,
                "outputs": [[f.path, f.is_directory] for f in outputs],
                "param_file": _PARAM_FILES.get(action.mnemonic),
                "runfiles_trees": trees,
            }),
        ))
    deps = []
    for attr in _EDGES:
        value = getattr(ctx.rule.attr, attr, None)
        for dep in value if type(value) == "list" else [value]:
            if dep != None and _ReplayInfo in dep:
                deps.append(dep[_ReplayInfo])
    return [_ReplayInfo(
        actions = depset(records, transitive = [dep.actions for dep in deps]),
    )]

_replay_aspect = aspect(
    implementation = _replay_aspect_impl,
    doc = "Collects the spawn actions of a target and its deps.",
    attr_aspects = _EDGES,
)

def _skip_reason(record, tools, relocated):
    """Returns why the action cannot be replayed, or an empty string."""
    if any([tree not in tools for tree in record["runfiles_trees"]]):
        return "runfiles tree of a tool missing from tools"
    if not relocated and any([out[1] for out in record["outputs"]]):
        return "tree artifact output"
    return ""

def _action_replay_impl(ctx):
    """Writes the replay manifest and carries every action input and output."""
    collected = [
        action
        for action in depset(transitive = [target[_ReplayInfo].actions for target in ctx.attr.targets]).to_list()
        if not ctx.attr.mnemonics or action.mnemonic in ctx.attr.mnemonics
    ]
    tools = {}
    tool_runfiles = [ctx.runfiles()]
    for tool in ctx.attr.tools:
        executable = tool[DefaultInfo].files_to_run.executable
        runfiles = tool[DefaultInfo].default_runfiles
        tools[runfiles_path(ctx.workspace_name, executable.short_path)] = (
            [runfiles_path(ctx.workspace_name, f.short_path) for f in runfiles.files.to_list()] +
            [ctx.workspace_name + "/" + link.path for link in runfiles.symlinks.to_list()] +
            [link.path for link in runfiles.root_symlinks.to_list()]
        )
        tool_runfiles.append(runfiles)
    replay = []
    skipped = []
    for action in collected:
        record = json.decode(action.record)
        reason = _skip_reason(record, tools, ctx.attr.relocated)
        if reason:
            skipped.append({"label": record["label"], "mnemonic": record["mnemonic"], "output": record["outputs"][0][0] if record["outputs"] else "", "reason": reason})
        else:
            replay.append(record)
    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(manifest, json.encode({
        "actions": replay,
        "relocated": ctx.attr.relocated,
        "skipped": skipped,
        "staged": ctx.workspace_name + "/" + _STAGED,
        "tools": tools,
    }))
    staged = {_STAGED + "/" + f.path: f for f in depset(transitive = [action.files for action in collected]).to_list()}
    return [DefaultInfo(
        files = depset([manifest]),
        runfiles = ctx.runfiles(files = [manifest], symlinks = staged).merge_all(tool_runfiles),
    )]

_action_replay = rule(
    implementation = _action_replay_impl,
    doc = "Writes the spawn actions of targets and their deps to a replay manifest.",
    attrs = {
        "mnemonics": attr.string_list(
            doc = "Mnemonics of the actions to replay, every action when empty.",
        ),
        "targets": attr.label_list(
            aspects = [_replay_aspect],
            cfg = no_coverage_transition,
            mandatory = True,
            doc = "Targets whose spawn actions are replayed, built without coverage because gcov objects embed the absolute path of their .gcda file.",
        ),
        "relocated": attr.bool(
            doc = "Replay each action twice, the second time with its external repositories copied to another directory, and compare the two runs instead of the outputs Bazel wrote.",
        ),
        "tools": attr.label_list(
            cfg = "exec",
            doc = "Executables whose runfiles trees the replayed actions read.",
        ),
    },
)

def action_replay_test(name, targets, mnemonics = [], relocated = False, tools = [], size = "small", **kwargs):
    """Replays the spawn actions of targets, or only those with one of the mnemonics, once and fails when an output differs from the one Bazel wrote, or with relocated from a replay with the external repositories elsewhere."""
    _action_replay(
        name = name + "_actions",
        testonly = True,
        mnemonics = mnemonics,
        targets = targets,
        tools = tools,
        relocated = relocated,
    )
    rust_test(
        name = name,
        size = size,
        crate = Label("//tools/testing:action_replay_test_crate"),
        data = [":" + name + "_actions"],
        env = {"DX_REPLAY_MANIFEST": "$(rootpath :%s_actions)" % name},
        deps = [
            Label("//cli/os_sys_core:dx_os_sys_core"),
            Label("//cli/process_core:dx_process_core"),
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//cli/test_wait:dx_test_wait"),
            Label("//tools/testing:dx_testing"),
            Label("@dx_crates//serde_json"),
        ] + select({
            Label("@platforms//os:macos"): [Label("//apple/private/tools/ops")],
            "//conditions:default": [],
        }),
        **kwargs,
    )
