"""Public Python API."""

load(
    "//python/private:defs.bzl",
    _python_bench = "python_bench",
    _python_binary = "python_binary",
    _python_fuzz_test = "python_fuzz_test",
    _python_library = "python_library",
    _python_test = "python_test",
)
load("//python/private:extension.bzl", _python_extension = "python_extension")

python_bench = _python_bench
python_binary = _python_binary
python_extension = _python_extension
python_fuzz_test = _python_fuzz_test
python_library = _python_library
python_test = _python_test
