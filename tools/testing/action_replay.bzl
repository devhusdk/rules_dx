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
        tree = any([_is_runfiles_tree(f) for f in inputs])
        if tree:
            inputs = []
        else:
            files.append(action_inputs)
        records.append(json.encode({
            "argv": action.argv,
            "env": action.env,
            "inputs": [[f.path, _rlocation(ctx.workspace_name, f), f.is_directory] for f in inputs],
            "label": str(target.label),
            "mnemonic": action.mnemonic,
            "outputs": [[f.path, f.is_directory] for f in action.outputs.to_list()],
            "runfiles_tree": tree,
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

def _skip_reason(record, owners):
    """Returns why the action cannot be replayed, or an empty string."""
    if record["runfiles_tree"]:
        return "runfiles tree input"
    if any([out[1] for out in record["outputs"]]):
        return "tree artifact output"
    if any([arg.startswith("@") or arg.startswith("--flagfile=") for arg in record["argv"]]):
        return "param file"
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
    replay = []
    skipped = []
    for record in actions:
        reason = _skip_reason(record, owners)
        if reason:
            skipped.append({"label": record["label"], "mnemonic": record["mnemonic"], "output": record["outputs"][0][0] if record["outputs"] else "", "reason": reason})
        else:
            replay.append(record)
    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(manifest, json.encode({"actions": replay, "skipped": skipped}))
    return [DefaultInfo(
        files = depset([manifest]),
        runfiles = ctx.runfiles(files = [manifest], transitive_files = depset(transitive = inputs)),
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
    },
)

def action_replay_test(name, targets, size = "small", **kwargs):
    """Replays the spawn actions of targets in two roots and fails when an output differs."""
    _action_replay(
        name = name + "_actions",
        testonly = True,
        targets = targets,
    )
    rust_test(
        name = name,
        size = size,
        srcs = [Label("//tools/testing:action_replay_test.rs")],
        data = [":" + name + "_actions"],
        env = {"DX_REPLAY_MANIFEST": "$(rootpath :%s_actions)" % name},
        deps = [
            Label("//cli/process_core:dx_process_core"),
            Label("//tools/testing:dx_testing"),
            Label("@dx_crates//serde_json"),
        ],
        **kwargs
    )
