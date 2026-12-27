# C++ pantry example

A multi-package C++17 app. It has a menu report binary, a templated `group_sum`, a `fmt` dependency, a generated `build_config.h` header and a `menu.csv` resource found through runfiles.

| Package | Role                                                                      |
| ------- | ------------------------------------------------------------------------- |
| `core`  | Menu parser, `group_sum` template, generated `build_config.h`, `menu.csv` |
| `app`   | `pantry` binary and report formatter                                      |

```sh
bazel build //cc/tests/fixtures/cpp_app/...
bazel test //cc/tests/fixtures/cpp_app/...
bazel run //cc/tests/fixtures/cpp_app/app:pantry
bazel run //cc/tests/fixtures/cpp_app/app:pantry -- path/to/menu.csv
```

Without a path, `pantry` reads the packaged `menu.csv` through runfiles, so the binary runs from any directory. A relative path resolves against the directory you ran `bazel run` from.

Exit codes: `0` ok, `3` runfiles unavailable, `4` menu file missing or malformed. `exit_codes_test` runs the binary through each code.

`fmt` is a pinned `http_archive` declared in `MODULE.bazel`. Tests use GoogleTest. `pantry_output_test` runs the binary and compares its report.

`diagnostics_test` compiles and lints files with a syntax error, a type error and a lint finding, and expects each to fail.
