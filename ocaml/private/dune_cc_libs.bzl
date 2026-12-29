"""The C libraries that dune packages compile and link with."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//ocaml/private/toolchain:ocaml.bzl", "archive_ext")

visibility("private")

_ANY_MINIMUM_VERSION = "9999"

DuneCcLibsInfo = provider(
    doc = "The C libraries a dune package and the packages it needs link with.",
    fields = {"archives": "A depset of static archives, each named as the linker flag of its library names it."},
)

def _pkg_config(cc_libs):
    return Label("//ocaml/private/toolchain:pkg_config") if cc_libs else None

DUNE_CC_LIBS_ATTRS = {
    "cc_libs": attr.string_keyed_label_dict(providers = [CcInfo], doc = "The C libraries the package needs, by the name it gives pkg-config, for example {\"openssl\": \"@openssl//:ssl\"}. Each needs a static version."),
    "_pkg_config": attr.label(default = _pkg_config, cfg = "exec", allow_files = True),
}

def _archive(library):
    return library.pic_static_library or library.static_library

def _linked(target):
    linker_inputs = target[CcInfo].linking_context.linker_inputs.to_list()
    return struct(
        libraries = [library for linker_input in linker_inputs for library in linker_input.libraries],
        linkopts = [flag for linker_input in linker_inputs for flag in linker_input.user_link_flags],
    )

def _link_names(archives):
    """Returns a different linker name for each archive."""
    names = {}
    taken = {}
    for archive in archives:
        base = archive.basename.removesuffix("." + archive.extension).removesuffix(".pic").removeprefix("lib").removesuffix("_upstream")
        name = base
        count = 1
        for _ in archives:
            if name not in taken:
                break
            count += 1
            name = "{}_{}".format(base, count)
        taken[name] = True
        names[archive] = name
    return names

def _compile_flags(label, context, windows):
    spaced = [define for define in context.defines.to_list() if " " in define]
    if spaced:
        fail("{}: dune cannot pass a C define with a space: {}".format(label, ", ".join(spaced)))
    folders = [
        ("-I", context.includes),
        ("/clang:-iquote" if windows else "-iquote", context.quote_includes),
        ("/imsvc" if windows else "-isystem", depset(transitive = [context.system_includes, context.external_includes])),
    ]
    return [flag + "$ROOT/" + folder for flag, listed in folders for folder in listed.to_list()] + ["-D" + define for define in context.defines.to_list()]

def dune_cc_libs(ctx, windows):
    """Declares the files that give dune the C libraries of cc_libs, and returns what the dune step and the OCaml programs need of them."""
    linked = {name: _linked(target) for name, target in ctx.attr.cc_libs.items()}
    for name, target in ctx.attr.cc_libs.items():
        shared = [library.dynamic_library.basename for library in linked[name].libraries if not _archive(library)]
        if shared or not linked[name].libraries:
            fail("{}: cc_libs needs a static library for {}, but {} has {}".format(ctx.label, name, target.label, ", ".join(shared) or "no library"))
    merged = cc_common.merge_cc_infos(cc_infos = [target[CcInfo] for target in ctx.attr.cc_libs.values()])
    linker_inputs = merged.linking_context.linker_inputs.to_list()
    libraries = [library for linker_input in linker_inputs for library in linker_input.libraries]
    names = _link_names([_archive(library) for library in libraries])
    folder = ctx.label.name + "_cc_libs"
    prefix = "" if windows else "lib"
    links = {archive: ctx.actions.declare_file("{}/{}{}{}".format(folder, prefix, name, archive_ext(windows))) for archive, name in names.items()}
    for archive, link in links.items():
        ctx.actions.symlink(output = link, target_file = archive)
    modules = []
    for name, own in linked.items():
        module = ctx.actions.declare_file("{}/pkgconfig/{}.pc".format(folder, name))
        flags = ["-l" + names[_archive(library)] for library in own.libraries] + own.linkopts
        ctx.actions.write(module, "Name: {name}\nDescription: {name}\nVersion: {version}\nLibs: {flags}\n".format(name = name, version = _ANY_MINIMUM_VERSION, flags = " ".join(flags)))
        modules.append(module)
    tools = ctx.files._pkg_config
    return struct(
        archives = links.values(),
        compile_flags = _compile_flags(ctx.label, merged.compilation_context, windows),
        env = {
            "PKG_CONFIG": "$ROOT/" + tools[0].path,
            "PKG_CONFIG_LIBDIR": "$ROOT/" + modules[0].dirname,
        } if tools else {},
        inputs = depset(modules + tools, transitive = [merged.compilation_context.headers]),
        libraries = [
            cc_common.create_library_to_link(actions = ctx.actions, static_library = links[_archive(library)], alwayslink = library.alwayslink)
            for library in libraries
        ],
        linker_inputs = linker_inputs,
    )

def dune_cc_env(context, archives, compile_flags, windows):
    """Returns the environment of a dune step in which the C compiler gets the flags and the linker finds the archives and what instrumented ones need."""
    env = context.env
    folders = depset(["$ROOT/" + archive.dirname for archive in archives.to_list()]).to_list()
    if windows:
        return env | {
            "DX_OCAML_MSVC_CL": " ".join([env["DX_OCAML_MSVC_CL"]] + compile_flags),
            "LIB": ";".join([env["LIB"]] + folders),
        }
    search = ["-L" + folder for folder in folders]
    if folders:
        search += context.coverage_link_flags
    return env | {
        "CONDA_OCAML_CC": " ".join([env["CONDA_OCAML_CC"]] + compile_flags),
        "CONDA_OCAML_MKDLL": " ".join([env["CONDA_OCAML_MKDLL"]] + search),
        "CONDA_OCAML_MKEXE": " ".join([env["CONDA_OCAML_MKEXE"]] + search),
    }
