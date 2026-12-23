"""Shows that rebuilt_identical_test fails on each kind of target whose outputs vary or that it cannot check, and passes on a stable one."""

load("//rust:defs.bzl", "rust_test")
load(":rebuilt_identical.bzl", "rebuilt_identical_test")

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
    for content in ctx.attr.contents:
        name = "%s_%s" % (ctx.label.name, content)
        out = ctx.actions.declare_directory(name) if ctx.attr.tree else ctx.actions.declare_file(name + ".txt")
        ctx.actions.run(
            arguments = [ctx.actions.args().add(content).add("tree" if ctx.attr.tree else "file").add_all([out], expand_directories = False)],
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
        "contents": attr.string_list(mandatory = True, doc = "What each output holds: fixed, output_path, random or time_zone."),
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
    ctx.actions.write(note, "note\n")
    return [_NoteInfo(note = note)]

_note_aspect = aspect(implementation = _note_impl, doc = "Writes a file for a target.")

def _noted_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.run(
        arguments = [ctx.actions.args().add("fixed").add("file").add(out)],
        executable = ctx.executable.tool,
        inputs = [ctx.attr.dep[_NoteInfo].note],
        mnemonic = "RebuiltIdenticalToy",
        outputs = [out],
    )
    return [DefaultInfo(files = depset([out]))]

_noted = rule(
    implementation = _noted_impl,
    doc = "Reads the output of an aspect, whose actions it does not pass on.",
    attrs = {
        "dep": attr.label(aspects = [_note_aspect], mandatory = True, doc = "The target the aspect visits."),
        "tool": attr.label(cfg = "exec", executable = True, mandatory = True, doc = "The tool that writes the output."),
    },
)

def _unvisited_impl(ctx):
    return [DefaultInfo(files = ctx.attr.hidden[DefaultInfo].files)]

_unvisited = rule(
    implementation = _unvisited_impl,
    doc = "Returns the outputs of a target behind an attribute that the replay aspect does not follow.",
    attrs = {"hidden": attr.label(mandatory = True, doc = "The target.")},
)

_TOYS = {
    "fixed": {"contents": ["fixed"]},
    "fixed_tree": {"contents": ["fixed"], "tree": True},
    "intermediate": {"contents": ["random", "fixed"]},
    "output_path": {"contents": ["output_path"], "mapped": False},
    "random": {"contents": ["random"]},
    "time_zone": {"contents": ["time_zone"]},
    "time_zone_default_env": {"contents": ["time_zone"], "default_env": True},
    "tree": {"contents": ["random"], "tree": True},
}

def rebuilt_identical_behaviour_test(name):
    """Declares the toy targets, each with a manual rebuilt_identical_test, and the test name that runs them all."""
    toys = {toy: ":%s_%s" % (name, toy) for toy in _TOYS.keys() + ["aspect_input", "unreplayable", "unvisited"]}
    for toy, kwargs in _TOYS.items():
        _toy(name = toys[toy][1:], testonly = True, tags = ["manual"], tool = ":rebuilt_identical_toy", **kwargs)
    _hidden_tool(name = name + "_hidden_tool", testonly = True, tags = ["manual"], tool = ":rebuilt_identical_toy")
    _toy(name = toys["unreplayable"][1:], testonly = True, contents = ["fixed"], hidden_tool = ":" + name + "_hidden_tool", tags = ["manual"])
    _unvisited(name = toys["unvisited"][1:], testonly = True, hidden = toys["fixed"], tags = ["manual"])
    _noted(name = toys["aspect_input"][1:], testonly = True, dep = toys["fixed"], tags = ["manual"], tool = ":rebuilt_identical_toy")
    toys["no_action"] = ":" + name + "_no_action"
    native.filegroup(name = toys["no_action"][1:], srcs = ["rebuilt_identical_tests.bzl"], tags = ["manual"])
    env = {}
    data = []
    for toy, target in toys.items():
        test = "%s_%s_test" % (name, toy)
        rebuilt_identical_test(name = test, size = "small", tags = ["manual"], targets = [target])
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
        srcs = ["rebuilt_identical_test.rs"],
        crate_name = "rebuilt_identical_test",
        data = data,
        env = env,
        deps = [
            ":dx_testing",
            "//cli/test_scratch:dx_test_scratch",
        ],
    )
