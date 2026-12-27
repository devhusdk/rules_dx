# Julia App

A multi-package Julia report CLI built on the dx wrappers from
`@rules_dx//julia:defs.bzl`.

| Package        | What it shows                                                                                                                |
| -------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `third_party/` | A lockfile hub named `julia_app_deps` with a pure package, `OrderedCollections`, and a binary artifact package, `Bzip2_jll`. |
| `stats/`       | `Stats`, a library over `OrderedCollections` with a `Test` suite.                                                            |
| `archive/`     | `Archive`, a library that calls `libbzip2` from `Bzip2_jll` through `ccall`.                                                 |
| `data/`        | A genrule that turns a TSV into the CSV the CLI reads.                                                                       |
| `cli/`         | `Report`, the `readings` binary, and a `select()` on the `digits` flag.                                                      |
| `diagnostics/` | Rust tests that run the pinned Julia on broken sources and the formatter on the example.                                     |

## Run

```sh
bazel run //julia/tests/fixtures/julia_app/cli:readings
bazel test //julia/tests/fixtures/julia_app/...
bazel test //julia/tests/fixtures/julia_app/... --//julia/tests/fixtures/julia_app/cli:digits=4
```

## Dependencies

`third_party/Project.toml` lists the two packages. `Manifest.toml` pins the
resolved versions and `Manifest.bazel.json` carries the hashes and artifact
URLs that Bazel fetches. `bazel run //julia/tests/fixtures/julia_app/third_party:resolve`
regenerates both after a change, and `resolve_test` fails when they drift.
Nothing is fetched while the module graph is evaluated.

Set `JULIA_LOAD_PATH=@:@stdlib` on `pkg_resolve.jl` if `:resolve` stops at
"Unable to locate installed package".

The `julia_pkg` extension names the repository `julia_app_pkgs`, and
`use_repo` maps it to `julia_app_deps`, so BUILD files say
`@julia_app_deps//:OrderedCollections`.

## Layout

Each library is named after its module and keeps its source in
`src/<Name>.jl` beside a `Project.toml` in `data`.
