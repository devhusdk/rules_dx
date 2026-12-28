"""The modules that dune writes for each program that links the dune-site package."""

load(":compile.bzl", "TOOLCHAIN_TYPE", "compile_options", "linked_files", "run_compiler", "work_file")
load(":providers.bzl", "OCamlModuleInfo")

visibility(["//ocaml/private"])

_NO_PLUGINS = "this program was built without support for dune plugins that load at run time"

_MODULES = {
    "dune_site__Dune_site_data": """let hardcoded_ocamlpath = "=9:hardcoded"
let stdlib_dir = "=0:"
""",
    "linker/dune_site_backend__Linker": """let load file = failwith (file ^ ": {}")
""".format(_NO_PLUGINS),
    "plugins/dune_site_plugins__Dune_site_plugins_data": """let findlib_predicates_set_by_dune pred =
  match Sys.backend_type, pred with
  | Sys.Native, "native" | Sys.Bytecode, "byte" -> true
  | _, ("ppx_driver" | "mt" | "mt_posix") -> true
  | _ -> false
let already_linked_libraries = []
let builtin_library = []
""",
}

_REPLACED_LIBRARIES = ["dynlink/dune_site_dynlink_linker", "toplevel/dune_site_toplevel_linker"]

def is_dune_site(package):
    """Returns whether programs that link the opam package need the modules dune writes at link time."""
    return package == "dune-site"

def dune_site_libraries(libraries):
    """Returns the libraries of dune-site without those that implement a module compile_dune_site writes."""
    return [library for library in libraries if library not in _REPLACED_LIBRARIES]

def dune_site_interfaces(declare):
    """Returns the .cmi file to take from the installed dune-site package for each module, by its path in the package."""
    return {path + ".cmi": declare(path + ".cmi") for path in _MODULES}

def compile_dune_site(ctx, interfaces):
    """Compiles the modules against the interfaces of dune-site and returns their .cmo or .cmx files and .o files."""
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    native = toolchain.target == "sys"
    modules = []
    for path, code in _MODULES.items():
        name = path.rpartition("/")[2]
        src = work_file(ctx, name + ".ml")
        ctx.actions.write(src, code)
        struct_file = work_file(ctx, name + (".cmx" if native else ".cmo"))
        object = work_file(ctx, name + toolchain.object_ext) if native else None
        run_compiler(
            ctx,
            "CompileDuneSiteModule",
            src,
            compile_options((toolchain.module_compile_opts if native else []) + toolchain.compile_opts, ["-no-bin-annot"]),
            depset(),
            [struct_file] + ([object] if native else []),
            cmi = interfaces[path + ".cmi"],
            native = native,
        )
        modules.append(OCamlModuleInfo(modname = name, struct = struct_file, ofile = object))
    return linked_files(modules)
