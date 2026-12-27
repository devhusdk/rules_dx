# Adopt C++ example

C++ tree with a `greet` package and a stdlib-only `solo` package.

```sh
bazel run @rules_dx//dx/launch:dx -- init //cc/tests/fixtures/adopt_cpp/...
bazel run @rules_dx//dx/launch:dx -- generate //cc/tests/fixtures/adopt_cpp/...
bazel build //cc/tests/fixtures/adopt_cpp/...
bazel test //cc/tests/fixtures/adopt_cpp/...
```

Both tests pass (`greet_test`, `pure_test`).

`copts` reaches the compiler exactly as written, so `-std=c++17` here stays C++17. Warnings are errors by default. To allow them on one target, set `warnings_as_errors = False` on it.

See `cc/README.md` for the wrapper contract.
