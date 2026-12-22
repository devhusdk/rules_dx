"""Providers the OCaml rules pass between targets. No external loads."""

visibility("public")

def _defaults(fields):
    def init(**kwargs):
        unknown = [key for key in kwargs if key not in fields]
        if unknown:
            fail("unexpected fields: " + ", ".join(unknown))
        return dict(fields, **kwargs)

    return init

_DEPSETS = ["sigs", "cli_link_deps", "link_archives_deps", "archives", "afiles", "astructs", "structs", "ofiles"]

OCamlArchiveInfo = provider(
    doc = "One OCaml archive.",
    fields = {"archive": "The .cma or .cmxa file."},
    init = _defaults({"archive": None}),
)[0]

OCamlCcInfo = provider(
    doc = "The C libraries of an OCaml target, split by whether an archive already records them.",
    fields = {
        "direct": "CcInfo of the C libraries the link names itself.",
        "archived": "CcInfo of the C libraries an archive already names.",
    },
    init = _defaults({"direct": None, "archived": None}),
)[0]

OCamlCodepsInfo = provider(
    doc = "The files a ppx adds to the modules it rewrites.",
    fields = {
        "sigs": "depset of .cmi files.",
        "cli_link_deps": "depset of .cmo or .cmx files the link names.",
        "link_archives_deps": "depset of archives and modules the link names.",
        "structs": "depset of .cmo or .cmx files.",
        "ofiles": "depset of the .o files of .cmx files.",
        "archives": "depset of .cma or .cmxa files.",
        "afiles": "depset of the .a files of .cmxa files.",
        "astructs": "depset of modules inside archives.",
        "cmts": "depset of .cmt files.",
        "cmtis": "depset of .cmti files.",
        "paths": "depset of include directories.",
        "ccdeps": "depset of C libraries.",
        "ccinfo": "One merged CcInfo.",
        "jsoo_runtimes": "depset of js_of_ocaml runtime files.",
    },
    init = _defaults({key: [] for key in _DEPSETS + ["cmts", "cmtis", "paths", "jsoo_runtimes"]}),
)[0]

OCamlDepsInfo = provider(
    doc = "The compiled files of an OCaml target and of everything it depends on.",
    fields = {
        "modname": "The module name.",
        "cmi": "The .cmi file.",
        "sig": "The .cmi file.",
        "struct": "The .cmo or .cmx file.",
        "cli_link_deps": "depset of modules outside archives, in link order.",
        "link_archives_deps": "depset of archives and modules, in link order.",
        "submodule": "The module name without a namespace prefix.",
        "sigs": "depset of .cmi files.",
        "structs": "depset of .cmo or .cmx files.",
        "ofiles": "depset of the .o files of .cmx files.",
        "archives": "depset of .cma or .cmxa files.",
        "afiles": "depset of the .a files of .cmxa files.",
        "astructs": "depset of modules inside archives; inputs, never named on the link line.",
        "cmxs": "depset of .cmxs plugins.",
        "cmts": "depset of .cmt files.",
        "cmtis": "depset of .cmti files.",
        "srcs": "depset of the sources as compiled.",
        "cc_dsos": "List of depsets of shared C libraries.",
        "jsoo_runtimes": "depset of js_of_ocaml runtime files.",
        "resolvers": "depset of namespace resolver modules.",
        "xmo": "Whether cross-module optimisation is on; False means -opaque.",
        "paths": "depset of include directories.",
        "ppx_codeps": "depset of files a ppx adds.",
        "ppx_codep_paths": "depset of include directories a ppx adds.",
    },
    init = _defaults({key: None for key in [
        "modname",
        "cmi",
        "sig",
        "struct",
        "cli_link_deps",
        "link_archives_deps",
        "submodule",
        "sigs",
        "structs",
        "ofiles",
        "archives",
        "afiles",
        "astructs",
        "cmxs",
        "cmts",
        "cmtis",
        "srcs",
        "cc_dsos",
        "jsoo_runtimes",
        "resolvers",
        "xmo",
        "paths",
        "ppx_codeps",
        "ppx_codep_paths",
    ]}),
)[0]

OCamlImportInfo = provider(
    doc = "Marks a prebuilt OCaml package.",
    fields = {"name": "The package name."},
    init = _defaults({"name": None}),
)[0]

OCamlLibraryInfo = provider(
    doc = "The modules one OCaml library groups.",
    fields = {
        "name": "The library name.",
        "manifest": "depset of the library's own modules, unarchived.",
        "ofiles": "depset of the .o files of the library's own .cmx files.",
    },
    init = _defaults({"name": None, "manifest": [], "ofiles": []}),
)[0]

OCamlModuleInfo = provider(
    doc = "One compiled OCaml module.",
    fields = {
        "modname": "The module name.",
        "label_name": "The name part of the target label.",
        "namespaced": "Whether the module is in a namespace.",
        "ns_resolver": "The namespace resolver module.",
        "mlsrc": "The .ml file.",
        "cmi": "The .cmi file.",
        "cmti": "The .cmti file.",
        "struct": "The .cmo or .cmx file.",
        "ofile": "The .o file of a .cmx file.",
        "cmt": "The .cmt file.",
        "xmo": "Whether cross-module optimisation is on.",
    },
    init = _defaults({key: None for key in ["modname", "label_name", "namespaced", "ns_resolver", "mlsrc", "cmi", "cmti", "struct", "ofile", "cmt", "xmo"]}),
)[0]

OCamlNsResolverInfo = provider(
    doc = "The resolver module of an OCaml namespace.",
    fields = {
        "tag": "A marker for tests.",
        "files": "depset of the resolver's files.",
        "paths": "depset of include directories.",
        "submodules": "List of the namespace's module names.",
        "import_as": "dict from label to imported name.",
        "ns_import_as": "dict from label to imported namespace name.",
        "ns_merge": "List of labels of merged namespaces.",
        "stem": "The stem of the resolver source.",
        "resolver_src": "The resolver .ml file.",
        "fs_prefix": "The file name prefix of renamed modules.",
        "modname": "The resolver module name.",
        "ns_fqn": "The full namespace name.",
        "prefixes": "List of the namespace prefix segments.",
        "cmi": "The .cmi file.",
        "struct": "The .cmo or .cmx file.",
        "ofile": "The .o file.",
    },
    init = _defaults({
        "tag": None,
        "files": [],
        "paths": [],
        "submodules": [],
        "import_as": [],
        "ns_import_as": [],
        "ns_merge": [],
        "prefixes": [],
        "stem": None,
        "resolver_src": None,
        "fs_prefix": None,
        "modname": None,
        "ns_fqn": None,
        "cmi": None,
        "struct": None,
        "ofile": None,
    }),
)[0]

OCamlMergedDepsInfo = provider(
    doc = "The deps of several OCaml targets merged into one set.",
    fields = {
        "sigs": "depset of .cmi files; inputs, never on the command line.",
        "cli_link_deps": "depset of .cmo or .cmx files the link names.",
        "link_archives_deps": "depset of archives and modules the link names.",
        "archives": "depset of archives.",
        "astructs": "depset of modules inside archives.",
        "structs": "depset of modules outside archives.",
        "afiles": "depset of the .a files of .cmxa files.",
        "ofiles": "depset of the .o files of .cmx files.",
        "mli": "The .mli files an .ml compile needs.",
        "cmxs": "The .cmxs plugins.",
        "cmts": "The .cmt files.",
        "cmtis": "The .cmti files.",
        "srcs": "The source files.",
        "cc_dsos": "The shared C libraries.",
        "paths": "depset of include directories.",
        "jsoo_runtimes": "depset of js_of_ocaml runtime files.",
        "runfiles": "One merged runfiles object.",
    },
    init = _defaults({key: [] for key in _DEPSETS + ["mli", "cmxs", "cmts", "cmtis", "srcs", "cc_dsos", "paths", "jsoo_runtimes", "runfiles"]}),
)[0]

OCamlRuntimeInfo = provider(
    doc = "One OCaml runtime library.",
    fields = {
        "name": "The runtime name.",
        "sys": "Whether the runtime ships with the compiler.",
        "rt": "Label of the runtime file.",
        "deps": "Labels of the deps that carry C libraries.",
    },
    init = _defaults({"name": None, "sys": False, "rt": None, "deps": None}),
)[0]

OCamlSignatureInfo = provider(
    doc = "One compiled OCaml signature.",
    fields = {
        "cmi": "The .cmi file.",
        "cmti": "The .cmti file.",
        "mli": "The .mli file.",
        "xmo": "Whether cross-module optimisation is on; False means -opaque.",
    },
    init = _defaults({"cmi": None, "cmti": None, "mli": None, "xmo": None}),
)[0]

OCamlTestInfo = provider(
    doc = "Marks an OCaml test.",
    fields = {"name": "The test name."},
    init = _defaults({"name": None}),
)[0]

OpamInstallInfo = provider(
    doc = "The files an opam package installs.",
    fields = {
        "archives": "depset of .cma or .cmxa files and their .a files.",
        "sigs": "depset of .cmi files.",
        "structs": "depset of .cmo or .cmx files and their .o files.",
        "cmts": "depset of .cmt and .cmti files.",
        "srcs": "depset of source files.",
        "ccinfo": "One CcInfo.",
    },
    init = _defaults({key: None for key in ["archives", "sigs", "structs", "cmts", "srcs", "ccinfo"]}),
)[0]

OCamlPpxExecutableInfo = provider(doc = "Marks a ppx executable.", fields = [])

OCamlPpxModuleInfo = provider(doc = "Marks a ppx module.", fields = [])

OCamlExecutableInfo = provider(doc = "Marks an executable OCaml rules accept as a ppx.", fields = [])

OCamlNsInfo = provider(
    doc = "Marks an OCaml namespace.",
    fields = {"marker": "The marker name."},
)

OCamlNsSubmoduleInfo = provider(
    doc = "Marks a module inside an OCaml namespace.",
    fields = {"ns_fqn": "The full namespace name."},
)

OCamlSdkInfo = provider(
    doc = "An installed OCaml SDK.",
    fields = {
        "path": "Absolute path of the SDK.",
        "ocamlos": "The OS the SDK runs on.",
        "ocamlarch": "The architecture the SDK runs on.",
        "root_file": "A file in the SDK root.",
        "libs": "List of the standard library .a files.",
        "headers": "List of the .h files assembly sources may include.",
        "srcs": "List of the standard library sources.",
        "package_list": "A file that lists the standard library packages.",
        "tools": "List of the SDK programs other than ocaml.",
        "ocaml": "The ocaml program.",
    },
)
