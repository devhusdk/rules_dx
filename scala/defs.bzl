"""Public Scala API."""

load(
    "//scala/private:defs.bzl",
    _scala_bench = "scala_bench",
    _scala_binary = "scala_binary",
    _scala_fuzz_test = "scala_fuzz_test",
    _scala_library = "scala_library",
    _scala_test = "scala_test",
    _twirl_library = "twirl_library",
)

scala_library = _scala_library
scala_binary = _scala_binary
scala_test = _scala_test
scala_fuzz_test = _scala_fuzz_test
scala_bench = _scala_bench
twirl_library = _twirl_library
