"""A test that builds targets in their own configuration and in one with another time zone, replays the actions both builds share, and compares the bytes of the outputs."""

load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows", "windows_os_attr")
load("//core:resources.bzl", "dx_test_execution_info")
load("//core:rlocation.bzl", "rlocation_path")
load(":action_replay.bzl", "AspectReplayInfo", "ReplayInfo", "STAGED", "full_replay_aspect", "is_exec", "replay_tool", "skip_reason", "staged_runfiles")

visibility(["//core/...", "//d/...", "//elixir/...", "//erlang/...", "//fortran/...", "//fsharp/...", "//julia/...", "//ocaml/...", "//ruby/...", "//rust/...", "//tools/...", "//zig/..."])

_ACTION_ENV = "//command_line_option:action_env"

_VARIANTS = {"first": [], "second": ["TZ=America/New_York"]}

def _split_impl(settings, _attr):
    uncovered = coverage_settings(settings)
    return {
        variant: uncovered | {_ACTION_ENV: settings[_ACTION_ENV] + env}
        for variant, env in _VARIANTS.items()
    }

_split = transition(
    implementation = _split_impl,
    inputs = [_ACTION_ENV] + COVERAGE_SETTINGS,
    outputs = [_ACTION_ENV] + COVERAGE_SETTINGS,
)

_MAX_DEPTH = 10000

_MAX_CPUS = 4

_TOOLCHAINS = {
    "cc": ["@@%s//" % Label("@llvm").repo_name, "@@%s+" % Label("@llvm").repo_name, "@@%s//crosstool:" % Label("@apple_support").repo_name, "@@//cc/private/toolchain/"],
    "coreutils": ["@@+dx_pins+dx_coreutils__"],
    "julia": ["@@//julia/private/runtime:"],
    "ocaml": ["@@+ocaml+dx_ocaml_toolchains__"],
    "prost": ["@@rules_rs++crate+rrprd__"],
    "rust": ["@@rules_rs++toolchains+dx_rust_toolchains//"],
    "zig": ["@@+zig_sdk+zig_"],
}

def _name(file):
    """Returns the path of file without its configuration directory."""
    return file.path.split("/", 3)[-1] if file.path.startswith("bazel-out/") else file.path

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

def _root(path):
    """Returns the configuration directory of path."""
    return path.split("/")[1]

def _collect(targets, given):
    """Returns what is behind the default outputs of targets, up to the files of the toolchains whose label prefixes are given.

    Args:
        targets: The targets of one build.
        given: The tuple of label prefixes whose files are taken as given.
    Returns:
        A struct of the default output files, the spawn and direct actions behind them by output path, each once and in an order that both
        builds share, every generated file, and the files that no action the aspect saw writes.
    """
    spawned = {f.path: action for target in targets for action in target[ReplayInfo].actions.to_list() for f in action.outputs}
    direct = {f.path: action for target in targets for action in target[ReplayInfo].direct.to_list() for f in action.outputs}
    files = _default_files(targets)
    actions = {}
    links = {}
    unwritten = []
    seen = {}
    pending = files
    for _ in range(_MAX_DEPTH):
        inputs = []
        for f in pending:
            if f.is_source or f.path in seen:
                continue
            seen[f.path] = f
            if str(f.owner).startswith(given):
                continue
            if f.path in spawned:
                action = spawned[f.path]
                if action.outputs[0].path not in actions:
                    actions[action.outputs[0].path] = action
                    inputs.append(action.files)
            elif f.path in direct:
                links[f.path] = direct[f.path]
                inputs.append(direct[f.path].inputs)
            else:
                unwritten.append(f)
        pending = depset(transitive = inputs).to_list()
        if not pending:
            break
    if pending:
        fail("more than %d actions follow one another" % _MAX_DEPTH)
    return struct(actions = actions, files = files, links = links, seen = seen, unwritten = unwritten)

def _by_identity(actions):
    """Returns the actions of one build by what the same action of the other build has in common with them, one per configuration."""
    found = {}
    for action in actions.values():
        found.setdefault((action.label, action.mnemonic, _name(action.outputs[0])), []).append(action)
    return found

def _file_problems(first, second, given):
    """Returns the problems with files that were not built twice where the test could see it. Tools, which both builds take from one exec configuration, are none."""
    default = {f.path: True for f in first.files + second.files}
    problems = ["the test takes %s as given and also checks it" % f.owner for f in first.files if str(f.owner).startswith(given)]
    problems += [
        "both builds use one output of %s: %s" % (f.owner, path)
        for path, f in first.seen.items()
        if path in second.seen and not str(f.owner).startswith(given) and (path in default or not is_exec(path))
    ]
    if [_name(f) for f in first.files] != [_name(f) for f in second.files]:
        problems.append("the builds have different default outputs")
    unwritten = {}
    for f in first.unwritten + second.unwritten:
        if f.path not in first.seen or f.path not in second.seen:
            unwritten.setdefault(f.owner, {})[_name(f)] = True
    return problems + [
        "no action the test sees writes %s of %s%s" % (names.keys()[0], owner, ", and %d more" % (len(names) - 1) if len(names) > 1 else "")
        for owner, names in unwritten.items()
    ]

def _pairs(first, second):
    """Returns the pairs of an action in both builds, and a problem for each action that has no partner in the same configuration."""
    problems = []
    pairs = []
    roots = {}
    others = _by_identity(second.actions)
    found = _by_identity(first.actions)
    for identity, actions in found.items():
        partners = others.get(identity, [])
        if len(actions) != len(partners):
            problems.append("the first build runs %s %s for %s in %d configurations and the second in %d" % (identity + (len(actions), len(partners))))
            continue
        for action, partner in zip(actions, partners):
            root, other = _root(action.outputs[0].path), _root(partner.outputs[0].path)
            if roots.setdefault(root, other) != other:
                problems.append("%s %s of %s has no partner in the configuration %s" % (action.label, action.mnemonic, root, roots[root]))
                continue
            pairs.append((action, partner))
    problems += ["only the second build has %s %s: %s" % identity for identity in others if identity not in found]
    return pairs, problems

def _unstable_problems(pairs, files, unstable):
    """Returns the problems with the mnemonics in unstable: one without an action hides nothing, and one that writes a default output hides a difference in the result."""
    default = {f.path: True for f in files}
    found = {action.mnemonic: True for action, _ in pairs}
    return ["no action has the unstable mnemonic " + mnemonic for mnemonic in unstable if mnemonic not in found] + [
        "the unstable %s of %s writes a default output: %s" % (action.mnemonic, action.label, _name(f))
        for action, _ in pairs
        if action.mnemonic in unstable
        for f in action.outputs
        if f.path in default
    ]

def _compared_actions(variants, tools, given, unstable):
    """Returns the manifest entries of the actions of both variants, except those with a mnemonic in unstable, the files they need and the problems that leave a file without a second build."""
    first, second = [_collect(targets, given) for targets in variants]
    tools = {tool.name: tool.paths for tool in tools + [tool for target in variants[0] for tool in target[ReplayInfo].tools.to_list()]}
    problems = _file_problems(first, second, given)
    pairs, unpaired = _pairs(first, second)
    problems += unpaired + _unstable_problems(pairs, first.files, unstable)
    builds = []
    staged = []
    for action, other in pairs:
        if action.outputs[0].path == other.outputs[0].path:
            continue
        record = json.decode(action.record)
        other_record = json.decode(other.record)
        replayed = record["argv"] == other_record["argv"] and record["env"] == other_record["env"]
        if action.mnemonic in unstable:
            if replayed:
                problems.append("both builds share the unstable %s of %s, so they cannot show that its outputs differ" % (action.mnemonic, action.label))
            continue
        reason = skip_reason(record, tools) if replayed else ""
        if reason:
            problems.append("both builds share %s %s, and it cannot be replayed: %s" % (action.label, action.mnemonic, reason))
            continue
        staged += [action.files if replayed else depset(action.outputs), depset(other.outputs)]
        builds.append(_build(action.label, action.mnemonic, action.outputs, other.outputs, record if replayed else None))
    links = [(f, other) for f, other in zip(first.files, second.files) if f.path in first.links and f.path != other.path]
    for f, other in links:
        staged.append(depset([f, other]))
        builds.append(_build(first.links[f.path].label, first.links[f.path].mnemonic, [f], [other]))
    if not builds and not problems:
        problems.append("the targets have no spawn action to build twice")
    return struct(builds = builds, problems = problems, staged = staged, tools = tools)

def _check_providers(ctx, compared, tool_runfiles):
    """Returns the providers of a test that runs the check on the manifest of compared."""
    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    cpus = max(1, min(_MAX_CPUS, len([build for build in compared.builds if build["action"]])))
    ctx.actions.write(manifest, json.encode({
        "builds": compared.builds,
        "cpus": cpus,
        "problems": compared.problems,
        "staged": ctx.workspace_name + "/" + STAGED,
        "tools": compared.tools,
    }))
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = ctx.executable._check, is_executable = True)
    runfiles = staged_runfiles(ctx, manifest, depset(transitive = compared.staged).to_list()).merge_all([ctx.attr._check[0][DefaultInfo].default_runfiles] + tool_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        OutputGroupInfo(rebuilt_identical_manifest = depset([manifest])),
        RunEnvironmentInfo({"DX_REBUILT_IDENTICAL_MANIFEST": rlocation_path(ctx, manifest)}),
    ] + dx_test_execution_info(cpus)

_CHECK_ATTRS = {
    "_check": attr.label(
        default = "//tools/testing:rebuilt_identical_check",
        executable = True,
        cfg = no_coverage_transition,
        doc = "Compares the outputs.",
    ),
    "_windows_os": windows_os_attr(),
}

def _impl(ctx):
    variants = [ctx.split_attr.targets[variant] for variant in _VARIANTS]
    compared = _compared_actions(variants, [replay_tool(ctx, tool) for tool in ctx.attr.tools], tuple([prefix for name in ctx.attr.given_toolchains for prefix in _TOOLCHAINS[name]]), ctx.attr.unstable_mnemonics)
    return _check_providers(ctx, compared, [target[ReplayInfo].tool_runfiles for target in variants[0] if compared.tools] + [tool[DefaultInfo].default_runfiles for tool in ctx.attr.tools])

rebuilt_identical_test = rule(
    implementation = _impl,
    doc = "Builds targets a second time in another output tree, replays each action whose key both builds share, and fails when an output differs or an action ran only once.",
    test = True,
    attrs = {
        "targets": attr.label_list(
            allow_empty = False,
            aspects = [full_replay_aspect],
            cfg = _split,
            mandatory = True,
            doc = "Targets whose outputs must not depend on where or when they are built.",
        ),
        "tools": attr.label_list(
            cfg = "exec",
            doc = "Executables from toolchains whose runfiles trees the replayed actions read.",
        ),
        "given_toolchains": attr.string_list(doc = "Names in _TOOLCHAINS of the toolchains built for the target platform, whose files the test takes as given."),
        "unstable_mnemonics": attr.string_list(doc = "Mnemonics of actions whose outputs may differ because a later action removes the difference. None may write a default output or have one action key in both builds."),
    } | _CHECK_ATTRS,
)

def _replayed_impl(ctx):
    infos = [target[AspectReplayInfo].replay for target in ctx.attr.targets]
    tools = {tool.name: tool.paths for tool in depset(transitive = [info.tools for info in infos]).to_list()}
    builds = []
    problems = []
    staged = []
    for action in depset(transitive = [info.actions for info in infos]).to_list():
        record = json.decode(action.record)
        reason = skip_reason(record, tools)
        if reason:
            problems.append("%s %s cannot be replayed: %s" % (action.label, action.mnemonic, reason))
            continue
        staged.append(action.files)
        builds.append(_build(action.label, action.mnemonic, action.outputs, action.outputs, record))
    return _check_providers(ctx, struct(builds = builds, problems = problems, staged = staged, tools = tools), [info.tool_runfiles for info in infos])

replayed_identical_test = rule(
    implementation = _replayed_impl,
    doc = "Runs each action that targets carry in AspectReplayInfo again as another host would, and fails when an output differs from the one Bazel wrote or an action cannot run again.",
    test = True,
    attrs = {
        "targets": attr.label_list(
            allow_empty = False,
            cfg = no_coverage_transition,
            mandatory = True,
            providers = [AspectReplayInfo],
            doc = "Targets that carry the actions.",
        ),
    } | _CHECK_ATTRS,
)
