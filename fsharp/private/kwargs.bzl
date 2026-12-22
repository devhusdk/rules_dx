"""The FSharp.Core dependency every F# wrapper adds."""

visibility(["//fsharp/tests"])

FSHARP_CORE = Label("@nuget//fsharp.core")

def fsharp_with_core(kwargs):
    """Returns kwargs with FSharp.Core in deps unless deps is a select or already lists it."""
    deps = kwargs.get("deps") or []
    if type(deps) != "list":
        return kwargs
    for dep in deps:
        label = str(dep).lower()
        if label.endswith("//fsharp.core") or label.endswith(":fsharp.core"):
            return kwargs
    return dict(kwargs, deps = deps + [FSHARP_CORE])
