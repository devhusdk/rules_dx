# Adopting rules_dx In An Existing Bazel Repo

This page helps you add rules_dx to a repo that already builds with Bazel, one
package at a time.

## Steps

1. Commit a clean tree. Then run your tests with plain Bazel. They must pass
   before you start.

   ```sh
   bazel test //...
   ```

   `//...` is a target pattern. It means every target in the repo. A target
   is one thing Bazel can build or test, such as a library or a test.

2. Install `dx` as in the [tutorial](tutorial.md#install).

3. Add rules_dx to `MODULE.bazel`. `MODULE.bazel` is the file at the repo root
   that names your Bazel module and the modules it depends on. Run
   `dx --version`: it stops and prints the line to add, with the version filled
   in:

   ```python
   bazel_dep(name = "rules_dx", version = "...")
   ```

   If the line lands below `rules_cc`, `dx init` moves it above. Bazel prefers
   the toolchains, such as compilers, of the module that comes first.

4. Delete `.bazelversion` if your repo has one. That file names the Bazel that
   Bazelisk runs. `dx init` writes it again with the Bazel that rules_dx needs.

5. Run `dx init` from the directory above your repo, answer its questions, then
   run your tests again:

   ```sh
   cd ..
   dx init my-repo
   cd my-repo
   bazel test //...
   ```

   Until `dx init` has run, do not run Bazel or other `dx` commands in the repo.
   They fail to load rules_dx, because `dx init` also writes the patches that
   rules_dx needs.

   `dx init` lists the files before it writes them. It keeps your `MODULE.bazel`, and adds the
   [`archive_override`](cli/commands/init.md#where-rules_dx-comes-from) that downloads rules_dx. It ends by running
   `dx generate --apply`, which writes `BUILD.bazel` files. Answer no to that
   question to skip the step. Commit `MODULE.bazel.lock`, the file where Bazel records
   the exact versions it resolved.

   `bazel test //...` does not check format, lint or types. To check them in CI,
   see [Run it in CI without installing dx](cli/commands/check.md#run-it-in-ci-without-installing-dx).

6. Build your existing targets through `dx`:

   ```sh
   dx build //pkg/...
   ```

   `//pkg/...` means every target under the `pkg` directory.

7. Move one package. A package is a directory with a `BUILD.bazel` file.
   Change its `load()` lines, which say which `.bzl` file each rule comes from.
   The labels start with `@rules_dx//`. A label is a Bazel name for a file or
   target: `@repo//path:name`.

8. Check the package:

   ```sh
   dx check //pkg/...
   ```

9. Test the package:

   ```sh
   dx test //pkg/...
   ```

10. Move the next package.

## Example

Rust keeps its rule names. Only the load label changes:

```starlark
load("@rules_dx//rust:defs.bzl", "rust_library", "rust_test")
```

Crates from the rules_rust crate_universe hub move to the rules_dx crate hub, as
in [Migrate from crate_universe](https://github.com/devhusdk/rules_dx/blob/main/rust/README.md#migrate-from-crate_universe).

Python changes rule names. `py_library` becomes `python_library` and
`py_test` becomes `python_test`:

```starlark
load("@rules_dx//python:defs.bzl", "python_library", "python_test")
```

For other languages, look up the dx rule in
[Rule names](https://devhusdk.github.io/rules_dx/docs/supported-surface.html#rule-names).

## Roll back

- One package: restore its `load()` lines.
- The rules_dx version: run `dx upgrade --to <version> --apply`
  ([`dx upgrade`](cli/commands/upgrade.md)).
- All of rules_dx:
  1. Restore the `load()` lines of every package you moved. Delete the
     `BUILD.bazel` files that `dx generate` wrote.
  2. In `MODULE.bazel`, delete the `bazel_dep` line, the `include()` of
     `third_party/rules_dx`, and every extension and `use_repo()` that loads
     from `@rules_dx`.
  3. Delete `.dx/` and `third_party/rules_dx/`.
  4. Put your own Bazel version back in `.bazelversion`.
  5. Run `bazel test //...` with plain Bazel.

## Reference

- [`dx init`](cli/commands/init.md): every file init writes and every flag.
