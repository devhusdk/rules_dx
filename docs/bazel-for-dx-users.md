# Bazel for dx users

This page explains the Bazel words and messages you meet in your first hour
with `dx`. `dx` runs Bazel for you, so errors use Bazel's terms.

## Workspace, module, package, target, label

- **Workspace** and **module**: your repository root, marked by `MODULE.bazel`,
  which also lists what you depend on.
- **Package**: a directory with a `BUILD.bazel` file.
- **Target**: a named thing in a package, such as a library or a test.
- **Label**: the full name of a target. `//cli/worktree:dx_worktree_test` is
  the target after `:` in the package before it. Inside a package, `:name` is
  enough.
- `//cli/worktree/...` means every target there and below; `//...` means the
  whole repo. Prefer a narrow pattern.

## BUILD files are generated

Run [`dx generate --apply`](cli/commands/generate.md) after you add, move or
delete sources or change imports.

You can hand-edit attributes such as `data`, `env`, `tags`, `size` and
`visibility`; generate keeps them. Source and dependency lists that generate
writes are overwritten on the next run.

## Visibility

A target is private to its package unless `visibility` says otherwise. If you
see `target '//a:lib' is not visible from target '//b:app'`, set it on
`//a:lib`:

```starlark
visibility = ["//b:__pkg__"],   # one package
visibility = ["//b:__subpackages__"],   # a package and everything below
visibility = ["//visibility:public"],   # everyone
```

## Tests run in a sandbox

A test sees only what it declares, in a directory of its own.

- List files in `data`, and open them by their path inside the test's runfiles
  (the files available at run time). `../fixtures/x.json` fails unless it is in
  `data`. `dx` adds `data` for some Python and Perl files; you add the rest.
- `data` files are read-only. Copy them to `TEST_TMPDIR` to change them.
- Your environment variables don't reach tests. Set them with `env` on the
  target, or for one run with `--test_env=NAME` or `--test_env=NAME=value`.
- There is no network unless the test asks, for example with the
  `requires-network` tag.

## Builds without a sandbox

Some commands, such as C++ compiles and Julia precompilation, fail on Linux and
macOS when they can't use a sandbox (with `--spawn_strategy=local`, or a
`no-sandbox` tag without `no-remote`):

```text
JuliaPrecompile spawn, which requires sandboxing due to path mapping, cannot be executed with any of the available strategies
```

To fix it, add this line to `.bazelrc` (rules_xcodeproj doesn't need it):

```text
common --experimental_output_paths=off
```

## Test caching

`(cached) PASSED` means nothing the test reads has changed. To rerun anyway:

```sh
dx test //hello/tests:test_hello -- --nocache_test_results
```

## dx run and bazel run

Both start your program in its runfiles directory, not your current one. To
get back to where you were:

```sh
cd "$BUILD_WORKING_DIRECTORY"
```

The stdout of `dx run` holds only what the program writes; build output goes to
stderr.

## Outputs and logs

- Build outputs are in `bazel-bin/<package>/<target>`. A program that reads
  runfiles has to be started with `dx run` or `bazel run`.
- Test logs are in `bazel-testlogs/<package>/<test>/test.log`.
- Don't edit anything under the `bazel-*` links.

## The Bazel server and disk use

Bazel keeps one background server per repo, so a second command says
`Another command is running` and waits. `bazel shutdown` stops the server, and
[`dx clean --bazel`](cli/commands/clean.md) frees disk.

## Extra targets

Some `dx` rules add targets such as `<name>_upstream` next to yours. Don't
reuse those names, and depend on one only when a guide says so. To list a
package's targets:

```sh
bazel query --output=label_kind //hello:all
```

## Next steps

- [Command reference](cli/commands/README.md)
- [Error codes](https://devhusdk.github.io/rules_dx/docs/error-codes.html)
- [Scope defaults](cli/commands/scope-defaults.md)
- [Adopting rules_dx in an existing Bazel repo](adopting-existing-bazel.md)
