"""Providers the OCaml wrappers export for quality tools. No external loads."""

visibility(["//ocaml", "//ocaml/private/quality", "//ocaml/tests", "//tools/docs/ocaml"])

OCamlCmtInfo = provider(
    doc = "The typed-tree files one OCaml target compiled, for tools that read .cmt and .cmti.",
    fields = {
        "owned": "List of structs (source, cmt, signature, cmti): the hand-written .ml (or None), its .cmt (or None), the hand-written .mli (or None) and its .cmti (or None).",
    },
)

def cmt_entries(srcs, cmts, cmtis):
    """Returns the OCamlCmtInfo.owned entries for one target."""
    impl = [f for f in srcs if f.basename.endswith(".ml")]
    sig = [f for f in srcs if f.basename.endswith(".mli")]
    cmt = cmts[0] if len(cmts) == 1 else None
    cmti = cmtis[0] if len(cmtis) == 1 and sig else None
    if cmt == None and cmti == None:
        return []
    return [struct(
        source = impl[0] if impl and cmt else None,
        cmt = cmt,
        signature = sig[0] if sig and cmti else None,
        cmti = cmti,
    )]

WARNING_OPTS = ["-w", "+a-4-42-70"]

WARNINGS_AS_ERRORS_OPTS = ["-warn-error", "+a"]

_WARNING_FLAGS = ["-alert", "-w", "-warn-error"]

def own_warning_flags(opts):
    """Returns the options in opts that change which warnings the compiler reports or fails on."""
    return [opt for opt in opts if opt.split("=")[0] in _WARNING_FLAGS]

def warning_opts(opts, warnings_as_errors = None):
    """Returns opts with the warning set last; a target with warnings_as_errors = False gets it first and may change it."""
    if warnings_as_errors == False:
        return WARNING_OPTS + opts
    own = own_warning_flags(opts) if type(opts) == "list" else []
    if own:
        fail("opts sets %s, but rules_dx sets the OCaml warnings. Fix the warning in the source, or set warnings_as_errors = False to use your own warning flags." % ", ".join(own))
    return opts + WARNING_OPTS

def bin_annot_opts(opts):
    """Returns opts with -bin-annot added unless the target sets -no-bin-annot or already has -bin-annot."""
    if opts == None:
        return ["-bin-annot"]
    if type(opts) == "list":
        if "-no-bin-annot" in opts or "-bin-annot" in opts:
            return opts
        return opts + ["-bin-annot"]
    return opts + ["-bin-annot"]
