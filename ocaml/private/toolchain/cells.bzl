"""The exec constraints of each pinned OCaml cell."""

load("//core:platform_table.bzl", "platform_constraints")
load(":pins.bzl", "OCAML_CELLS")

visibility(["//ocaml/private"])

# Why: each cell's toolchain holds binaries for that platform; these are its exec constraints, not a restriction on a check.
OCAML_PLATFORM_CELLS = {cell: struct(exec_compatible_with = platform_constraints(cell)) for cell in OCAML_CELLS}
