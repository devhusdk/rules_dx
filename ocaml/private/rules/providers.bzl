"""Providers the OCaml rules pass between targets. No external loads."""

visibility("public")

def _defaults(fields):
    def init(**kwargs):
        unknown = [key for key in kwargs if key not in fields]
        if unknown:
            fail("unexpected fields: " + ", ".join(unknown))
        return dict(fields, **kwargs)

    return init

OCamlArchiveInfo = provider(
    doc = "One OCaml archive.",
    fields = {"archive": "The .cma or .cmxa file."},
    init = _defaults({"archive": None}),
)[0]

OCamlDepsInfo = provider(
    doc = "The compiled files of an OCaml target and of everything it depends on.",
    fields = {
        "sigs": "depset of the files a compile reads: .cmi files, and .cmx files it may inline from.",
        "cli_link_deps": "depset of the modules and prebuilt archives a link names, in link order.",
        "archives": "depset of prebuilt .cma or .cmxa files.",
        "afiles": "depset of the .a files of .cmxa files.",
        "ofiles": "depset of the .o files of .cmx files.",
        "cc_dsos": "depset of shared C libraries.",
        "dllibs": "depset of the shared C stubs ocamlrun loads.",
    },
    init = _defaults({key: depset() for key in ["sigs", "cli_link_deps", "archives", "afiles", "ofiles", "cc_dsos", "dllibs"]}),
)[0]

OCamlLibraryInfo = provider(
    doc = "The modules one OCaml library groups.",
    fields = {
        "manifest": "depset of the library's own modules, unarchived.",
        "ofiles": "depset of the .o files of the library's own .cmx files.",
    },
    init = _defaults({"manifest": [], "ofiles": []}),
)[0]

OCamlModuleInfo = provider(
    doc = "One compiled OCaml module.",
    fields = {
        "modname": "The module name.",
        "struct": "The .cmo or .cmx file.",
        "ofile": "The .o file of a .cmx file.",
        "aliases": "The OCamlModuleInfo of each module that only names the siblings of this one.",
    },
    init = _defaults({"modname": None, "struct": None, "ofile": None, "aliases": []}),
)[0]

OCamlMemberInfo = provider(
    doc = "The place of one OCaml module or signature in its library.",
    fields = {
        "library": "The library's module name.",
        "name": "The name the library's other modules use.",
        "modname": "The name the compiler uses.",
    },
)

OCamlSignatureInfo = provider(
    doc = "One compiled OCaml signature.",
    fields = {
        "cmi": "The .cmi file.",
        "cmti": "The .cmti file.",
        "xmo": "Whether cross-module optimisation is on; False means -opaque.",
        "aliases": "The OCamlModuleInfo of each module that only names the siblings of this one.",
    },
    init = _defaults({"cmi": None, "cmti": None, "xmo": None, "aliases": []}),
)[0]

OCamlExecutableInfo = provider(
    doc = "Marks an executable OCaml rules accept as a ppx.",
    fields = {"dllibs": "The shared C stubs of a bytecode executable, all in one directory."},
    init = _defaults({"dllibs": []}),
)[0]
