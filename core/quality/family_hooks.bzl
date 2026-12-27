"""Hook helpers shared by the quality family files."""

load("//core/quality:pipeline.bzl", "drop_pipeline_tool")
load("//core/quality:real_core.bzl", "real_context", "real_resolve_list")

visibility(["//bicep/...", "//cc/...", "//core/...", "//dart/...", "//dotnet/...", "//erlang/...", "//go/...", "//haskell/...", "//java/...", "//javascript/...", "//julia/...", "//kubernetes/...", "//lua/...", "//ocaml/...", "//perl/...", "//php/...", "//python/...", "//ruby/...", "//rust/...", "//scala/...", "//swift/...", "//terraform/..."])

def stage(files, inputs, rel, f):
    """Stages f at rel for the tool and lists it as an action input."""
    files.append((rel, f))
    inputs.append(f)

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
