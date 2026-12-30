"""Digests every action a target's build runs and every file those actions read, without running the build."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

visibility("private")

_ActionsInfo = provider(
    doc = "Actions of a target and of everything it depends on.",
    fields = {"actions": "Depset of struct(action, shell_env, declared): an action, the default shell environment of its configuration, which --action_env and --host_action_env set and action.env leaves out, and the files its rule declares to the C++ compiler.", "links": "Depset of the runfiles paths that rules chose by name, which actions only spell out after their files are built."},
)

_DISCOVERING = ["CppCompile"]

_D_TOOLCHAIN = Label("//d:toolchain_type")

_LAUNCHERS = [
    Label("//cli/launcher:exec_launcher"),
    Label("//cli/launcher:exec_launcher_upstream"),
]

_DECLARING_ATTRS = ["additional_compiler_inputs", "hdrs", "srcs", "textual_hdrs"]

def _declared(target, ctx):
    compiled_against = [target] + getattr(ctx.rule.attr, "implementation_deps", [])
    headers = [dep[CcInfo].compilation_context.headers for dep in compiled_against if CcInfo in dep]
    return depset(
        [file for name in _DECLARING_ATTRS for file in getattr(ctx.rule.files, name, [])],
        transitive = headers,
    )

def _actions_aspect_impl(target, ctx):
    deps = [ctx.rule.toolchains[_D_TOOLCHAIN]] if _D_TOOLCHAIN in ctx.rule.toolchains else []
    for name in dir(ctx.rule.attr):
        value = getattr(ctx.rule.attr, name)
        candidates = value if type(value) == "list" else value.keys() if type(value) == "dict" else [value]
        deps.extend([dep for dep in candidates if type(dep) == "Target"])
    infos = [dep[_ActionsInfo] for dep in deps if _ActionsInfo in dep]
    transitive = [info.actions for info in infos]
    links = [info.links for info in infos]
    shell_env = json.encode(ctx.configuration.default_shell_env)
    declared = _declared(target, ctx)
    own = [struct(action = action, shell_env = shell_env, declared = declared) for action in target.actions]
    runfiles = target[DefaultInfo].default_runfiles if DefaultInfo in target else None
    named = [
        "link {} {} {}".format(kind, json.encode(link.path), json.encode(link.target_file.path))
        for kind, group in [("symlink", runfiles.symlinks), ("root_symlink", runfiles.root_symlinks)]
        for link in group.to_list()
    ] if runfiles else []
    return [_ActionsInfo(
        actions = depset(own, transitive = transitive),
        links = depset(named, transitive = links),
    )]

_actions_aspect = aspect(
    implementation = _actions_aspect_impl,
    attr_aspects = ["*"],
    toolchains_aspects = [str(_D_TOOLCHAIN)],
)

_optimized = transition(
    implementation = lambda _settings, _attr: {"//command_line_option:compilation_mode": "opt"},
    inputs = [],
    outputs = ["//command_line_option:compilation_mode"],
)

_LAYOUT_ONLY = ["ExecutableSymlink", "Middleman", "RunfilesTree", "SourceSymlinkManifest", "Symlink", "SymlinkTree"]

def _quoted(value):
    return json.encode(value)

def _input(file):
    return "input " + json.encode(file.path)

def _output(file):
    return "output " + json.encode(file.path)

def _is_opaque(action):
    return action.mnemonic not in _LAYOUT_ONLY and action.argv == None and action.content == None and action.substitutions == None

def _under(file, directories):
    parts = file.path.split("/")
    for end in range(1, len(parts)):
        if "/".join(parts[:end]) in directories:
            return True
    return False

def _include_directories(argv):
    directories = {}
    for flag, value in zip([""] + argv, argv):
        if flag == "-isystem":
            directories[value] = True
        elif value.startswith("-resource-dir="):
            directories[value.removeprefix("-resource-dir=")] = True
    return directories

def _inputs(entry):
    inputs = entry.action.inputs.to_list()
    if entry.action.mnemonic not in _DISCOVERING:
        return inputs
    declared = {file: True for file in entry.declared.to_list()}
    directories = _include_directories(entry.action.argv)
    directories.update({file.path: True for file in inputs})
    mandatory = [file for file in inputs if file not in declared and not _under(file, directories)]
    return sorted(mandatory + declared.keys(), key = lambda file: file.path)

def _producing(actions, shipped):
    made = {}
    entries = {}
    for entry in actions:
        entries[entry.action] = entry
        for file in entry.action.outputs.to_list():
            made[file] = entry.action
    kept = {}
    seen = {shipped: True}
    frontier = [shipped]
    inputs = {}
    for _ in range(len(actions) + 1):
        following = []
        for file in frontier:
            action = made.get(file)
            if action == None or action in kept:
                continue
            kept[action] = True
            inputs[action] = _inputs(entries[action])
            for read in inputs[action]:
                if read not in seen and read.owner not in _LAUNCHERS:
                    seen[read] = True
                    following.append(read)
        frontier = following
        if not frontier:
            break
    return [struct(action = action, shell_env = entries[action].shell_env, inputs = inputs[action]) for action in kept], made, seen.keys()

def _impl(ctx):
    shipped = [f for f in ctx.files.target if f.basename == ctx.attr.asset]
    if len(shipped) != 1:
        fail("{} must build one file named {}, not {}".format(ctx.attr.target.label, ctx.attr.asset, shipped))
    actions, made, read = _producing(ctx.attr.target[_ActionsInfo].actions.to_list(), shipped[0])
    hashed = [file for file in read if file != shipped[0] and (file.is_source or file not in made)]
    for entry in actions:
        action = entry.action
        if _is_opaque(action):
            hashed.extend(action.outputs.to_list())

    manifest = ctx.actions.args()
    manifest.set_param_file_format("multiline")
    for entry in actions:
        action = entry.action
        manifest.add("action " + json.encode(action.mnemonic))
        manifest.add("shell_env " + entry.shell_env)
        manifest.add_all(action.argv or [], map_each = _quoted, format_each = "argv %s")
        manifest.add("env " + json.encode(action.env or {}))
        manifest.add("content " + json.encode(None if action.mnemonic in _LAYOUT_ONLY else action.content))
        manifest.add("substitutions " + json.encode(action.substitutions))
        manifest.add_all(entry.inputs, map_each = _input, expand_directories = False)
        manifest.add_all(action.outputs, map_each = _output, expand_directories = False)
    manifest.add_all(ctx.attr.target[_ActionsInfo].links)
    manifest.add_all(hashed, format_each = "file %s", expand_directories = False)

    listing = ctx.actions.declare_file(ctx.attr.asset + ".manifest")
    ctx.actions.write(listing, manifest)
    digest = ctx.actions.declare_file(ctx.attr.asset + ".fingerprint")
    ctx.actions.run(
        executable = ctx.executable._digest,
        arguments = [listing.path, digest.path],
        inputs = depset([listing] + hashed),
        outputs = [digest],
        mnemonic = "Fingerprint",
        progress_message = "Fingerprinting the build inputs of %{label}",
    )
    return [
        DefaultInfo(files = depset([digest])),
        OutputGroupInfo(manifest = depset([listing]), hashed = depset(hashed)),
    ]

fingerprint = rule(
    implementation = _impl,
    doc = "Writes <asset>.fingerprint, one SHA-256 over every action that leads to the file asset of target and the content of every file they read, except the launcher that starts a tool from its descriptor.",
    attrs = {
        "asset": attr.string(mandatory = True, doc = "Name of the file of target to fingerprint."),
        "target": attr.label(mandatory = True, aspects = [_actions_aspect], doc = "Build to fingerprint."),
        "_digest": attr.label(default = ":fingerprint_digest", cfg = _optimized, executable = True),
    },
)
