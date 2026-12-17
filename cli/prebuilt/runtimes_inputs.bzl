"""The fingerprint of an archive: every action that builds it and every byte of every source file those actions read."""

_TOOLCHAIN_TYPES = [
    Label("@bazel_tools//tools/cpp:toolchain_type"),
]

_ActionsInfo = provider(
    doc = "The action descriptions and source files a target's analysis reaches.",
    fields = {
        "descriptions": "depset of files that each describe the actions of one target",
        "sources": "depset of the source files those actions read",
    },
)

def _targets(value):
    if type(value) == "Target":
        return [value]
    if type(value) == "list":
        return [item for item in value if type(item) == "Target"]
    if type(value) == "dict":
        return [item for pair in value.items() for item in pair if type(item) == "Target"]
    return []

def _describe(action):
    lines = ["mnemonic " + action.mnemonic]
    lines.extend(["output " + file.path for file in action.outputs.to_list()])
    lines.extend(["arg " + arg for arg in action.argv or []])
    lines.extend(["env %s=%s" % item for item in sorted(action.env.items())])
    if action.content != None:
        lines.append("content " + action.content)
    lines.extend(["substitution %s=%s" % item for item in sorted((action.substitutions or {}).items())])
    return lines

def _actions_aspect_impl(target, ctx):
    deps = [dep for name in dir(ctx.rule.attr) for dep in _targets(getattr(ctx.rule.attr, name))]
    toolchains = [ctx.rule.toolchains] + [ctx.rule.exec_groups[name].toolchains for name in dir(ctx.rule.exec_groups)]
    deps.extend([found[t] for found in toolchains for t in _TOOLCHAIN_TYPES if t in found and found[t] != None])
    transitive = [dep[_ActionsInfo] for dep in deps if _ActionsInfo in dep]
    descriptions = []
    sources = [file for dep in deps if _ActionsInfo not in dep for file in dep.files.to_list() if file.is_source]
    if target.actions:
        description = ctx.actions.declare_file(ctx.label.name + ".runtimes_actions")
        ctx.actions.write(description, "\n".join([line for action in target.actions for line in _describe(action)]) + "\n")
        descriptions.append(description)
        sources += [file for action in target.actions for file in action.inputs.to_list() if file.is_source]
    return [_ActionsInfo(
        descriptions = depset(descriptions, transitive = [info.descriptions for info in transitive]),
        sources = depset(sources, transitive = [info.sources for info in transitive]),
    )]

_actions_aspect = aspect(
    implementation = _actions_aspect_impl,
    apply_to_generating_rules = True,
    attr_aspects = ["*"],
    toolchains_aspects = [str(t) for t in _TOOLCHAIN_TYPES],
)

def _archive_inputs_impl(ctx):
    infos = [target[_ActionsInfo] for target in ctx.attr.archives]
    files = depset(transitive = [info.descriptions for info in infos] + [info.sources for info in infos])
    out = ctx.outputs.out
    args = ctx.actions.args()
    args.add(ctx.attr.archive)
    args.add(out)
    args.add(ctx.file.layout)
    args.add_all(files)
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    ctx.actions.run(
        executable = ctx.executable.tool,
        arguments = [args],
        inputs = depset([ctx.file.layout], transitive = [files]),
        outputs = [out],
        mnemonic = "PrebuiltInputs",
    )
    return [DefaultInfo(files = depset([out]))]

archive_inputs = rule(
    implementation = _archive_inputs_impl,
    doc = "Writes `{archive: fingerprint}`, the sha256 of every action that builds `archives` and every byte of every source file they read.",
    attrs = {
        "archive": attr.string(doc = "Name of the archive in `ARCHIVES` of `tools.bzl`.", mandatory = True),
        "archives": attr.label_list(aspects = [_actions_aspect], doc = "The archive targets, one per platform.", mandatory = True),
        "layout": attr.label(allow_single_file = True, doc = "The platforms the llvm patch builds, one per line.", mandatory = True),
        "out": attr.output(doc = "The JSON file to write.", mandatory = True),
        "tool": attr.label(cfg = "exec", default = "//tools/ci/fill_pins:prebuilt_inputs", executable = True),
    },
)
