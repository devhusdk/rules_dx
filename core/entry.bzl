"""Shared entry rules of the executable wrappers: which file is main, and which inputs are missing."""

visibility(["//core/...", "//csharp/...", "//d/...", "//dart/...", "//elixir/...", "//flutter/...", "//fsharp/...", "//go/...", "//javascript/...", "//julia/...", "//lua/...", "//ocaml/...", "//perl/...", "//php/...", "//powershell/...", "//python/...", "//ruby/...", "//rust/...", "//typescript/...", "//zig/..."])

def dx_main_candidates(name, ext, dirs = []):
    """Returns the paths tried when main is unset: the name's stem, then each dir."""
    stem = name.split("/")[-1] + ext
    return [stem] + [d + "/" + stem for d in dirs]

def dx_main_rejection(kind, name, candidates):
    """Returns the rejection for a rule without a main."""
    return "{} //{}:{} has no main; add {} or set main.".format(kind, native.package_name(), name, " or ".join([str(c) for c in candidates]))

def dx_srcs_rejection(kind, name, srcs):
    """Returns the rejection for a rule whose only input is srcs and that has none, or None."""
    if srcs:
        return None
    return "{} //{}:{} needs srcs.".format(kind, native.package_name(), name)

def dx_require_srcs(kind, name, srcs):
    """Fails when a rule whose only input is srcs has none."""
    rejection = dx_srcs_rejection(kind, name, srcs)
    if rejection != None:
        fail(rejection)

def dx_infer_main(kind, name, main, srcs, candidates, srcs_only = False):
    """Returns main, or the one candidate in srcs, or the one on disk unless srcs_only, or the only src."""
    if main != None:
        return main
    listed = srcs if type(srcs) == "list" else []
    found = [c for c in candidates if c in listed]
    if not found and not srcs_only:
        found = native.glob(candidates, allow_empty = True)
    if len(found) == 1:
        return found[0]
    if not found and len(listed) == 1 and type(listed[0]) == "string":
        return listed[0]
    fail(dx_main_rejection(kind, name, candidates))

def _external(label):
    return type(label) != "string" or label.startswith("@") or label.startswith("//")

def _without_colon(label):
    return label.removeprefix(":") if type(label) == "string" else label

def dx_entry_quality_srcs(main, srcs, extra = None):
    """Returns the sources an executable owns: main, then srcs, then extra, once each."""
    owned = {}
    for src in ([main] if main != None and not _external(main) else []) + list(srcs or []) + list(extra or []):
        owned.setdefault(_without_colon(src), src)
    return owned.values()
