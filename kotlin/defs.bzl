"""Public Kotlin API."""

load("@rules_kotlin//kotlin:core.bzl", _kt_kotlinc_options = "kt_kotlinc_options")
load(
    "//kotlin/private:defs.bzl",
    _kotlin_bench = "kotlin_bench",
    _kotlin_binary = "kotlin_binary",
    _kotlin_fuzz_test = "kotlin_fuzz_test",
    _kotlin_library = "kotlin_library",
    _kotlin_test = "kotlin_test",
)

kotlin_library = _kotlin_library
kotlin_binary = _kotlin_binary
kotlin_test = _kotlin_test
kotlin_bench = _kotlin_bench
kotlin_fuzz_test = _kotlin_fuzz_test
kotlinc_options = _kt_kotlinc_options
