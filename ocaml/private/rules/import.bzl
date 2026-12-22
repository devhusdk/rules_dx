"""The ocaml_import rule: one prebuilt OCaml package from the toolchain distribution."""

load(":deps.bzl", "deps_depset")
load(":providers.bzl", "OCamlArchiveInfo", "OCamlDepsInfo")

visibility("public")

def _ocaml_import_impl(ctx):
    archive = ctx.file.archive
    return [
        DefaultInfo(),
        OCamlArchiveInfo(archive = archive),
        OCamlDepsInfo(
            sigs = deps_depset(ctx.files.sigs),
            cli_link_deps = deps_depset([archive]),
            archives = deps_depset([archive]),
            afiles = deps_depset(ctx.files.afiles),
            paths = deps_depset([ctx.files.sigs[0].dirname]),
        ),
        OutputGroupInfo(archive = depset([archive])),
    ]

ocaml_import = rule(
    implementation = _ocaml_import_impl,
    doc = "Imports one prebuilt OCaml package: its archive and interfaces.",
    attrs = {
        "archive": attr.label(allow_single_file = True, mandatory = True, doc = "The .cma or .cmxa archive."),
        "afiles": attr.label_list(allow_files = True, doc = "The .a files a .cmxa archive links."),
        "sigs": attr.label_list(allow_files = True, mandatory = True, allow_empty = False, doc = "The .cmi and .cmx files modules compile against."),
    },
    provides = [OCamlArchiveInfo, OCamlDepsInfo],
)
