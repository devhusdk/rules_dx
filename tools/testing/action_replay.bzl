"""A test that replays the spawn actions of targets once and compares their outputs with the ones Bazel wrote."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cc/private/toolchain:compile_env.bzl", "cl_compile_env")
load("//config:optional_cc.bzl", "OPTIONAL_CC_TOOLCHAINS")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "runfiles_path")
load("//core/codegen:schema.bzl", "SchemaCcInfo")
load("//core/codegen:schema_java.bzl", "SchemaJavaInfo")
load("//core/quality:quality_tool.bzl", "DxQualityToolInfo")
load("//rust:defs.bzl", "rust_test")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo")

visibility(["//core/env/private/proto", "//core/quality/testdata", "//dotnet/tests", "//erlang/tests", "//python/tests", "//rust/tests", "//tools/testing"])

ReplayInfo = provider(
    doc = "Spawn actions an aspect collected.",
    fields = {
        "actions": "Depset of structs of a spawn action, the label of its target, its mnemonic, its output files, the depset of its inputs, the variables its environment leaves out and whether Bazel maps its paths.",
        "direct": "Depset of structs of the label, mnemonic, input depset and output files of an action Bazel runs itself, like a symlink.",
        "tool_runfiles": "Runfiles of the executables in the attributes of the visited rules whose runfiles trees an action reads.",
        "tools": "Depset of structs of the runfiles path of such an executable and the tuple of the runfiles paths in its tree, each with whether it is a link Bazel does not resolve.",
    },
)

AspectReplayInfo = provider(
    doc = "The actions of an aspect that a rule applies to its deps, which no other aspect sees.",
    fields = {"replay": "ReplayInfo of an aspect from replay_aspect_requiring."},
)

_PathMappingInfo = provider(
    doc = "Whether a configuration turns path mapping on.",
    fields = {"enabled": "Bool."},
)

path_mapping_mode = rule(
    implementation = lambda ctx: [_PathMappingInfo(enabled = ctx.attr.enabled)],
    doc = "Tells the replay aspects whether the configuration of the visited target turns path mapping on.",
    attrs = {"enabled": attr.bool(mandatory = True, doc = "Whether --experimental_output_paths is strip.")},
)

_REPLAY_ASPECT_ATTRS = {
    "_path_mapping": attr.label(default = Label("//tools/testing:path_mapping_mode"), providers = [_PathMappingInfo], doc = "The path mapping mode."),
}

_JSON_CONFIG = {"head": "--config", "prefix": "", "size": 1}

_PROGRAM_ASSETS = {"prefix": "--program-assets=", "start": "--format", "tail": 0}

_PARAM_FILES = {
    "CargoBuildScriptRun": {"head": "options", "prefix": "--cargo_manifest_args=@", "tail": 0},
    "CopyToDirectory": {"head": 0, "prefix": "@", "tail": 0},
    "CSharpCompile": {"head": "/csc.dll", "prefix": "@", "tail": 0},
    "DartEntryKernel": {"head": 3, "prefix": "@", "tail": 0},
    "DartLinkKernel": {"head": 1, "prefix": "@", "tail": 0},
    "DartModule": {"head": 3, "prefix": "@", "tail": 0},
    "FSharpCompile": {"head": "/fsc.dll", "prefix": "@", "tail": 0},
    "FSharpFsc": {"head": "/fsc.dll", "prefix": "@", "tail": 0},
    "FlutterAndroidNativeLibs": _PROGRAM_ASSETS,
    "FlutterAssetBundle": _JSON_CONFIG,
    "FlutterIOSDroppedFrameworks": _PROGRAM_ASSETS,
    "FlutterNativeAssetsManifest": _PROGRAM_ASSETS,
    "FlutterNotices": _JSON_CONFIG,
    "FlutterWebBundle": _JSON_CONFIG,
    "FlutterWebExtract": _JSON_CONFIG,
    "FlutterWebTemplate": _JSON_CONFIG,
    "JavaDeployJar": {"head": 0, "prefix": "@", "tail": 0},
    "JavaLauncherMaker": {"head": 1, "prefix": "", "tail": 1},
    "JuliaPrecompile": {"head": "--manifest", "prefix": "", "tail": 0},
}

_EDGES = [
    "actual",
    "binary",
    "build_script",
    "data",
    "dep",
    "deps",
    "dist",
    "embed",
    "exports",
    "implementation_deps",
    "library",
    "runtime_deps",
    "srcs",
    "target",
    "upstream",
]

_ALL = ["*"]

STAGED = "_replay_files"

def _param_file(action):
    """Returns how Bazel splits the arguments of action around its param file, or None."""
    if action.argv[0].split("/")[-1].removesuffix(".exe") == "jvm_host":
        return {"head": 1, "prefix": "@", "tail": 0}
    if action.argv[0].split("/")[-1] == "cl.bat":
        return {"head": 0, "path": action.outputs.to_list()[0].path + ".params", "prefix": "@", "quoted": True, "tail": 0}
    spec = _PARAM_FILES.get(action.mnemonic)
    if spec == None or type(spec.get("head")) == "int":
        return spec
    args = action.argv[1:]
    if "start" in spec:
        heads = [i for i, arg in enumerate(args) if arg == spec["start"]]
    elif spec["head"] == "options":
        heads = [i for i, arg in enumerate(args) if not arg.startswith("--")] + [len(args)]
    else:
        heads = [i + 1 for i, arg in enumerate(args) if arg.endswith(spec["head"])]
    tail = len(args) - heads[0] - spec["size"] if "size" in spec else spec["tail"]
    return dict(spec, head = heads[0], tail = tail)

def _is_runfiles_tree(file):
    """Returns whether file is the runfiles tree of a tool."""
    return not file.is_source and file.path.endswith(".runfiles")

def _runfiles_trees(ctx, inputs):
    """Returns the runfiles paths of the executables whose runfiles trees are among inputs."""
    return [runfiles_path(ctx.workspace_name, f.short_path)[:-len(".runfiles")] for f in inputs if _is_runfiles_tree(f)]

def replay_files(collected):
    """Returns the depset of the files that an action of ReplayInfo.actions reads and writes, without runfiles trees."""
    return depset([f for f in collected.inputs.to_list() if not _is_runfiles_tree(f)] + list(collected.outputs))

def replay_record(ctx, collected):
    """Returns the manifest entry of an action of ReplayInfo.actions."""
    action = collected.action
    inputs = collected.inputs.to_list()
    return {
        "argv": action.argv,
        "env": action.env | dict(collected.extra_env),
        "inputs": [[f.path, runfiles_path(ctx.workspace_name, f.short_path), f.is_directory, f.is_symlink] for f in inputs if not _is_runfiles_tree(f)],
        "label": collected.label,
        "maps_paths": collected.maps_paths,
        "mnemonic": collected.mnemonic,
        "outputs": [[f.path, f.is_directory] for f in collected.outputs],
        "param_file": _param_file(action),
        "runfiles_trees": _runfiles_trees(ctx, inputs),
    }

def maps_paths(execution_info):
    """Returns whether Bazel may map the paths of an action with these execution requirements."""
    return (
        ("supports-path-mapping" in execution_info or "supports-heuristic-path-mapping" in execution_info) and
        "local" not in execution_info and
        not ("no-sandbox" in execution_info and "no-remote" in execution_info)
    )

def _action_inputs(target, action):
    """Returns the inputs of action, with the headers a C++ compile discovers only when it runs."""
    cc_info = target[CcInfo] if CcInfo in target else target[SchemaCcInfo].cc_info if SchemaCcInfo in target else None
    if action.mnemonic == "CppCompile" and cc_info:
        return depset(transitive = [action.inputs, cc_info.compilation_context.headers])
    return action.inputs

def replay_tool(ctx, tool):
    """Returns the struct of ReplayInfo.tools for the executable of the target tool."""
    runfiles = tool[DefaultInfo].default_runfiles
    return struct(
        name = runfiles_path(ctx.workspace_name, tool[DefaultInfo].files_to_run.executable.short_path),
        paths = tuple(
            [(runfiles_path(ctx.workspace_name, f.short_path), f.is_symlink) for f in runfiles.files.to_list()] +
            [(ctx.workspace_name + "/" + link.path, False) for link in runfiles.symlinks.to_list()] +
            [(link.path, False) for link in runfiles.root_symlinks.to_list()],
        ),
    )

def _targets(value):
    """Returns the targets in the value of an attribute."""
    items = value if type(value) == "list" else value.keys() + value.values() if type(value) == "dict" else [value]
    return [item for item in items if type(item) == "Target"]

def _rule_tools(ctx, trees):
    """Returns the targets in the attributes of the visited rule whose executables have one of the runfiles trees."""
    tools = {}
    for attr in dir(ctx.rule.attr) if trees else []:
        for dep in _targets(getattr(ctx.rule.attr, attr)):
            tool = dep[DxQualityToolInfo].binary if DxQualityToolInfo in dep else dep
            files_to_run = tool[DefaultInfo].files_to_run if DefaultInfo in tool else None
            if files_to_run and files_to_run.executable:
                name = runfiles_path(ctx.workspace_name, files_to_run.executable.short_path)
                if name in trees:
                    tools[name] = tool
    return tools.values()

def is_exec(path):
    """Returns whether the file at path is built in an exec configuration, as a tool."""
    return path.startswith("bazel-out/") and "exec" in path.split("/")[1].split("-")

def _attr_targets(ctx, edges):
    """Returns the targets in the attributes edges of the visited rule, or in all of them for *."""
    names = dir(ctx.rule.attr) if edges == _ALL else edges
    return [dep for name in names for dep in _targets(getattr(ctx.rule.attr, name, None))]

def _docs_actions(ctx):
    """Returns the actions of the library behind a <name>.docs target, with those of the docs aspect that no other aspect sees."""
    library = getattr(ctx.rule.attr, "_target", None)
    return library.actions if type(library) == "Target" and DocsShardInfo in library else []

def _replay_info(target, ctx, edges, info_of):
    """Returns the ReplayInfo of target and its deps, whose own infos info_of returns."""
    if edges == _ALL and is_exec(ctx.bin_dir.path + "/"):
        return ReplayInfo(actions = depset(), direct = depset(), tool_runfiles = ctx.runfiles(), tools = depset())
    records = []
    direct = []
    read_trees = {}
    for action in target.actions + _docs_actions(ctx):
        if action.argv == None:
            direct.append(struct(
                inputs = action.inputs,
                label = str(target.label),
                mnemonic = action.mnemonic,
                outputs = tuple(action.outputs.to_list()),
            ))
            continue
        action_inputs = _action_inputs(target, action)
        read_trees.update({tree: True for tree in _runfiles_trees(ctx, action_inputs.to_list())})
        records.append(struct(
            action = action,
            extra_env = tuple(cl_compile_env(ctx).items()) if action.mnemonic == "CppCompile" else (),
            inputs = action_inputs,
            label = str(target.label),
            maps_paths = ctx.attr._path_mapping[_PathMappingInfo].enabled and maps_paths(action.execution_info),
            mnemonic = action.mnemonic,
            outputs = tuple(action.outputs.to_list()),
        ))
    deps = [target[AspectReplayInfo].replay] if AspectReplayInfo in target else []
    for dep in _attr_targets(ctx, edges):
        info = info_of(dep)
        if info:
            deps.append(info)
    tools = _rule_tools(ctx, read_trees)
    return ReplayInfo(
        actions = depset(records, transitive = [dep.actions for dep in deps]),
        direct = depset(direct, transitive = [dep.direct for dep in deps]),
        tool_runfiles = ctx.runfiles().merge_all([tool[DefaultInfo].default_runfiles for tool in tools] + [dep.tool_runfiles for dep in deps]),
        tools = depset([replay_tool(ctx, tool) for tool in tools], transitive = [dep.tools for dep in deps]),
    )

def _own_info(dep):
    return dep[ReplayInfo] if ReplayInfo in dep else None

def _replay_aspect_impl(target, ctx):
    return [_replay_info(target, ctx, _EDGES, _own_info)]

def _full_replay_aspect_impl(target, ctx):
    return [_replay_info(target, ctx, _ALL, _own_info)]

def _requiring_aspect_impl(target, ctx):
    return [AspectReplayInfo(replay = _replay_info(target, ctx, _EDGES, lambda dep: dep[AspectReplayInfo].replay if AspectReplayInfo in dep else None))]

_replay_aspect = aspect(
    implementation = _replay_aspect_impl,
    doc = "Collects the spawn actions of a target and its deps.",
    attr_aspects = _EDGES,
    attrs = _REPLAY_ASPECT_ATTRS,
    fragments = ["cpp"],
    toolchains = OPTIONAL_CC_TOOLCHAINS,
)

def _walked(ctx):
    """Returns the attributes of the visited rule to follow: none of lint_hosts, whose crate is configured for every other host."""
    return [] if ctx.rule.qualified_kind.rule_name == "lint_hosts" else dir(ctx.rule.attr)

def full_replay_aspect_requiring(required):
    """Returns an aspect that collects the actions of a target and of everything behind its attributes but the tools, with those of the aspects required."""
    return aspect(
        implementation = _full_replay_aspect_impl,
        doc = "Collects the actions of a target and of everything behind its attributes but the tools.",
        attr_aspects = _walked,
        attrs = _REPLAY_ASPECT_ATTRS,
        fragments = ["cpp"],
        toolchains = OPTIONAL_CC_TOOLCHAINS,
        apply_to_generating_rules = True,
        required_aspect_providers = [[SchemaCcInfo], [SchemaJavaInfo]],
        requires = required,
    )

def replay_aspect_requiring(*required, attr_aspects = _EDGES):
    """Returns an aspect that collects the actions action_replay_test sees and the actions of the aspects required, as the AspectReplayInfo that the rule applying it passes on.

    It takes the required aspects along to the deps in attr_aspects."""
    return aspect(
        implementation = _requiring_aspect_impl,
        doc = "Collects the actions of a target and its deps with those of other aspects.",
        attr_aspects = attr_aspects,
        attrs = _REPLAY_ASPECT_ATTRS,
        fragments = ["cpp"],
        toolchains = OPTIONAL_CC_TOOLCHAINS,
        requires = list(required),
    )

def staged_runfiles(ctx, manifest, files):
    """Returns the runfiles that hold manifest and, for a replay, files. Bazel takes a link whose target it does not resolve only at the path it has in every runfiles tree."""
    return ctx.runfiles(
        files = [manifest] + [f for f in files if f.is_symlink],
        symlinks = {STAGED + "/" + f.path: f for f in files if not f.is_symlink},
    )

def skip_reason(record, tools):
    """Returns why the action cannot be replayed, or an empty string."""
    missing = [tree for tree in record["runfiles_trees"] if tree not in tools]
    return "tools has no " + ", ".join(missing) + ", whose runfiles tree it reads" if missing else ""

def _action_replay_impl(ctx):
    """Writes the replay manifest and carries every action input and output."""
    collected = depset(transitive = [target[ReplayInfo].actions for target in ctx.attr.targets]).to_list()
    infos = [target[ReplayInfo] for target in ctx.attr.targets]
    listed = [replay_tool(ctx, tool) for tool in ctx.attr.tools]
    tools = {tool.name: tool.paths for tool in depset(listed, transitive = [info.tools for info in infos]).to_list()}
    tool_runfiles = [info.tool_runfiles for info in infos] + [tool[DefaultInfo].default_runfiles for tool in ctx.attr.tools]
    replay = []
    skipped = []
    for action in collected:
        record = replay_record(ctx, action)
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
    return [DefaultInfo(
        files = depset([manifest]),
        runfiles = staged_runfiles(ctx, manifest, depset(transitive = [replay_files(action) for action in collected]).to_list()).merge_all(tool_runfiles),
    )]

_action_replay = rule(
    implementation = _action_replay_impl,
    doc = "Writes the spawn actions of targets and their deps to a replay manifest.",
    attrs = {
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

_CPUS = 2

def action_replay_test(name, targets, relocated = False, tools = [], size = "small", shard_count = None, tags = [], **kwargs):
    """Replays the spawn actions of targets once and fails when an output differs from the one Bazel wrote, or with relocated from a replay with the external repositories elsewhere."""
    _action_replay(
        name = name + "_actions",
        testonly = True,
        targets = targets,
        tools = tools,
        relocated = relocated,
    )
    rust_test(
        name = name,
        size = size,
        crate = Label("//tools/testing:action_replay_test_crate"),
        shard_count = shard_count,
        tags = tags + ([] if shard_count else ["cpu:%d" % _CPUS]),
        data = [":" + name + "_actions"],
        env = {"DX_REPLAY_MANIFEST": "$(rootpath :%s_actions)" % name},
        deps = [
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//tools/testing/action_replay:dx_testing_action_replay"),
            Label("//tools/testing/base:dx_testing_base"),
            Label("@dx_crates//serde_json"),
        ],
        **kwargs,
    )
