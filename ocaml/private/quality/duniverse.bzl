"""The OCaml duniverse zanuda, bisect_ppx and odoc build from, so dune is bootstrapped once."""

load("@dx_pins_data//:dx_ocaml.bzl", "DATA")
load("//ocaml/private/toolchain:pins.bzl", "DUNE")

visibility(["//ocaml/private/toolchain", "//ocaml/tests"])

REPO = "dx_ocaml_tools_duniverse"

PACKAGES = [
    {
        "dir": "dune_src",
        "license": "MIT",
        "name": "dune",
        "sha256": DUNE.sha256,
        "url": DUNE.urls[0],
        "version": DUNE.version,
    },
] + [
    package | {"dir": name, "name": name}
    for name, package in DATA["duniverse"].items()
]

PATCHES = [
    "//ocaml/private/quality:patches/astring.dune.patch",
    "//ocaml/private/quality:patches/base.no-bash.patch",
    "//ocaml/private/quality:patches/bisect_ppx.1-ppxlib-0.36.patch",
    "//ocaml/private/quality:patches/bisect_ppx.2-function-cases.patch",
    "//ocaml/private/quality:patches/bisect_ppx.3-runtime-no-unix.patch",
    "//ocaml/private/quality:patches/bisect_ppx.4-driver.patch",
    "//ocaml/private/quality:patches/fmt.dune.patch",
    "//ocaml/private/quality:patches/fpath.dune.patch",
    "//ocaml/private/quality:patches/mtime.dune.patch",
    "//ocaml/private/quality:patches/ocaml_intrinsics_kernel.clang-attribute.patch",
    "//ocaml/private/quality:patches/ppx_expect_nobase.static-version-check.patch",
    "//ocaml/private/quality:patches/ptime.dune.patch",
    "//ocaml/private/quality:patches/tyxml.no-seq.patch",
    "//ocaml/private/quality:patches/uutf.dune.patch",
    "//ocaml/private/quality:patches/zanuda.1-no-plugins.patch",
    "//ocaml/private/quality:patches/zanuda.2-cmt-list.patch",
    "//ocaml/private/quality:patches/zanuda.3-source-alias.patch",
]
