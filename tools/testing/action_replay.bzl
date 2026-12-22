"""A test that replays the spawn actions of targets once and compares their outputs with the ones Bazel wrote."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "runfiles_path")
load("//rust:defs.bzl", "rust_test")

visibility("private")

ReplayInfo = provider(
    doc = "Spawn actions an aspect collected.",
    fields = {
        "actions": "Depset of structs of an action's mnemonic, its JSON record and the depset of files it reads and writes.",
        "tool_runfiles": "Runfiles of the executables in the attributes of the visited rules whose runfiles trees an action reads.",
        "tools": "Depset of structs of the runfiles path of such an executable and the tuple of runfiles paths in its tree.",
    },
)

_PARAM_FILES = {
    "CargoBuildScriptRun": {"head": "options", "prefix": "--cargo_manifest_args=@", "tail": 0},
    "JavaDeployJar": {"head": 0, "prefix": "@", "tail": 0},
    "JavaLauncherMaker": {"head": 1, "prefix": "", "tail": 1},
}

_EDGES = ["actual", "binary", "data", "deps", "embed", "exports", "implementation_deps", "runtime_deps", "srcs", "upstream"]

STAGED = "_replay_files"

def _param_file(action):
    """Returns how Bazel splits the arguments of action around its param file, or None."""
    spec = _PARAM_FILES.get(action.mnemonic)
    if spec == None or spec["head"] != "options":
        return spec
    values = [i for i, arg in enumerate(action.argv[1:]) if not arg.startswith("--")]
    return dict(spec, head = values[0] if values else len(action.argv) - 1)

def _is_runfiles_tree(file):
    """Returns whether file is the runfiles tree of a tool."""
    return not file.is_source and file.path.endswith(".runfiles")

def _action_inputs(target, action):
    """Returns the inputs of action, with the headers a C++ compile discovers only when it runs."""
    if action.mnemonic == "CppCompile" and CcInfo in target:
        return depset(transitive = [action.inputs, target[CcInfo].compilation_context.headers])
    return action.inputs

def replay_tool(ctx, tool):
    """Returns the struct of ReplayInfo.tools for the executable of the target tool."""
    runfiles = tool[DefaultInfo].default_runfiles
    return struct(
        name = runfiles_path(ctx.workspace_name, tool[DefaultInfo].files_to_run.executable.short_path),
        paths = tuple(
            [runfiles_path(ctx.workspace_name, f.short_path) for f in runfiles.files.to_list()] +
            [ctx.workspace_name + "/" + link.path for link in runfiles.symlinks.to_list()] +
            [link.path for link in runfiles.root_symlinks.to_list()],
        ),
    )

def _targets(value):
    """Returns the targets in the value of a label or label list attribute."""
    return [item for item in (value if type(value) == "list" else [value]) if type(item) == "Target"]

def _rule_tools(ctx, trees):
    """Returns the targets in the attributes of the visited rule whose executables have one of the runfiles trees."""
    tools = {}
    for attr in dir(ctx.rule.attr) if trees else []:
        for tool in _targets(getattr(ctx.rule.attr, attr)):
            files_to_run = tool[DefaultInfo].files_to_run if DefaultInfo in tool else None
            if files_to_run and files_to_run.executable:
                name = runfiles_path(ctx.workspace_name, files_to_run.executable.short_path)
                if name in trees:
                    tools[name] = tool
    return tools.values()

def _replay_aspect_impl(target, ctx):
    """Collects the spawn actions of target and its deps."""
    records = []
    read_trees = {}
    for action in target.actions:
        if action.argv == None:
            continue
        action_inputs = _action_inputs(target, action)
        inputs = action_inputs.to_list()
        trees = [runfiles_path(ctx.workspace_name, f.short_path)[:-len(".runfiles")] for f in inputs if _is_runfiles_tree(f)]
        inputs = [f for f in inputs if not _is_runfiles_tree(f)]
        read_trees.update({tree: True for tree in trees})
        outputs = action.outputs.to_list()
        records.append(struct(
            files = depset(inputs + outputs),
            mnemonic = action.mnemonic,
            record = json.encode({
                "argv": action.argv,
                "env": action.env,
                "inputs": [[f.path, runfiles_path(ctx.workspace_name, f.short_path), f.is_directory] for f in inputs],
                "label": str(target.label),
                "mnemonic": action.mnemonic,
                "outputs": [[f.path, f.is_directory] for f in outputs],
                "param_file": _param_file(action),
                "runfiles_trees": trees,
            }),
        ))
    deps = []
    for attr in _EDGES:
        for dep in _targets(getattr(ctx.rule.attr, attr, None)):
            if ReplayInfo in dep:
                deps.append(dep[ReplayInfo])
    tools = _rule_tools(ctx, read_trees)
    return [ReplayInfo(
        actions = depset(records, transitive = [dep.actions for dep in deps]),
        tool_runfiles = ctx.runfiles().merge_all([tool[DefaultInfo].default_runfiles for tool in tools] + [dep.tool_runfiles for dep in deps]),
        tools = depset([replay_tool(ctx, tool) for tool in tools], transitive = [dep.tools for dep in deps]),
    )]

replay_aspect = aspect(
    implementation = _replay_aspect_impl,
    doc = "Collects the spawn actions of a target and its deps.",
    attr_aspects = _EDGES,
)

def skip_reason(record, tools):
    """Returns why the action cannot be replayed, or an empty string."""
    if any([tree not in tools for tree in record["runfiles_trees"]]):
        return "runfiles tree of a tool missing from tools"
    return ""

def _action_replay_impl(ctx):
    """Writes the replay manifest and carries every action input and output."""
    collected = [
        action
        for action in depset(transitive = [target[ReplayInfo].actions for target in ctx.attr.targets]).to_list()
        if not ctx.attr.mnemonics or action.mnemonic in ctx.attr.mnemonics
    ]
    infos = [target[ReplayInfo] for target in ctx.attr.targets]
    listed = [replay_tool(ctx, tool) for tool in ctx.attr.tools]
    tools = {tool.name: tool.paths for tool in depset(listed, transitive = [info.tools for info in infos]).to_list()}
    tool_runfiles = [info.tool_runfiles for info in infos] + [tool[DefaultInfo].default_runfiles for tool in ctx.attr.tools]
    replay = []
    skipped = []
    for action in collected:
        record = json.decode(action.record)
        reason = skip_reason(record, tools)
        if reason:
            skipped.append({"label": record["label"], "mnemonic": record["mnemonic"], "output": record["outputs"][0][0] if record["outputs"] else "", "reason": reason})
        else:
            replay.append(record)
    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(manifest, json.encode({
        "actions": replay,
        "relocated": ctx.attr.relocated,
        "skipped": skipped,
        "staged": ctx.workspace_name + "/" + STAGED,
        "tools": tools,
    }))
    staged = {STAGED + "/" + f.path: f for f in depset(transitive = [action.files for action in collected]).to_list()}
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
            aspects = [replay_aspect],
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
        srcs = [Label("//tools/testing:action_replay_test.rs")],
        data = [":" + name + "_actions"],
        env = {"DX_REPLAY_MANIFEST": "$(rootpath :%s_actions)" % name},
        deps = [
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//tools/testing:dx_testing"),
            Label("//tools/testing/action_replay:dx_testing_action_replay"),
            Label("@dx_crates//serde_json"),
        ],
        **kwargs,
    )
