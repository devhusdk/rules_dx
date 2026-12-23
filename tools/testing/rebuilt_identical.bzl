"""A test that builds targets in their own configuration and in one with another time zone, replays the actions both builds share, and compares the bytes of the outputs."""

load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")
load(":action_replay.bzl", "ReplayInfo", "STAGED", "replay_aspect", "skip_reason")

visibility(["//core/...", "//d/...", "//elixir/...", "//erlang/...", "//fortran/...", "//fsharp/...", "//julia/...", "//ocaml/...", "//ruby/...", "//rust/...", "//tools/...", "//zig/..."])

_ACTION_ENV = "//command_line_option:action_env"

_HOST_ACTION_ENV = "//command_line_option:host_action_env"

_VARIANTS = {"first": [], "second": ["TZ=America/New_York"]}

def _split_impl(settings, attr):
    uncovered = coverage_settings(settings)
    return {
        variant: uncovered | {
            _ACTION_ENV: settings[_ACTION_ENV] + env,
            _HOST_ACTION_ENV: settings[_HOST_ACTION_ENV] + (env if attr.in_exec else []),
        }
        for variant, env in _VARIANTS.items()
    }

_split = transition(
    implementation = _split_impl,
    inputs = [_ACTION_ENV, _HOST_ACTION_ENV] + COVERAGE_SETTINGS,
    outputs = [_ACTION_ENV, _HOST_ACTION_ENV] + COVERAGE_SETTINGS,
)

_MAX_LINKS = 32

_MAX_DEPTH = 10000

def _name(file):
    """Returns the path of file without its configuration directory."""
    return file.path.split("/", 3)[-1] if file.path.startswith("bazel-out/") else file.path

def _identity(action):
    """Returns what the same action of the other build has in common with action."""
    return (action.label, action.mnemonic, _name(action.outputs[0]))

def _default_files(targets):
    """Returns the default outputs of targets."""
    return depset(transitive = [target[DefaultInfo].files for target in targets]).to_list()

def _outputs(files):
    """Returns files in the form an action record lists its outputs."""
    return {"outputs": [[f.path, f.is_directory] for f in files]}

def _build(label, mnemonic, first, second, action = None):
    """Returns the manifest entry that compares the files of both builds, and replays action when both share it."""
    return {
        "action": action,
        "first": _outputs(first),
        "label": label,
        "mnemonic": mnemonic,
        "second": _outputs(second),
    }

def _producers(actions):
    """Returns the action that writes each output path."""
    return {f.path: action for action in actions for f in action.outputs}

def _wanted(files, spawned, direct):
    """Returns the output paths of spawn actions that files come from, the direct actions between them, and the files no visited action writes."""
    spawn_paths = {}
    links = {}
    unknown = {}
    pending = files
    for _ in range(_MAX_LINKS):
        found = []
        for f in pending:
            if f.is_source or f.path in spawn_paths or f.path in links:
                continue
            if f.path in spawned:
                spawn_paths[f.path] = True
            elif f.path in direct:
                links[f.path] = f
                found += direct[f.path].inputs.to_list()
            else:
                unknown[f.path] = True
        pending = found
    return spawn_paths, links, list(unknown) + [f.path for f in pending if not f.is_source and f.path not in spawn_paths and f.path not in links]

def _needed(files, spawned, direct):
    """Returns the generated files that files are made from, files included, and those no visited action writes."""
    seen = {}
    unwritten = []
    pending = files
    for _ in range(_MAX_DEPTH):
        if not pending:
            break
        inputs = {}
        for f in pending:
            if f.is_source or f.path in seen:
                continue
            seen[f.path] = True
            if f.path in spawned:
                action = spawned[f.path]
                inputs[action.outputs[0].path] = action.files
            elif f.path in direct:
                inputs[f.path] = direct[f.path].inputs
            else:
                unwritten.append(f)
        pending = depset(transitive = inputs.values()).to_list()
    return seen, unwritten

def _compared_actions(variants):
    """Returns the manifest entries of the actions of both variants, the files they need and the problems that leave an output without a second build."""
    problems = []
    first, second = [
        struct(
            actions = depset(transitive = [target[ReplayInfo].actions for target in targets]).to_list(),
            direct = _producers(depset(transitive = [target[ReplayInfo].direct for target in targets]).to_list()),
            files = _default_files(targets),
            tools = {tool.name: tool.paths for target in targets for tool in target[ReplayInfo].tools.to_list()},
        )
        for targets in variants
    ]
    repositories = {target.label.repo_name: True for target in variants[0]} | {"": True}
    wanted, links, unknown = _wanted(first.files, _producers(first.actions), first.direct)
    needed, unwritten = _needed(first.files, _producers(first.actions), first.direct)
    second_needed, _ = _needed(second.files, _producers(second.actions), second.direct)
    visited = {action.label: True for action in first.actions}
    unknown += [f.path for f in unwritten if str(f.owner) in visited and f.path not in second_needed]
    problems += ["no visited target writes %s" % path for path in {path: True for path in unknown}]
    second_paths = {f.path: True for action in second.actions for f in action.outputs}
    second_actions = {_identity(action): action for action in second.actions}
    builds = []
    staged = []
    kept = {}
    for action in first.actions:
        if not any([f.path in needed for f in action.outputs]):
            continue
        name = "%s %s" % (action.label, action.mnemonic)
        required = any([f.path in wanted for f in action.outputs])
        if action.outputs[0].path in second_paths:
            if required:
                problems.append("both builds use one output of %s: %s" % (name, action.outputs[0].path))
            continue
        if not required and action.repository not in repositories:
            continue
        identity = _identity(action)
        if identity in kept:
            continue
        kept[identity] = True
        other = second_actions.get(identity)
        if other == None:
            problems.append("only the first build has %s: %s" % (name, _name(action.outputs[0])))
            continue
        record = json.decode(action.record)
        other_record = json.decode(other.record)
        replayed = record["argv"] == other_record["argv"] and record["env"] == other_record["env"]
        reason = skip_reason(record, first.tools) if replayed else ""
        if reason:
            problems.append("both builds share %s, and it cannot be replayed: %s" % (name, reason))
            continue
        staged += [action.files if replayed else depset(action.outputs), depset(other.outputs)]
        builds.append(_build(action.label, action.mnemonic, action.outputs, other.outputs, record if replayed else None))
    if not builds and not problems:
        problems.append("the targets have no spawn action to build twice")
    first_paths = {f.path: True for action in first.actions for f in action.outputs}
    for action in second.actions:
        if action.repository in repositories and any([f.path in second_needed for f in action.outputs]) and action.outputs[0].path not in first_paths and _identity(action) not in kept:
            problems.append("only the second build has %s %s: %s" % (action.label, action.mnemonic, _name(action.outputs[0])))
    second_links = {_name(f): f for action in second.direct.values() for f in action.outputs}
    for path, link in links.items():
        action = first.direct[path]
        other = second_links.get(_name(link))
        if other == None or other.path == path:
            problems.append("only one build has %s %s: %s" % (action.label, action.mnemonic, path))
            continue
        staged.append(depset([link, other]))
        builds.append(_build(action.label, action.mnemonic, [link], [other]))
    return struct(builds = builds, problems = problems, staged = staged, tools = first.tools)

def _compared_files(label, variants):
    """Returns the manifest entry of the default outputs of both variants, whose exec configurations differ."""
    first, second = [_default_files(targets) for targets in variants]
    return struct(
        builds = [_build(str(label), "output", first, second)],
        problems = [] if first else ["the targets have no output files"],
        staged = [depset(first + second)],
        tools = {},
    )

def _impl(ctx):
    variants = [ctx.split_attr.targets[variant] for variant in _VARIANTS]
    compared = _compared_files(ctx.label, variants) if ctx.attr.in_exec else _compared_actions(variants)
    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(manifest, json.encode({
        "builds": compared.builds,
        "problems": compared.problems,
        "staged": ctx.workspace_name + "/" + STAGED,
        "tools": compared.tools,
    }))
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = ctx.executable._check, is_executable = True)
    runfiles = ctx.runfiles(
        files = [manifest],
        symlinks = {STAGED + "/" + f.path: f for f in depset(transitive = compared.staged).to_list()},
    ).merge_all([ctx.attr._check[0][DefaultInfo].default_runfiles] + [target[ReplayInfo].tool_runfiles for target in variants[0] if compared.tools])
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        OutputGroupInfo(rebuilt_identical_manifest = depset([manifest])),
        RunEnvironmentInfo({"DX_REBUILT_IDENTICAL_MANIFEST": rlocation_path(ctx, manifest)}),
    ]

rebuilt_identical_test = rule(
    implementation = _impl,
    doc = "Builds targets a second time in another output tree, replays each action whose key both builds share, and fails when an output differs or an action ran only once.",
    test = True,
    attrs = {
        "in_exec": attr.bool(doc = "Vary the exec configuration too, for targets that build their outputs in one, like a prebuilt recipe, and compare only the default outputs."),
        "targets": attr.label_list(
            allow_empty = False,
            aspects = [replay_aspect],
            cfg = _split,
            mandatory = True,
            doc = "Targets whose outputs must not depend on where or when they are built.",
        ),
        "_check": attr.label(
            default = "//tools/testing:rebuilt_identical_check",
            executable = True,
            cfg = no_coverage_transition,
            doc = "Compares the outputs of both builds.",
        ),
        "_windows_os": windows_os_attr(),
    },
)
