"""A test that replays the spawn actions of targets in two roots and compares their outputs."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//rust:defs.bzl", "rust_test")

_ReplayInfo = provider(
    doc = "Spawn actions an aspect collected.",
    fields = {
        "actions": "Depset of JSON action records.",
        "inputs": "Depset of the files the actions read.",
    },
)

_PARAM_FILES = {
    "JavaDeployJar": {"head": 0, "prefix": "@", "tail": 0},
    "JavaLauncherMaker": {"head": 1, "prefix": "", "tail": 1},
}

_EDGES = ["actual", "deps", "upstream"]

def _rlocation(workspace, file):
    """Returns the runfiles path of file."""
    if file.short_path.startswith("../"):
        return file.short_path[3:]
    return workspace + "/" + file.short_path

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
    files = []
    for action in target.actions:
        if action.argv == None:
            continue
        action_inputs = _action_inputs(target, action)
        inputs = action_inputs.to_list()
        trees = [_rlocation(ctx.workspace_name, f)[:-len(".runfiles")] for f in inputs if _is_runfiles_tree(f)]
        inputs = [f for f in inputs if not _is_runfiles_tree(f)]
        files.append(depset(inputs))
        records.append(json.encode({
            "argv": action.argv,
            "env": action.env,
            "inputs": [[f.path, _rlocation(ctx.workspace_name, f), f.is_directory] for f in inputs],
            "label": str(target.label),
            "mnemonic": action.mnemonic,
            "outputs": [[f.path, f.is_directory] for f in action.outputs.to_list()],
            "param_file": _PARAM_FILES.get(action.mnemonic),
            "runfiles_trees": trees,
        }))
    deps = []
    for attr in _EDGES:
        value = getattr(ctx.rule.attr, attr, None)
        for dep in value if type(value) == "list" else [value]:
            if dep != None and _ReplayInfo in dep:
                deps.append(dep[_ReplayInfo])
    return [_ReplayInfo(
        actions = depset(records, transitive = [dep.actions for dep in deps]),
        inputs = depset(transitive = files + [dep.inputs for dep in deps]),
    )]

_replay_aspect = aspect(
    implementation = _replay_aspect_impl,
    doc = "Collects the spawn actions of a target and its deps.",
    attr_aspects = _EDGES,
)

def _skip_reason(record, owners, tools):
    """Returns why the action cannot be replayed, or an empty string."""
    if any([tree not in tools for tree in record["runfiles_trees"]]):
        return "runfiles tree of a tool missing from tools"
    if any([out[1] for out in record["outputs"]]):
        return "tree artifact output"
    if any([len(owners[item[1]]) > 1 for item in record["inputs"]]):
        return "runfiles path shared by two inputs"
    return ""

def _action_replay_impl(ctx):
    """Writes the replay manifest and carries every action input."""
    records = []
    inputs = []
    for target in ctx.attr.targets:
        records.append(target[_ReplayInfo].actions)
        inputs.append(target[_ReplayInfo].inputs)
    actions = [json.decode(text) for text in depset(transitive = records).to_list()]
    owners = {}
    for record in actions:
        for item in record["inputs"]:
            owners.setdefault(item[1], {})[item[0]] = True
    tools = {}
    tool_runfiles = [ctx.runfiles()]
    for tool in ctx.attr.tools:
        executable = tool[DefaultInfo].files_to_run.executable
        runfiles = tool[DefaultInfo].default_runfiles
        tools[_rlocation(ctx.workspace_name, executable)] = (
            [_rlocation(ctx.workspace_name, f) for f in runfiles.files.to_list()] +
            [ctx.workspace_name + "/" + link.path for link in runfiles.symlinks.to_list()] +
            [link.path for link in runfiles.root_symlinks.to_list()]
        )
        tool_runfiles.append(runfiles)
    replay = []
    skipped = []
    for record in actions:
        reason = _skip_reason(record, owners, tools)
        if reason:
            skipped.append({"label": record["label"], "mnemonic": record["mnemonic"], "output": record["outputs"][0][0] if record["outputs"] else "", "reason": reason})
        else:
            replay.append(record)
    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(manifest, json.encode({"actions": replay, "skipped": skipped, "tools": tools}))
    return [DefaultInfo(
        files = depset([manifest]),
        runfiles = ctx.runfiles(files = [manifest], transitive_files = depset(transitive = inputs)).merge_all(tool_runfiles),
    )]

_action_replay = rule(
    implementation = _action_replay_impl,
    doc = "Writes the spawn actions of targets and their deps to a replay manifest.",
    attrs = {
        "targets": attr.label_list(
            aspects = [_replay_aspect],
            mandatory = True,
            doc = "Targets whose spawn actions are replayed.",
        ),
        "tools": attr.label_list(
            cfg = "exec",
            doc = "Executables whose runfiles trees the replayed actions read.",
        ),
    },
)

def action_replay_test(name, targets, tools = [], size = "small", **kwargs):
    """Replays the spawn actions of targets in two roots and fails when an output differs."""
    _action_replay(
        name = name + "_actions",
        testonly = True,
        targets = targets,
        tools = tools,
    )
    rust_test(
        name = name,
        size = size,
        srcs = [Label("//tools/testing:action_replay_test.rs")],
        data = [":" + name + "_actions"],
        env = {"DX_REPLAY_MANIFEST": "$(rootpath :%s_actions)" % name},
        deps = [
            Label("//cli/process_core:dx_process_core"),
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//tools/testing:dx_testing"),
            Label("@dx_crates//serde_json"),
        ],
        **kwargs
    )
