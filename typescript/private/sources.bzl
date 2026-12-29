"""The TypeScript sources behind compiled targets."""

visibility("private")

_SourcesInfo = provider(doc = "TypeScript sources of a target and its dependencies.", fields = ["files"])

_FOLLOWED = ["actual", "deps", "ts_project"]

def _typescript(file):
    return file.extension in ["ts", "tsx", "mts", "cts"] and not file.owner.workspace_name

def _targets(ctx):
    found = []
    for name in _FOLLOWED:
        value = getattr(ctx.rule.attr, name, None)
        found.extend(value if type(value) == "list" else [value] if value else [])
    return [target for target in found if _SourcesInfo in target]

def _aspect_impl(_target, ctx):
    direct = [file for source in getattr(ctx.rule.attr, "srcs", []) for file in source.files.to_list() if _typescript(file)]
    return [_SourcesInfo(files = depset(direct, transitive = [target[_SourcesInfo].files for target in _targets(ctx)]))]

_sources_aspect = aspect(
    doc = "Collects the TypeScript sources of a target and its dependencies.",
    implementation = _aspect_impl,
    attr_aspects = _FOLLOWED,
)

def _impl(ctx):
    files = depset(transitive = [dep[_SourcesInfo].files for dep in ctx.attr.deps])
    return [DefaultInfo(files = files, runfiles = ctx.runfiles(transitive_files = files))]

typescript_sources = rule(
    doc = "The TypeScript sources of deps and their dependencies, as runfiles.",
    implementation = _impl,
    attrs = {"deps": attr.label_list(doc = "Compiled targets.", aspects = [_sources_aspect])},
)
