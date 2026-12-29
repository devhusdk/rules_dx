"""Shared entry rules of the executable wrappers: which file is main, and which inputs are missing."""

visibility(["//apple/...", "//core/...", "//csharp/...", "//cuda/...", "//d/...", "//dart/...", "//deploy/...", "//dotnet/...", "//elixir/...", "//erlang/...", "//flutter/...", "//fsharp/...", "//go/...", "//javascript/...", "//julia/...", "//lua/...", "//msix/...", "//ocaml/...", "//perl/...", "//php/...", "//powershell/...", "//python/...", "//qt/...", "//ruby/...", "//rust/...", "//typescript/...", "//zig/..."])

def dx_main_candidates(name, ext, dirs = []):
    """Returns the paths tried when main is unset: the name's stem, then each dir."""
    stem = name.split("/")[-1] + ext
    return [stem] + [d + "/" + stem for d in dirs]

def dx_rejection(kind, name, problem):
    """Returns problem as the rejection of the target name in the package that calls the macro."""
    return "{} //{}:{} {}".format(kind, native.package_name(), name, problem)

def dx_main_rejection(kind, name, candidates):
    """Returns the rejection for a rule without a main."""
    return dx_rejection(kind, name, "has no main; add {} or set main.".format(" or ".join([str(c) for c in candidates])))

def dx_srcs_rejection(kind, name, srcs):
    """Returns the rejection for a rule whose only input is srcs and that has none, or None."""
    if srcs:
        return None
    return dx_rejection(kind, name, "needs srcs.")

def dx_require_srcs(kind, name, srcs):
    """Fails when a rule whose only input is srcs has none."""
    rejection = dx_srcs_rejection(kind, name, srcs)
    if rejection != None:
        fail(rejection)

def _without_colon(label):
    return label.removeprefix(":") if type(label) == "string" else label

def _external(label):
    return type(label) != "string" or label.startswith("@") or label.startswith("//")

def dx_infer_main(kind, name, main, srcs, candidates, srcs_only = False, own_files = False):
    """Returns main, or the one candidate in srcs, or the one on disk unless srcs_only, or the one candidate below any directory in srcs, or the only src. own_files keeps labels out of the match below a directory. A src is returned as it is listed."""
    if main != None:
        return main
    listed = srcs if type(srcs) == "list" else []
    found = [src for src in listed if _without_colon(src) in candidates]
    if not found and not srcs_only:
        found = native.glob(candidates, allow_empty = True)
    if not found:
        suffixes = tuple([sep + c for c in candidates for sep in (":", "/")])
        found = [src for src in listed if str(src).endswith(suffixes) and not (own_files and _external(src))] or listed
    if len(found) == 1:
        return found[0]
    fail(dx_main_rejection(kind, name, candidates))

def dx_require_plain_list(kind, name, attr, value):
    """Fails when value is a select() at an attribute whose entries the macro reads while the package loads."""
    if type(value) == "select":
        fail(dx_rejection(kind, name, "takes a plain list as {}, not select(), because the macro reads each entry while the package loads.".format(attr)))

def dx_srcs_with(srcs, main):
    """Returns srcs with main added when it is missing. A select() is returned as it is, so it must list main."""
    if type(srcs) == "select":
        return srcs
    listed = list(srcs or [])
    return listed if main in listed else listed + [main]

def dx_entry_quality_srcs(main, srcs, extra = None):
    """Returns the sources an executable owns: main, then srcs, then extra, once each. A select() is added as it is, and srcs with one must list main itself."""
    if type(srcs) == "select":
        return srcs + extra if extra else srcs
    selected = extra if type(extra) == "select" else []
    owned = {}
    for src in ([main] if main != None and not _external(main) else []) + list(srcs or []) + list([] if selected else extra or []):
        owned.setdefault(_without_colon(src), src)
    return owned.values() + selected
