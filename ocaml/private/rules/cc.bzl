"""The C libraries of an OCaml link."""

visibility("private")

def _static(library):
    return library.static_library or library.pic_static_library

def _link_name(file):
    return file.basename.removeprefix("lib").removesuffix("." + file.extension)

def _recorded_name(file):
    return "-l" + _link_name(file) if file.basename.startswith("lib") else file.basename

def _dirname(file):
    return file.dirname

def _runtime_dir(file):
    return file.short_path.rpartition("/")[0] or "."

def recorded_libraries(linker_input):
    """Returns the flags that make a .cmxa archive name the static libraries of one linker input."""
    return [flag for library in linker_input.libraries if _static(library) for flag in ("-cclib", _recorded_name(_static(library)))]

def add_c_libraries(args, cc_info, dsos, windows):
    """Adds the C libraries to the arguments of a native link and returns the static and the shared ones."""
    libraries = [library for linker_input in cc_info.linking_context.linker_inputs.to_list() for library in linker_input.libraries]
    static = [_static(library) for library in libraries if _static(library)]
    shared = [library.dynamic_library for library in libraries if library.dynamic_library and not _static(library)] + depset(transitive = dsos).to_list()
    if windows and shared:
        fail("OCaml programs link C libraries statically on Windows, but there is no static library for {}".format(", ".join([library.basename for library in shared])))
    args.add_all(static + shared, before_each = "-ccopt", format_each = "-L%s", map_each = _dirname, uniquify = True)
    args.add_all(static)
    args.add_all(shared, before_each = "-cclib", format_each = "-l%s", map_each = _link_name)
    for directory in depset([_runtime_dir(library) for library in shared]).to_list():
        args.add_all(["-ccopt", "-rpath", "-ccopt", directory])
    return struct(static = static, shared = shared)
