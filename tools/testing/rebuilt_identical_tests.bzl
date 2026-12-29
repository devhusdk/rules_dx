"""Shows that rebuilt_identical_test and replayed_identical_test fail on each kind of target whose outputs vary or that they cannot check, and pass on a stable one."""

load("//rust:defs.bzl", "rust_test")
load(":action_replay.bzl", "AspectReplayInfo", "replay_aspect_requiring")
load(":rebuilt_identical.bzl", "rebuilt_identical_test", "replayed_identical_test")

visibility("private")

_ToolInfo = provider(
    doc = "A tool that no attribute of the rule using it names.",
    fields = {"files_to_run": "FilesToRunProvider of the tool."},
)

def _hidden_tool_impl(ctx):
    return [_ToolInfo(files_to_run = ctx.attr.tool[DefaultInfo].files_to_run)]

_hidden_tool = rule(
    implementation = _hidden_tool_impl,
    doc = "Passes tool on in a provider, as a toolchain does.",
    attrs = {"tool": attr.label(cfg = "exec", executable = True, mandatory = True, doc = "The tool.")},
)

def _toy_impl(ctx):
    outputs = []
    tool = ctx.attr.hidden_tool[_ToolInfo].files_to_run if ctx.attr.hidden_tool else ctx.attr.tool[DefaultInfo].files_to_run
    opt = ctx.var["COMPILATION_MODE"] == "opt"
    for content in ctx.attr.contents:
        name = "%s_%s" % (ctx.label.name, content)
        out = ctx.actions.declare_directory(name) if ctx.attr.tree else ctx.actions.declare_file(name + ".txt")
        ctx.actions.run(
            arguments = [ctx.actions.args().add({"mode": "opt" if opt else "fixed", "random_in_opt": "random" if opt else "fixed"}.get(content, content)).add("tree" if ctx.attr.tree else "file").add_all([out], expand_directories = False)],
            executable = tool,
            execution_requirements = {"supports-path-mapping": "1"} if ctx.attr.mapped else {},
            inputs = outputs,
            mnemonic = "RebuiltIdenticalToy",
            outputs = [out],
            use_default_shell_env = ctx.attr.default_env,
        )
        outputs = [out]
    return [DefaultInfo(files = depset(outputs))]

_toy = rule(
    implementation = _toy_impl,
    doc = "Writes one output after another and returns the last one.",
    attrs = {
        "contents": attr.string_list(mandatory = True, doc = "What each output holds: fixed, mode, output_path, random, random_in_opt or time_zone."),
        "default_env": attr.bool(doc = "Run the actions with the default shell environment."),
        "hidden_tool": attr.label(providers = [_ToolInfo], doc = "Target that hides the tool from the attributes."),
        "mapped": attr.bool(default = True, doc = "Let Bazel map the output paths."),
        "tool": attr.label(cfg = "exec", executable = True, doc = "The tool that writes the outputs, unless it is hidden."),
        "tree": attr.bool(doc = "Write directories."),
    },
)

_NoteInfo = provider(
    doc = "The file an aspect wrote for a target.",
    fields = {"note": "File."},
)

def _note_impl(target, ctx):
    note = ctx.actions.declare_file(target.label.name + ".note")
    ctx.actions.run(
        arguments = [ctx.actions.args().add(ctx.rule.attr.tags[0] if ctx.rule.attr.tags[:1] == ["fixed"] else "random").add("file").add(note)],
        executable = ctx.executable._tool,
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "RebuiltIdenticalNote",
        outputs = [note],
    )
    return [_NoteInfo(note = note)]

_note_aspect = aspect(
    implementation = _note_impl,
    doc = "Writes a random number for a target, or a fixed text for one whose first tag is fixed.",
    attrs = {"_tool": attr.label(cfg = "exec", default = ":rebuilt_identical_toy", executable = True)},
)

_note_replay_aspect = replay_aspect_requiring(_note_aspect)

def _reader_impl(ctx):
    inputs = [dep[_NoteInfo].note for dep in ctx.attr.noted + ctx.attr.passed_on] + ctx.files.compile_data + ctx.files.modes
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.run(
        arguments = [ctx.actions.args().add("fixed").add("file").add(out)],
        executable = ctx.executable._tool,
        execution_requirements = {"supports-path-mapping": "1"} if ctx.attr.mapped else {},
        inputs = inputs,
        mnemonic = "RebuiltIdenticalReader",
        outputs = [out],
    )
    return [DefaultInfo(files = depset([out]))] + [dep[AspectReplayInfo] for dep in ctx.attr.passed_on]

_modes = transition(
    implementation = lambda _settings, _attr: [{"//command_line_option:compilation_mode": mode} for mode in ["fastbuild", "opt"]],
    inputs = [],
    outputs = ["//command_line_option:compilation_mode"],
)

_reader = rule(
    implementation = _reader_impl,
    doc = "Writes a fixed text with an action that reads the files of its attributes.",
    attrs = {
        "compile_data": attr.label_list(doc = "Targets behind an attribute that only some rules have."),
        "mapped": attr.bool(doc = "Let Bazel map the output paths, so that both builds share the action."),
        "modes": attr.label_list(cfg = _modes, doc = "Targets to read in two configurations."),
        "noted": attr.label_list(aspects = [_note_aspect], doc = "Targets with an aspect whose actions the rule keeps to itself."),
        "passed_on": attr.label_list(aspects = [_note_replay_aspect], doc = "Targets with an aspect whose actions the rule passes on."),
        "_tool": attr.label(cfg = "exec", default = ":rebuilt_identical_toy", executable = True),
    },
)

def _dangling_impl(ctx):
    link = ctx.actions.declare_symlink(ctx.label.name)
    ctx.actions.symlink(output = link, target_path = "missing/target")
    return [DefaultInfo(files = depset([link]))]

_dangling = rule(
    implementation = _dangling_impl,
    doc = "Writes a link to a path that does not exist, which Bazel does not resolve.",
)

def _expand(template_ctx, input_directories, output_directories, tools, **_kwargs):
    for f in input_directories["src"].children:
        out = template_ctx.declare_file(f.basename, directory = output_directories["out"])
        template_ctx.run(
            arguments = [template_ctx.args().add("random").add("file").add(out)],
            executable = tools["tool"],
            inputs = [f],
            outputs = [out],
        )

def _template_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    ctx.actions.map_directory(
        execution_requirements = {"supports-path-mapping": "1"},
        implementation = _expand,
        input_directories = {"src": ctx.files.src[0]},
        output_directories = {"out": out},
        tools = {"tool": ctx.attr._tool[DefaultInfo].files_to_run},
    )
    return [DefaultInfo(files = depset([out]))]

_template = rule(
    implementation = _template_impl,
    doc = "Writes a random number for each file of the tree src with an action template.",
    attrs = {
        "src": attr.label(mandatory = True, doc = "Target with one tree."),
        "_tool": attr.label(cfg = "exec", default = ":rebuilt_identical_toy", executable = True),
    },
)

def _tool_output_impl(ctx):
    link = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.symlink(output = link, target_file = ctx.files.built[0])
    return [DefaultInfo(files = depset([link]) if ctx.attr.linked else ctx.attr.built[DefaultInfo].files)]

_tool_output = rule(
    implementation = _tool_output_impl,
    doc = "Returns outputs built in the exec configuration, which both builds share, or a link to one.",
    attrs = {
        "built": attr.label(cfg = "exec", mandatory = True, doc = "The target."),
        "linked": attr.bool(doc = "Return a link of the target configuration."),
    },
)

def _runner_impl(ctx):
    link = ctx.actions.declare_symlink(ctx.label.name + ".link")
    ctx.actions.symlink(output = link, target_path = ctx.bin_dir.path if ctx.attr.varying_link else "elsewhere")
    return [DefaultInfo(files = ctx.attr.built[DefaultInfo].files, runfiles = ctx.runfiles(files = ctx.files.data + [link]))]

_runner = rule(
    implementation = _runner_impl,
    doc = "Returns the outputs of one target and runs with those of others and an unresolved symlink.",
    attrs = {
        "built": attr.label(mandatory = True, doc = "The target with the default outputs."),
        "data": attr.label_list(mandatory = True, doc = "The targets with the runfiles."),
        "varying_link": attr.bool(doc = "Let the symlink name the output directory."),
    },
)

_TOYS = {
    "fixed": {"contents": ["fixed"]},
    "fixed_tree": {"contents": ["fixed"], "tree": True},
    "intermediate": {"contents": ["random", "fixed"]},
    "mode": {"contents": ["mode"]},
    "output_path": {"contents": ["output_path"], "mapped": False},
    "random": {"contents": ["random"]},
    "random_in_opt": {"contents": ["random_in_opt"]},
    "time_zone": {"contents": ["time_zone"]},
    "time_zone_default_env": {"contents": ["time_zone"], "default_env": True},
    "tree": {"contents": ["random"], "tree": True},
    "unmapped": {"contents": ["random"], "mapped": False},
}

_EXTERNAL = "@llvm//:defs"

_READERS = {
    "aspect_input": {"noted": ["no_action"]},
    "compile_data": {"compile_data": ["random"]},
    "external_given": {"noted": [_EXTERNAL]},
    "external_input": {"noted": [_EXTERNAL]},
    "external_intermediate": {"passed_on": [_EXTERNAL]},
    "link_input": {"compile_data": ["dangling"], "mapped": True},
    "replayed_fixed": {"passed_on": ["fixed_note"]},
    "replayed_random": {"passed_on": ["no_action"]},
    "two_configurations": {"modes": ["random_in_opt"]},
    "two_stable_configurations": {"modes": ["mode"]},
    "unmapped_input": {"compile_data": ["unmapped"]},
}

def rebuilt_identical_behaviour_test(name):
    """Declares the toy targets, each with a manual rebuilt_identical_test, and the test name that runs them all."""
    toys = {toy: ":%s_%s" % (name, toy) for toy in _TOYS.keys() + _READERS.keys() + ["dangling", "fixed_note", "hidden_tool", "link", "no_action", "runfile", "stable_runfile", "symlink", "template", "tool_output", "tool_runfile"]}
    for toy, kwargs in _TOYS.items():
        _toy(name = toys[toy][1:], testonly = True, tags = ["manual"], tool = ":rebuilt_identical_toy", **kwargs)
    for toy, kwargs in _READERS.items():
        _reader(name = toys[toy][1:], testonly = True, tags = ["manual"], **{attr: [toys.get(dep, dep) for dep in value] if type(value) == "list" else value for attr, value in kwargs.items()})
    _hidden_tool(name = name + "_tool_provider", testonly = True, tags = ["manual"], tool = ":rebuilt_identical_toy")
    _toy(name = toys["hidden_tool"][1:], testonly = True, contents = ["fixed"], hidden_tool = ":" + name + "_tool_provider", tags = ["manual"])
    _template(name = toys["template"][1:], testonly = True, src = toys["fixed_tree"], tags = ["manual"])
    _tool_output(name = toys["tool_output"][1:], testonly = True, built = toys["fixed"], tags = ["manual"])
    _tool_output(name = toys["link"][1:], testonly = True, built = toys["fixed"], linked = True, tags = ["manual"])
    for toy, dep in {"runfile": "random", "stable_runfile": "mode", "symlink": "mode", "tool_runfile": "tool_output"}.items():
        _runner(name = toys[toy][1:], testonly = True, built = toys["fixed"], data = [toys[dep]], tags = ["manual"], varying_link = toy == "symlink")
    native.filegroup(name = toys["no_action"][1:], srcs = ["rebuilt_identical_tests.bzl"], tags = ["manual"])
    native.filegroup(name = toys["fixed_note"][1:], srcs = ["rebuilt_identical_tests.bzl"], tags = ["fixed", "manual"])
    _dangling(name = toys["dangling"][1:], testonly = True, tags = ["manual"])
    tests = {toy: {"targets": [target]} for toy, target in toys.items() if toy not in ["dangling", "fixed_note"]} | {
        "external_given": {"given_toolchains": ["cc"], "targets": [toys["external_given"]]},
        "compiles": {"compiles": ["RebuiltIdenticalToy"], "targets": [toys["fixed"]]},
        "compiles_missing": {"compiles": ["Missing"], "targets": [toys["fixed"]]},
        "link_with_reason": {"compiles_nothing": "it is a link", "targets": [toys["link"]]},
        "listed_tool": {"targets": [toys["hidden_tool"]], "tools": [":rebuilt_identical_toy"]},
        "pending": {"expected": ["RebuiltIdenticalToy:_random_random.txt"], "pending": "#1", "targets": [toys["random"]]},
        "pending_intermittent": {"intermittent": {"RebuiltIdenticalToy:.txt": "a reason"}, "pending": "#1", "targets": [toys["fixed"]]},
        "pending_other_file": {"intermittent": {"RebuiltIdenticalToy:_other.txt": "a reason"}, "pending": "#1", "targets": [toys["random"]]},
        "pending_other_mnemonic": {"intermittent": {"Other:_random_random.txt": "a reason"}, "pending": "#1", "targets": [toys["random"]]},
        "pending_replay_error": {"intermittent": {"RebuiltIdenticalToy:.txt": "a reason"}, "pending": "#1", "targets": [toys["hidden_tool"]]},
        "pending_stable": {"expected": ["RebuiltIdenticalToy:.txt"], "pending": "#1", "targets": [toys["fixed"]]},
        "pending_unseen": {"expected": ["unseen:_no_action.note"], "pending": "#1", "targets": [toys["aspect_input"]]},
        "pending_vanished": {"expected": ["RebuiltIdenticalToy:_random_random.txt", "RebuiltIdenticalToy:_gone.txt"], "pending": "#1", "targets": [toys["random"]]},
        "unstable_intermediate": {"targets": [toys["unmapped_input"]], "unstable_mnemonics": ["RebuiltIdenticalToy"]},
        "unstable_mapped": {"targets": [toys["compile_data"]], "unstable_mnemonics": ["RebuiltIdenticalToy"]},
        "unstable_missing": {"targets": [toys["fixed"]], "unstable_mnemonics": ["Missing"]},
        "unstable_output": {"targets": [toys["unmapped"]], "unstable_mnemonics": ["RebuiltIdenticalToy"]},
    }
    env = {}
    data = []
    for toy, kwargs in tests.items():
        test = "%s_%s_test" % (name, toy)
        declare = replayed_identical_test if toy.startswith("replayed_") else rebuilt_identical_test
        declare(name = test, size = "small", tags = ["manual"], **kwargs)
        native.filegroup(
            name = test + "_manifest",
            testonly = True,
            srcs = [":" + test],
            output_group = "rebuilt_identical_manifest",
            tags = ["manual"],
        )
        data += [":" + test, ":" + test + "_manifest"]
        env["DX_%s_TEST" % toy.upper()] = "$(rlocationpath :%s)" % test
        env["DX_%s_MANIFEST" % toy.upper()] = "$(rlocationpath :%s_manifest)" % test
    rust_test(
        name = name,
        size = "small",
        srcs = ["tests/rebuilt_identical_test.rs"],
        crate_name = "rebuilt_identical_test",
        data = data,
        env = env,
        deps = [
            ":dx_testing",
            "//cli/test_scratch:dx_test_scratch",
        ],
    )
