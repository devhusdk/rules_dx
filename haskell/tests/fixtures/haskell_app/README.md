# Haskell App

A small stock tool that shows the Haskell rules with an external Hackage
dependency, a generated source, a C foreign call and a build flag.

- `stock` parses `name,quantity,price` lines with `Data.List.Split.splitOn`,
  imports a C checksum through `foreign import ccall`, and gets its version
  from a generated `Stock/Version.hs`.
- `cli` builds the `stockctl` binary, which reads stdin and exits 0 on valid
  input, 2 on a malformed line and 4 when a quantity exceeds the limit.

## Build, run and test

```sh
bazel build //haskell/tests/fixtures/haskell_app/...
printf 'lamp,4,1250\n' | bazel run //haskell/tests/fixtures/haskell_app/cli:stockctl
bazel test //haskell/tests/fixtures/haskell_app/...
```

## The limit flag

The string flag `//haskell/tests/fixtures/haskell_app/cli:limit` selects the quantity limit
compiled into `stockctl` through `-DSTOCK_LIMIT`. It defaults to `60`.

```sh
bazel test //haskell/tests/fixtures/haskell_app/... --//haskell/tests/fixtures/haskell_app/cli:limit=144
```

## The pinned dependency

`split` 0.2.5 comes from Hackage. `third_party/cabal.lock.json` pins its
hash and `.cabal` revision, and the `cabal.lock` tag in the root
`MODULE.bazel` turns that file into the `@haskell_app_hackage` hub, which
builds each package with `haskell_cabal_library`. Its license is
BSD-3-Clause. Refresh the pin with
`bazel run //haskell/private/tools/lock -- --dir haskell/tests/fixtures/haskell_app/third_party`.

`//haskell/tests/fixtures/haskell_app/cli:report_without_split` imports `Data.List.Split`
without declaring the dependency. It is tagged `manual`, and building it fails
with `Could not find module`. `:compile_failures_test` in the same package
checks that.

The example is qualified on `linux_x86_64` only. Targets are skipped elsewhere.
