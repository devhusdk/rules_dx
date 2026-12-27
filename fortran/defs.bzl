"""Public Fortran API."""

load(
    "//fortran/private:defs.bzl",
    _fortran_binary = "fortran_binary",
    _fortran_library = "fortran_library",
    _fortran_test = "fortran_test",
)
load("//tools/docs/fortran:defs.bzl", _fortran_docs = "fortran_docs")

fortran_library = _fortran_library
fortran_binary = _fortran_binary
fortran_test = _fortran_test
fortran_docs = _fortran_docs
