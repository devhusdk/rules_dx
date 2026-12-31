"""A test that builds targets in their own configuration and in one with another time zone, replays the actions both builds share, and compares the bytes of the outputs."""

load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows", "windows_os_attr")
load("//core:resources.bzl", "dx_test_execution_info")
load("//core:rlocation.bzl", "rlocation_path")
load(":action_replay.bzl", "AspectReplayInfo", "ReplayInfo", "STAGED", "full_replay_aspect_requiring", "is_exec", "replay_files", "replay_record", "replay_tool", "skip_reason", "staged_runfiles")

visibility(["//cc/...", "//core/...", "//csharp/...", "//d/...", "//elixir/...", "//erlang/...", "//fortran/...", "//fsharp/...", "//julia/...", "//ocaml/...", "//rust/...", "//tools/...", "//zig/..."])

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

_MAX_CPUS = 2

_TOOLCHAINS = {
    "android": ["@@%s//tools/android:" % Label("@rules_android").repo_name],
    "cc": ["@@%s//" % Label("@llvm").repo_name, "@@%s+" % Label("@llvm").repo_name, "@@%s//crosstool:" % Label("@apple_support").repo_name, "@@//cc/private/toolchain/"],
    "coreutils": ["@@+dx_pins+dx_coreutils__"],
    "d": ["@@//d/private/toolchain:"],
    "fortran": ["@@+fortran+dx_fortran_flang_rt//"],
    "haskell": ["@@+haskell+dx_haskell_toolchains__"],
    "java": ["@@%s//toolchains:" % Label("@rules_java").repo_name, "@@//java/private/toolchain:"],
    "julia": ["@@//julia/private/runtime:"],
    "launcher": ["@@//cli/launcher:exec_launcher", "@@//cli/runtime:dx_runtime"],
    "lua": ["@@//lua/private/runtime:launcher"],
    "ocaml": ["@@+ocaml+dx_ocaml_toolchains__"],
    "prost": ["@@rules_rs++crate+rrprd__"],
    "rust": ["@@+rust+default_rust_toolchains//"],
    "scala": ["@@+scala_deps+io_bazel_rules_scala_scala_"],
    "zig": ["@@+zig_sdk+zig_"],
}

_VARIED = [value.split("=")[0] for values in _VARIANTS.values() for value in values]

def _name(file):
    """Returns the path of file without its configuration directory."""
    return file.path.split("/", 3)[-1] if file.path.startswith("bazel-out/") else file.path

def _default_files(targets):
    """Returns the default outputs of targets."""
    return depset(transitive = [target[DefaultInfo].files for target in targets]).to_list()

def _results(targets, given):
    """Returns the default outputs of targets and the generated files they run with, except those of the toolchains whose label prefixes are given."""
    files = _default_files(targets)
    run_with = depset(transitive = [target[DefaultInfo].default_runfiles.files for target in targets if target[DefaultInfo].default_runfiles])
    return depset(files + [f for f in run_with.to_list() if not f.is_source and not str(f.owner).startswith(given)]).to_list()

def _outputs(files):
    """Returns files in the form an action record lists its outputs."""
    return {"outputs": [[f.path, f.is_directory] for f in files]}

def _build(label, mnemonic, first, second, action = None, replay_decides = False):
    """Returns the manifest entry that compares the files of both builds, and replays action when both share it."""
    return {
        "action": action,
        "first": _outputs(first),
        "label": label,
        "mnemonic": mnemonic,
        "replay_decides": replay_decides,
        "second": _outputs(second),
    }

def _error(text):
    """Returns a problem that no pending line can expect."""
    return {"files": [], "kind": "", "text": text}

def _difference(kind, files, text):
    """Returns a problem that a pending line expects when it names kind and the end of each of files."""
    return {"files": files, "kind": kind, "text": text}

def _root(path):
    """Returns the configuration directory of path."""
    return path.split("/")[1]

def _collect(targets, given):
    """Returns what is behind the default outputs and the runfiles of targets, up to the files of the toolchains whose label prefixes are given.

    Args:
        targets: The targets of one build.
        given: The tuple of label prefixes whose files are taken as given.
    Returns:
        A struct of the default output files, those with the generated runfiles, the spawn and direct actions behind them by output path, each once and in an order that both
        builds share, every generated file, and the files that no action the aspect saw writes.
    """
    spawned = {f.path: action for target in targets for action in target[ReplayInfo].actions.to_list() for f in action.outputs}
    direct = {f.path: action for target in targets for action in target[ReplayInfo].direct.to_list() for f in action.outputs}
    results = _results(targets, given)
    actions = {}
    links = {}
    unwritten = []
    seen = {}
    pending = results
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
                    inputs.append(replay_files(action))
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
    return struct(actions = actions, files = _default_files(targets), links = links, results = results, seen = seen, unwritten = unwritten)

def _by_identity(actions):
    """Returns the actions of one build by what the same action of the other build has in common with them, one per configuration."""
    found = {}
    for action in actions.values():
        found.setdefault((action.label, action.mnemonic, _name(action.outputs[0])), []).append(action)
    return found

def _file_problems(first, second, given):
    """Returns the problems with files that were not built twice where the test could see it. Tools that only the actions read, which both builds take from one exec configuration, are none."""
    result = {f.path: True for f in first.results + second.results}
    problems = [_error("the test takes %s as given and also checks it" % f.owner) for f in first.files if str(f.owner).startswith(given)]
    problems += [
        _error("both builds use one output of %s: %s" % (f.owner, path))
        for path, f in first.seen.items()
        if path in second.seen and not str(f.owner).startswith(given) and (path in result or not is_exec(path))
    ]
    names, others = [[_name(f) for f in build.results] for build in [first, second]]
    if names != others:
        problems.append(_difference(
            "results",
            [name for name in names if name not in others] + [name for name in others if name not in names],
            "the builds have different default outputs or runfiles",
        ))
    unwritten = {}
    for f in first.unwritten + second.unwritten:
        if f.path not in first.seen or f.path not in second.seen:
            unwritten.setdefault(f.owner, {})[_name(f)] = True
    return problems + [
        _difference("unseen", names.keys(), "no action the test sees writes %s of %s" % (", ".join(names.keys()), owner))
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
            problems.append(_error("the first build runs %s %s for %s in %d configurations and the second in %d" % (identity + (len(actions), len(partners)))))
            continue
        for action, partner in zip(actions, partners):
            root, other = _root(action.outputs[0].path), _root(partner.outputs[0].path)
            if roots.setdefault(root, other) != other:
                problems.append(_error("%s %s of %s has no partner in the configuration %s" % (action.label, action.mnemonic, root, roots[root])))
                continue
            pairs.append((action, partner))
    problems += [_error("only the second build has %s %s: %s" % identity) for identity in others if identity not in found]
    return pairs, roots, problems

def _with_varied(record, other):
    """Returns record with the variables the builds differ in taken from other."""
    env = {name: value for name, value in record["env"].items() if name not in _VARIED}
    return record | {"env": env | {name: value for name, value in other["env"].items() if name in _VARIED}}

def _command(record, roots):
    """Returns the arguments and environment of record, without the variables the builds differ in and with each configuration directory in roots replaced by its value."""
    command = json.encode([record["argv"], {name: value for name, value in record["env"].items() if name not in _VARIED}])
    for root in sorted(roots, key = len, reverse = True):
        command = command.replace(root, roots[root])
    return command

def _copies_apart(first, second):
    """Returns whether two actions that Bazel runs itself read different files."""
    return second != None and [f.path for f in first.inputs.to_list()] != [f.path for f in second.inputs.to_list()]

def _unstable_problems(pairs, files, unstable):
    """Returns the problems with the mnemonics in unstable: one without an action hides nothing, and one that writes a default output or a runfile hides a difference in the result."""
    default = {f.path: True for f in files}
    found = {action.mnemonic: True for action, _ in pairs}
    return [_error("no action has the unstable mnemonic " + mnemonic) for mnemonic in unstable if mnemonic not in found] + [
        _error("the unstable %s of %s writes a default output or a runfile: %s" % (action.mnemonic, action.label, _name(f)))
        for action, _ in pairs
        if action.mnemonic in unstable
        for f in action.outputs
        if f.path in default
    ]

def _compared_actions(ctx, variants, tools, given, unstable, compiles, compiles_nothing, unmapped):
    """Returns the manifest entries of the actions of both variants, except those with a mnemonic in unstable, the files they need and the problems that leave a file without a second build.

    Where unmapped, Bazel keeps the configuration in every path, so for an action whose two keys differ in nothing but that and the varied variables, a replay against the first build with the variables of the second decides whether they differ.
    """
    first, second = [_collect(targets, given) for targets in variants]
    tools = {tool.name: tool.paths for tool in tools + [tool for target in variants[0] for tool in target[ReplayInfo].tools.to_list()]}
    problems = _file_problems(first, second, given)
    pairs, roots, unpaired = _pairs(first, second)
    back = {other: root for root, other in roots.items()}
    problems += unpaired + _unstable_problems(pairs, first.results, unstable)
    builds = []
    staged = []
    for action, other in pairs:
        if action.outputs[0].path == other.outputs[0].path:
            continue
        record = replay_record(ctx, action)
        other_record = replay_record(ctx, other)
        shared = record["argv"] == other_record["argv"] and record["env"] == other_record["env"]
        if action.mnemonic in unstable:
            if shared:
                problems.append(_error("both builds share the unstable %s of %s, so they cannot show that its outputs differ" % (action.mnemonic, action.label)))
            continue
        dangling = [_name(f) for f in action.outputs if f.is_symlink]
        if dangling:
            problems.append(_error("%s %s writes an unresolved symlink, which the test cannot read: %s" % (action.label, action.mnemonic, dangling[0])))
            continue
        moved = bool(unmapped and not shared and not skip_reason(record, tools) and _command(record, {}) == _command(other_record, back))
        replayed = shared or moved
        reason = skip_reason(record, tools) if replayed else ""
        if reason:
            problems.append(_error("both builds share %s %s, and it cannot be replayed: %s" % (action.label, action.mnemonic, reason)))
            continue
        staged += [replay_files(action) if replayed else depset(action.outputs), depset(other.outputs)]
        builds.append(_build(action.label, action.mnemonic, action.outputs, other.outputs, (_with_varied(record, other_record) if moved else record) if replayed else None, moved))
    compared = {build["mnemonic"]: True for build in builds}
    problems += [_difference("compiles", [mnemonic], "the test compares no %s action" % mnemonic) for mnemonic in compiles if mnemonic not in compared]
    if not compared and not compiles_nothing and not problems:
        problems.append(_error("the targets have no spawn action to build twice"))
    links = [(f, other) for f, other in zip(first.results, second.results) if f.path in first.links and f.path != other.path and not (unmapped and _copies_apart(first.links[f.path], second.links.get(other.path)))]
    for f, other in links:
        staged.append(depset([link for link in [f, other] if not link.is_symlink]))
        builds.append(_build(first.links[f.path].label, first.links[f.path].mnemonic, [f], [other]))
    if not builds and not problems:
        problems.append(_error("the targets have no output to build twice"))
    unresolved = [link for pair in links for link in pair if link.is_symlink]
    return struct(builds = builds, links = unresolved, problems = problems, staged = staged, tools = tools)

def _link_texts(ctx, links):
    """Returns, by the path the test looks up, a file with the text of the target of each unresolved symlink in links, which Bazel cannot stage under another name."""
    if not links:
        return {}
    texts = [ctx.actions.declare_file("%s_links/%d" % (ctx.label.name, i)) for i in range(len(links))]
    args = ctx.actions.args()
    args.set_param_file_format("multiline")
    args.use_param_file("%s", use_always = True)
    for link, text in zip(links, texts):
        args.add_all([link, text], expand_directories = False)
    ctx.actions.run(
        outputs = texts,
        inputs = links,
        arguments = [args],
        executable = ctx.executable._links,
        mnemonic = "RebuiltIdenticalLinks",
    )
    return {STAGED + "/" + link.path: text for link, text in zip(links, texts)}

def _check_providers(ctx, compared, tool_runfiles, links = [], pending = "", expected = [], intermittent = {}):
    """Returns the providers of a test that runs the check on the manifest of compared."""
    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    cpus = max(1, min(_MAX_CPUS, len([build for build in compared.builds if build["action"]])))
    ctx.actions.write(manifest, json.encode({
        "builds": compared.builds,
        "cpus": cpus,
        "expected": expected,
        "intermittent": intermittent,
        "pending": pending,
        "problems": compared.problems,
        "staged": ctx.workspace_name + "/" + STAGED,
        "tools": compared.tools,
    }))
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = ctx.executable._check, is_executable = True)
    runfiles = staged_runfiles(ctx, manifest, depset(transitive = compared.staged).to_list()).merge_all([ctx.runfiles(symlinks = _link_texts(ctx, links)), ctx.attr._check[0][DefaultInfo].default_runfiles] + tool_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        OutputGroupInfo(rebuilt_identical_manifest = depset([manifest])),
        RunEnvironmentInfo({"DX_REBUILT_IDENTICAL_MANIFEST": rlocation_path(ctx, manifest)}),
    ] + dx_test_execution_info(["resources:cpu:%d" % cpus])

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
    if bool(ctx.attr.pending) != bool(ctx.attr.expected or ctx.attr.intermittent):
        fail("pending needs a difference in expected or intermittent, and they need pending")
    variants = [ctx.split_attr.targets[variant] for variant in _VARIANTS]
    compared = _compared_actions(ctx, variants, [replay_tool(ctx, tool) for tool in ctx.attr.tools], tuple([prefix for name in ctx.attr.given_toolchains for prefix in _TOOLCHAINS[name]]), ctx.attr.unstable_mnemonics, ctx.attr.compiles, ctx.attr.compiles_nothing, target_is_windows(ctx))
    return _check_providers(
        ctx,
        compared,
        [target[ReplayInfo].tool_runfiles for target in variants[0] if compared.tools] + [tool[DefaultInfo].default_runfiles for tool in ctx.attr.tools],
        links = compared.links,
        pending = ctx.attr.pending,
        expected = ctx.attr.expected,
        intermittent = ctx.attr.intermittent,
    )

def rebuilt_identical_rule(aspect):
    """Returns a rebuilt_identical_test that finds the actions of its targets with aspect, which full_replay_aspect_requiring returned."""
    return rule(
        implementation = _impl,
        doc = "Builds targets a second time in another output tree, replays each action whose key both builds share, and fails when an output differs or an action ran only once.",
        test = True,
        attrs = {
            "targets": attr.label_list(
                allow_empty = False,
                aspects = [aspect],
                cfg = _split,
                mandatory = True,
                doc = "Targets whose outputs must not depend on where or when they are built.",
            ),
            "tools": attr.label_list(
                allow_files = True,
                cfg = "exec",
                doc = "Executables from toolchains whose runfiles trees the replayed actions read.",
            ),
            "compiles": attr.string_list(doc = "Mnemonics that have to be among the compared actions."),
            "compiles_nothing": attr.string(doc = "Why the test may compare only files that Bazel writes itself."),
            "expected": attr.string_list(doc = "The differences behind pending, each as a mnemonic and the end of a file name: `Javac:.jdeps`. Instead of a mnemonic, `unseen` stands for a file whose action the test does not see, `results` for a default output or a runfile that only one build has, and `compiles` for a mnemonic of compiles that the test does not compare. Any other problem fails the test, and so does a difference that is gone."),
            "given_toolchains": attr.string_list(doc = "Names in _TOOLCHAINS of the toolchains built for the target platform, whose files the test takes as given."),
            "intermittent": attr.string_dict(doc = "Differences in the form of expected that only some runs show, each with the reason. The test passes with and without them."),
            "pending": attr.string(doc = "The issue about the differences in expected and intermittent."),
            "unstable_mnemonics": attr.string_list(doc = "Mnemonics of actions whose outputs may differ because a later action removes the difference. None may write a default output or a runfile, or have one action key in both builds."),
            "_links": attr.label(
                default = "//tools/testing:rebuilt_identical_links",
                executable = True,
                cfg = "exec",
                doc = "Writes the targets of unresolved symlinks to files.",
            ),
        } | _CHECK_ATTRS,
    )

_full_replay_aspect = full_replay_aspect_requiring([])

rebuilt_identical_test = rebuilt_identical_rule(_full_replay_aspect)

def _replayed_impl(ctx):
    infos = [target[AspectReplayInfo].replay for target in ctx.attr.targets]
    tools = {tool.name: tool.paths for tool in depset(transitive = [info.tools for info in infos]).to_list()}
    builds = []
    problems = []
    staged = []
    for action in depset(transitive = [info.actions for info in infos]).to_list():
        record = replay_record(ctx, action)
        reason = skip_reason(record, tools)
        if reason:
            problems.append(_error("%s %s cannot be replayed: %s" % (action.label, action.mnemonic, reason)))
            continue
        staged.append(replay_files(action))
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
