"""Public Fortran API."""

load(
    "//fortran/private:defs.bzl",
    _fortran_bench = "fortran_bench",
    _fortran_binary = "fortran_binary",
    _fortran_fuzz_test = "fortran_fuzz_test",
    _fortran_library = "fortran_library",
    _fortran_test = "fortran_test",
)

fortran_bench = _fortran_bench
fortran_library = _fortran_library
fortran_binary = _fortran_binary
fortran_test = _fortran_test
fortran_fuzz_test = _fortran_fuzz_test
