"""The C libraries of an OCaml link."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core:platform_key.bzl", "target_is_macos", "target_is_windows")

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

def _linkopt(flag, windows):
    """Returns the ocamlopt options that pass one flag of a cc_library to the C linker after the libraries. flexlink takes library names as files and other linker flags after -link."""
    if not windows or not flag.startswith(("-", "/")):
        return ["-cclib", flag]
    name, _, library = flag[1:].partition(":")
    return ["-cclib", library] if name.lower() == "defaultlib" else ["-ccopt", "-link " + flag]

def _c_libraries(cc_info, dsos):
    linker_inputs = cc_info.linking_context.linker_inputs.to_list()
    libraries = [library for linker_input in linker_inputs for library in linker_input.libraries]
    return struct(
        static = [library for library in libraries if _static(library)],
        shared = [library for library in libraries if library.dynamic_library and not _static(library)],
        dsos = depset(transitive = dsos).to_list(),
        linkopts = [flag for linker_input in linker_inputs for flag in linker_input.user_link_flags],
        additional_inputs = [file for linker_input in linker_inputs for file in linker_input.additional_inputs],
    )

def add_c_libraries(args, cc_info, dsos, windows):
    """Adds the C libraries to the arguments of a native link and returns the files the link reads and the shared libraries."""
    libraries = _c_libraries(cc_info, dsos)
    static = [_static(library) for library in libraries.static]
    shared = [library.dynamic_library for library in libraries.shared] + libraries.dsos
    if windows and shared:
        fail("OCaml programs link C libraries statically on Windows, but there is no static library for {}".format(", ".join([library.basename for library in shared])))
    args.add_all(static + shared, before_each = "-ccopt", format_each = "-L%s", map_each = _dirname, uniquify = True)
    args.add_all(static)
    args.add_all(shared, before_each = "-cclib", format_each = "-l%s", map_each = _link_name)
    for flag in libraries.linkopts:
        args.add_all(_linkopt(flag, windows))
    for directory in depset([_runtime_dir(library) for library in shared]).to_list():
        args.add_all(["-ccopt", "-rpath", "-ccopt", directory])
    return struct(inputs = static + shared + libraries.additional_inputs, shared = shared)

def bytecode_c_libraries(ctx, name, cc_info, dsos):
    """Returns the shared C libraries ocamlrun loads for the C libraries of a program: one that links all the static ones, then the shared ones."""
    libraries = _c_libraries(cc_info, dsos)
    shared = [library.dynamic_library for library in libraries.shared] + libraries.dsos
    if not libraries.static + shared:
        return []
    if target_is_windows(ctx):
        fail("{}: bytecode programs cannot link the C libraries of cc_deps on Windows; build with --@rules_dx//ocaml:emitter=sys".format(ctx.label))
    if not libraries.static:
        return shared
    cc_toolchain = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    static = [
        cc_common.create_library_to_link(
            actions = ctx.actions,
            feature_configuration = features,
            cc_toolchain = cc_toolchain,
            static_library = library.static_library,
            pic_static_library = library.pic_static_library,
            alwayslink = True,
        )
        for library in libraries.static
    ]
    linked = cc_common.link(
        name = name,
        actions = ctx.actions,
        feature_configuration = features,
        cc_toolchain = cc_toolchain,
        linking_contexts = [cc_common.create_linking_context(linker_inputs = depset([cc_common.create_linker_input(
            owner = ctx.label,
            libraries = depset(static + libraries.shared),
            user_link_flags = libraries.linkopts + (["-Wl,-undefined,dynamic_lookup"] if target_is_macos(ctx) else []),
            additional_inputs = depset(libraries.additional_inputs),
        )]))],
        output_type = "dynamic_library",
    ).library_to_link
    return [linked.resolved_symlink_dynamic_library or linked.dynamic_library] + shared
