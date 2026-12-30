"""Hook helpers shared by the quality family files."""

load("//core/quality:pipeline.bzl", "drop_pipeline_tool")
load("//core/quality:real_core.bzl", "real_context", "real_resolve_list")

visibility(["//bicep/...", "//cc/...", "//core/...", "//dart/...", "//dotnet/...", "//erlang/...", "//fortran/...", "//go/...", "//haskell/...", "//java/...", "//javascript/...", "//julia/...", "//kubernetes/...", "//lua/...", "//ocaml/...", "//perl/...", "//php/...", "//python/...", "//ruby/...", "//rust/...", "//scala/...", "//swift/...", "//terraform/..."])

def stage(files, inputs, rel, f):
    """Stages f at rel for the tool and lists it as an action input."""
    files.append((rel, f))
    inputs.append(f)

def compiler_log_hook(tool, info, missing):
    """Returns the context hook that hands `tool` the compiler logs and exit codes that `info` recorded, or the context of `missing` for a target without them."""

    def hook(target, ctx, resolved, _capability, _what, _shared):
        if info not in target:
            return missing(ctx, resolved, tool)
        recorded = target[info]
        tool_files = []
        inputs = []
        for log, name, status in zip(recorded.logs, recorded.names, recorded.statuses):
            inputs.append(log)
            stage(tool_files, inputs, "dx-%s/%s/exit" % (tool, name), status)
        return real_context(upstream = recorded.logs, late_tool_files = tool_files, late_inputs = inputs)

    return hook

LISTED_ONLY = "the target only lists them; put them in a library, binary or test rule of their language to check them"

def not_planned(resolved, tool):
    """Context that drops a tool from the pipeline without a note, for files the user does not have to act on."""
    return real_context(resolved = drop_pipeline_tool(resolved, tool))

def skip_note(tool, paths, reason):
    """Returns the line dx prints about files a tool skips."""
    return tool + " on " + " ".join(paths) + ": skipped, " + reason

def without(resolved, tool, reason, notes = []):
    """Context that drops a tool from the pipeline, with a note that names its files and the reason, after the notes about files it already leaves out."""
    paths = [path for stage in resolved if stage["tool"] == tool for path in stage["sources"]]
    return real_context(
        resolved = drop_pipeline_tool(resolved, tool),
        notes = notes + [skip_note(tool, paths, reason)],
    )

def runs(resolved, tool):
    """Reports whether a stage of the tool has files left."""
    return any([stage["tool"] == tool for stage in resolved])

def without_attributes(rule_files, resolved, tool, attributes, compiled, reason):
    """Returns the stages with the files that only these attributes list, and none of the compiled ones, left out of the tool's stage, and the note that names them."""
    listed = {f.short_path: True for name in compiled for f in getattr(rule_files, name, [])}
    skipped = {f.short_path: True for name in attributes for f in getattr(rule_files, name, []) if f.short_path not in listed}
    return without_paths(resolved, tool, skipped, reason)

def without_paths(resolved, tool, skipped, reason):
    """Returns the stages with these workspace paths left out of the tool's stage, and the note that names them."""
    kept = []
    left_out = []
    for planned in resolved:
        paths = planned["sources"]
        if planned["tool"] == tool:
            left_out += [path for path in paths if path in skipped]
            paths = [path for path in paths if path not in skipped]
        if paths:
            kept.append(planned | {"sources": paths})
    notes = [skip_note(tool, left_out, reason)] if left_out else []
    return kept, notes

def included_reason(attribute):
    """Returns why a tool that needs a whole program or module skips a file that only this attribute lists."""
    return "a file in " + attribute + " does not compile by itself; it is checked where the sources of the target use it"

def included_hook(tool, attribute):
    """Returns the context hook that leaves the files that only this attribute lists out of the tool's stage."""

    def _hook(_target, ctx, resolved, _capability, _what, _shared):
        resolved, notes = without_attributes(ctx.rule.files, resolved, tool, [attribute], ["srcs"], included_reason(attribute))
        return real_context(resolved = resolved, notes = notes)

    return _hook

def default_files_hook(extensions, only_capability = None, except_capability = None):
    def _hook(target, _ctx, _resolved, capability, _what, _shared):
        if only_capability != None and capability != only_capability:
            return real_context()
        if capability == except_capability:
            return real_context()
        return real_context(resolve_lists = [real_resolve_list(target[DefaultInfo].files, extensions)])

    return _hook

def upstream_files(srcs, kind, specs = None):
    """Source recognizer result for an upstream target's srcs, or an ownership error; specs name the classes as in dx_quality_sources for the extensions that alone do not."""
    if srcs == None:
        return struct(files = [], error = "upstream " + kind + " target has no readable srcs; unsupported ownership is unchecked, not clean")
    return struct(files = list(srcs), error = "", specs = specs)
