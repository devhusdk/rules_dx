"""Public rego API."""

load(
    "//rego/private:defs.bzl",
    _rego_bench = "rego_bench",
    _rego_library = "rego_library",
    _rego_test = "rego_test",
)

rego_bench = _rego_bench
rego_library = _rego_library
rego_test = _rego_test
