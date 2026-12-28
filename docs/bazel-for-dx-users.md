# Bazel for dx users

This page explains the Bazel words and messages you meet in your first hour
with `dx`, and what to do about each. `dx` runs Bazel for you, so its output
and errors use Bazel's terms.

rules_dx is tested with the Bazel that `.bazelversion` names.

## Workspace, module, package, target, label

- **Workspace** and **module**: the repository root, marked by
  `MODULE.bazel`. The file names your module and the modules it depends on.
- **Package**: a directory that contains a `BUILD.bazel` file.
- **Target**: a named thing in a package, such as a library or a test.
- **Label**: the full name of a target: `//cli/worktree:dx_worktree_test`.
  `//` is the module root, the part before `:` is the package, the part after
  is the target name. Inside a package, `:name` is enough.
- `//cli/worktree/...` means every target in that package and below.
  `//...` means every target in the repo. Prefer a narrow
  pattern:

```sh
dx test //cli/worktree/...
```

## BUILD files are generated

Run `dx generate --apply` after you add, move, or delete source files or
change imports. It writes the `BUILD.bazel` files. See
[generate](cli/commands/generate.md).

- Safe to hand-edit: attributes dx does not own, such as `data`, `env`,
  `tags`, `size`, and `visibility`. Keep them next to the target; generate
  keeps them.
- Do not hand-edit: source lists and dependency lists that generate writes.
  The next `dx generate --apply` overwrites your change.

## Visibility

Targets are private to their package unless `visibility` says otherwise.
The error looks like `target '//a:lib' is not visible from target '//b:app'`.
Fix it on the target being used:

```starlark
visibility = ["//b:__pkg__"],   # one package
visibility = ["//b:__subpackages__"],   # a package and everything below
visibility = ["//visibility:public"],   # everyone
```

## Tests run in a sandbox

A test sees only what it declares, in a directory of its own. Bazel calls
the files a target can read at run time its runfiles.

- Files: list them in `data`. They appear under the test's runfiles
  directory. Read them through the runfiles library or a path relative to the
  test's working directory.
- dx fills in `data` for Python tests in a `test` or `tests` directory, for
  `conftest.py` and `__init__.py` packages, and for Perl. Add only what it does
  not find.
- A path such as `../fixtures/x.json` fails. Put `x.json` in `data` (or in a
  target listed in `data`) and open it by its path inside the runfiles.
- Python's `Path(__file__).resolve()`, Ruby's `__dir__` and Perl's
  `$FindBin::RealBin` stay in the runfiles too, so they find only files in
  `data`. In a test you start with `bazel run` they give the path in your
  project, where a debugger looks for your breakpoints.
- A test can't change the files in `data`: they are read-only in the sandbox.
  Copy them to the directory in `TEST_TMPDIR` and change the copy.
- Environment variables are not passed through. Set fixed ones with `env`
  on the target, or pass one for a single run with
  `--test_env=NAME` (value from your shell) or `--test_env=NAME=value`.
- There is no network by default. A test that needs it must say so, for
  example with the `requires-network` tag.

## Builds without a sandbox

Bazel normally runs each command in a sandbox, a separate directory with only
the files the command declares. The way it runs a command is called a strategy,
and the `local` strategy uses no sandbox.

On Linux and macOS, some commands, such as C++ compiles and the precompilation
of Julia packages, fail if `local` is the only strategy Bazel can use for them.
This can happen
with `--spawn_strategy=local`, or with `no-sandbox` but not `no-remote` in the
`tags` of the target:

```text
JuliaPrecompile spawn, which requires sandboxing due to path mapping, cannot be executed with any of the available strategies
```

To fix it, add this line to `.bazelrc`:

```text
common --experimental_output_paths=off
```

You do not need this line for rules_xcodeproj.

## Test caching

`(cached) PASSED` means the inputs of the test did not change since the last
pass, so Bazel did not run it again. This is correct and not a stale result.

To force a rerun, pass `--nocache_test_results` to Bazel after `--`:

```sh
dx test //hello:hello_test -- --nocache_test_results
```

To rerun after changing only an env var, pass it with `--test_env`. Changing
a file listed in `data` reruns the test by itself.

## dx run and bazel run

`dx run` and `bazel run` start the program from its runfiles directory, not
from your current directory. Relative paths you pass in the program resolve
there. To find where you started, read `BUILD_WORKING_DIRECTORY`:

```sh
cd "$BUILD_WORKING_DIRECTORY"
```

When you pipe or capture the stdout of `dx run`, you get only what the program
writes. What the build writes goes to stderr.

## Outputs and logs

- Build outputs: `bazel-bin/<package>/<target>`.
  Bazel writes no `<target>.runfiles` directory next to them. Start a program
  that reads its runfiles with `dx run` or `bazel run`.
- Test logs: `bazel-testlogs/<package>/<test>/test.log`. Failures print the
  path at the end of the run.
- The `bazel-*` entries in the repo root are symlinks into Bazel's output
  directory. Do not edit them. The `.gitignore` that `dx init` writes already
  lists them.

## The Bazel server and disk use

Bazel keeps one background server per repo. A second Bazel command in the
same repo waits with `Another command is running`; wait for it or stop the
first. The server holds memory between commands. It exits after idle time, or
stop it with `bazel shutdown`.

Build outputs and caches grow over time. `dx clean --bazel` frees disk; see
[clean](cli/commands/clean.md).

## Generated targets dx adds

A dx macro adds targets next to yours. They show up in `bazel query` and in
error messages. Most take the name of your target plus a suffix, such as
`<name>_upstream`. Do not reuse their names in the same package. Depend on one
only when a guide names it, such as `<name>_archive` of a deploy rule.

To list every target in a package:

```sh
bazel query --output=label_kind //hello:all
```

## Next steps

- [Command reference](cli/commands/README.md): every `dx` command and flag.
- [Error codes](https://devhusdk.github.io/rules_dx/docs/error-codes.html): what each
  dx error code means and what to do next.
- [Scope defaults](cli/commands/scope-defaults.md): what `//...` and
  `--here` select.
- [Adopting rules_dx in an existing Bazel repo](adopting-existing-bazel.md).
