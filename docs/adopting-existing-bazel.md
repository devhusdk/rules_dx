# Adopting rules_dx In An Existing Bazel Repo

This page helps you add rules_dx to a repo that already builds with Bazel, one
package at a time.

## Steps

1. Commit a clean tree, and check that your tests pass with plain Bazel:

   ```sh
   bazel test //...
   ```

2. Install `dx` as in the [tutorial](tutorial.md#install).

3. Add rules_dx to `MODULE.bazel`. `dx --version` stops and prints the line to
   add, with the version filled in:

   ```python
   bazel_dep(name = "rules_dx", version = "...")
   ```

4. Delete `.bazelversion` if you have one. `dx init` writes the Bazel version
   rules_dx needs.

5. Run `dx init` from the directory above your repo, then test again:

   ```sh
   cd ..
   dx init my-repo
   cd my-repo
   bazel test //...
   ```

   Don't run Bazel or other `dx` commands in the repo before this: `dx init`
   writes patches that rules_dx needs to load. It lists the files before
   writing them, keeps your `MODULE.bazel` (moving the rules_dx line above
   `rules_cc` if needed, so its compilers win), and ends by writing
   `BUILD.bazel` files with `dx generate --apply`. Answer no to that question
   to skip it. Commit `MODULE.bazel.lock`.

   To check format, lint and types in CI too, see
   [Run it in CI without installing dx](cli/commands/check.md#run-it-in-ci-without-installing-dx).

6. Move one package (a directory with a `BUILD.bazel` file) at a time. Point
   its `load()` lines at `@rules_dx//`, then check and test it:

   First move and rename its tests to match the [test layout](#test-layout).

   ```sh
   dx generate --apply pkg
   dx check //pkg/...
   dx test //pkg/...
   ```

## Test layout

Each language has one place and name for tests. When `dx generate` finds a test
elsewhere, it stops and names the file, often with the `git mv` command that
fixes it:

```sh
mkdir -p tests && git mv src/demo/core_test.py tests/test_core.py
```

| Language               | Where tests go                                                                              |
| ---------------------- | ------------------------------------------------------------------------------------------- |
| C and C++              | `*_test.c` or `*_test.cc`                                                                   |
| C#, F#                 | a `tests/` or `test/` folder, or a `<Name>.Tests` or `<Name>.Test` project next to the code |
| Dart                   | `*_test.dart` under `test/`                                                                 |
| Elixir                 | `*_test.exs` under `test/`                                                                  |
| Erlang                 | `*_tests.erl` in `test/`                                                                    |
| Go                     | `*_test.go`, next to the code                                                               |
| Haskell, OCaml         | under `test/` or `tests/`                                                                   |
| Java, Kotlin, Scala    | `src/test/java/`, `src/test/kotlin/` or `src/test/scala/`                                   |
| JavaScript, TypeScript | `<name>.test.ts` (or `.test.js`), next to the file; not `.spec` or `_test`                  |
| Perl                   | `*.t` under `t/` or `xt/`                                                                   |
| PHP                    | under `tests/` or `test/`                                                                   |
| Python                 | `tests/test_*.py`                                                                           |
| Ruby                   | `*_spec.rb` under `spec/`, `*_test.rb` under `test/`                                        |
| Rust                   | unit tests in a `#[cfg(test)]` module in the file, others in `tests/*.rs`                   |
| Swift                  | under `Tests/<Name>Tests/`, or a `testTarget` with its own `path`                           |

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

`python_test` runs pytest, so
[add `pytest` to your dependencies](https://github.com/devhusdk/rules_dx/blob/main/python/README.md#dependencies).
For a test that is a plain script, set `runner = "plain"`.

For other languages, look up the dx rule in
[Rule names](https://devhusdk.github.io/rules_dx/docs/supported-surface.html#rule-names).

## Roll back

- One package: restore its `load()` lines.
- The rules_dx version: run `dx upgrade --to <version> --apply`
  ([`dx upgrade`](cli/commands/upgrade.md)).
- All of rules_dx. `git grep -l rules_dx` lists what is left:
  1. In your `BUILD.bazel` files, restore the `load()` lines of every package
     you moved, and delete the targets `dx generate` added with their
     `@rules_dx` `load()` lines. Delete the `BUILD.bazel` files it created.
  2. In `MODULE.bazel`, delete the `bazel_dep` line, its `archive_override`,
     the `include()` of `third_party/rules_dx`, and every extension and
     `use_repo()` that loads from `@rules_dx`.
  3. Delete `.dx/` and `third_party/rules_dx/`.
  4. Delete the files `dx init` created that run `dx`:
     `.github/workflows/ci.yml` and `dx-update.yml`, `.envrc`,
     `.devcontainer/`, and the `dx` block in `AGENTS.md`.
  5. Put your own Bazel version back in `.bazelversion`.
  6. Run `bazel test //...` with plain Bazel.

## Reference

- [`dx init`](cli/commands/init.md): every file init writes and every flag.
