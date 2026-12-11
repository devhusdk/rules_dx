# Scope defaults

Use this page to see which targets a dx command runs on when you name none, and how to narrow it.

A scope tells a command what to work on. It is a Bazel label such as `//cli:dx`, a pattern such as `//cli/...` for every target under `cli/`, a file or directory, or one of the `--here` and `--affected` flags. A target is one buildable unit, such as a library, a binary or a test.

```sh
dx lint --here
dx build //cli/...
dx test --affected
dx check --affected --output=json
```

## Defaults by command

| Command | No scope means |
| --- | --- |
| `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `check`, `security`, `license` | `//...`. Pass `--affected` for only what your changes reach. |
| `generate` | The whole repo. |
| `docs` | The docs sites, shards, and API trees under `//...`. |
| `update` | Every set. Or pass `set`, `set:package`, a label, or a path. `<set:package> <version>` takes one package and one version. |
| `run` | A runnable scope. With none, dx runs the only executable target in the repo, or lists up to 10 to pick from. |
| `deploy` | Exactly one main-workspace label. |
| `watch` | A watchable command plus its scopes. |
| `init` | An optional directory. |
| `completion` | Exactly one shell. |
| `clean`, `status`, `upgrade`, `worktree` | No scopes. |

## Scope shapes

- Labels and patterns: `//...`, `//pkg:target`. Only `dx run` accepts `@repo//...`.
- Files and directories: workspace-relative paths. A file resolves to the rules that use it. A file that a `.bazelrc` flag names, or one that reaches such a target, resolves to its owning targets only, and dx prints a `next:` line to run `dx check --affected` to re-check everything that reads it. A directory becomes `//dir/...`. Paths with control characters are refused.
- `--here`: the current directory tree, as `//path/...` (`//...` at the root). Under `bazel run` it uses `BUILD_WORKING_DIRECTORY`. It does not combine with scopes. Accepted by `build`, `test`, `coverage`, `fetch`, `bench`, `fuzz`, `lint`, `typecheck`, `format`, `generate`, `check`, `security`, `license`, and `docs`.
- `--affected`: the targets your changes reach. `format` and the format phase of `check` use only the targets that read a changed file. `lint` and the lint phase of `check` add the targets that depend on those directly. `generate` and the generate phase of `check` use the directories of the changed files, without the packages below them and without the directories `.bazelignore` or a `# gazelle:exclude` directive leaves out, except a lock set's directory. With `--apply`, `format`, `lint`, `typecheck`, and the other phases of `check` write only the changed files and the `BUILD` file of each one's package. A `MODULE.bazel.lock` change that only rewrites the `bzlTransitiveDigest` or `usagesDigest` of a module extension selects nothing. It does not combine with `--here`. With scopes, `build`, `test`, `coverage`, `fetch`, `lint`, `typecheck`, `format`, and `check` keep only the affected targets inside them, so `dx test --affected //svc/...` runs the affected tests under `//svc`; `generate`, `security`, and `license` reject scopes with it. Accepted by `build`, `test`, `coverage`, `fetch`, `lint`, `typecheck`, `format`, `generate`, `check`, `security`, and `license`. `docs` rejects it.

Targets that do not fit the target platform are skipped by `build`, `test`, `coverage`, `lint`, `typecheck`, `format`, and `check`. Skipped tests report `skipped`. Pass `-- --noskip_incompatible_explicit_targets` to fail on them. `dx run` fails on them.

## `--affected`

Changes are the diff from the merge-base with the base branch, plus staged, unstaged, and untracked files. The base branch is `--base <ref>` when given, else `base` under `[affected]` in [dx.toml](config.md), else the default branch (`origin/HEAD`, else `origin/main`, `main`, `origin/master`, `master`). A rename counts both paths. `--since <ref>` replaces the merge-base with that ref, for example `dx test --affected --since HEAD~1` for the last commit only. `--since` without `--affected` is a usage error, and a ref that names no commit exits `2`. In a subdirectory workspace, changes outside it are ignored.

Each changed file maps to the targets that use it as an input, then to their reverse dependencies in `//...`: the targets that depend on them. Build, test, coverage, typecheck and the matching `check` phases keep targets tagged `manual`. Format and the direct lint scope leave them out. A file no target uses, such as a README that no `srcs` or `glob` names, selects nothing. A new file that a `glob` picks up selects the target that uses the glob.

- `format` and the format phase of `check` keep only the targets that read a changed file: the rules that own it, the rules that use a `filegroup` or `genrule` that owns it or a file such a rule generates, and the rules that take one of those, or an `alias` of one, as `crate`, `upstream`, `beam`, `beam_files_dir`, `dx_tfm_variants`, or `aspect_hints`, such as a Rust test of a library.
- `lint` and the lint phase of `check` keep those targets plus the targets that depend on them directly. They keep all reverse dependencies with `--lint-scope closure` or when a dependency version changes. `typecheck` and the test phase of `check` keep all reverse dependencies. Format, lint and typecheck leave out `filegroup`, `genquery`, `genrule`, `starlark_doc_extract` and `test_suite` targets, which report no findings. A format, lint or typecheck phase with no targets prints `no affected targets` and runs nothing.
- `test` and `coverage` keep only test targets.
- `security` and `license` keep only targets a dependency set owns. `security` still runs the secrets scan when any file changed.
- `check --affected` runs the checks, then the affected tests. `check --apply --affected` skips the tests.
- When the changes select `//...` and `whole_repo_tests` under `[affected]` in [dx.toml](config.md) names a test target, `test`, `coverage` and the test phase of `check` run only that target, the coverage phase of `check` is skipped, `coverage` checks no `[coverage]` minimum, and `build` only analyzes `//...` (`--nobuild`). The other phases of `check` keep `//...`.
- With no changes or no affected targets, dx prints `no affected targets` and exits `0`. With `--diff`, the line goes to stderr and stdout stays empty.

### What widens the scope

| Change | Selects |
| --- | --- |
| `BUILD` or `BUILD.bazel` | Every target in its package plus reverse dependencies. |
| An added `BUILD` | Its package, or the tree under it when the directory is new, and the package that held its files before, plus reverse dependencies. |
| A deleted `BUILD` | The package that now holds its files, plus reverse dependencies. |
| A deleted file | The targets that still name it, else its package plus reverse dependencies. Nothing when the package has no targets or the file was in no package. |
| A file no target uses, inside or outside a package | Nothing. |
| A file that reaches a target a `.bazelrc` passes to a build setting, such as `.dx/config/typos/base.toml` through `--@rules_dx//config:config_typos=//.dx:typos` | Its owning targets and the targets that read the setting, plus reverse dependencies. Lint and format aspects that read the setting do not widen. `//...` when a toolchain reads the setting. |
| A file that reaches a target another `.bazelrc` flag names, such as a toolchain, platform, or an attribute of a `--aspects` aspect | `//...`. |
| A file that reaches a target a dx lint, typecheck, or format aspect attribute names, such as a linter binary | `//...` for `lint`, `typecheck`, `format`, and the `check` phases other than generate and test. `test`, `coverage`, `build`, and the generate and test phases of `check` keep the owning targets plus reverse dependencies. |
| `.bzl` or `.scl` | The packages that load it, plus reverse dependencies. When a root module extension or `use_repo_rule` loads it, also the users of that extension's repos. When a dx aspect file loads it, directly or through other `.bzl` files, also every target that aspect checks, but only for the commands that run the aspect. `lint`, `format`, and `typecheck` run their own aspects, `check` runs all three, and `docs` runs the docs aspects. A file that only one language's aspect file loads selects only that language's targets. A file shared by many languages' aspects selects the targets of all of them, which can be `//...`. `//...` when a `--aspects` aspect or a toolchain or platform package uses it, when the extension's repos are registered as toolchains, named in a `.bazelrc` or by an aspect attribute, or passed by label to another `MODULE.bazel` call, or when a BUILD or `.bzl` file does not parse. |
| `Cargo.lock` named by `crate.from_cargo` | The users of the changed crates. Another lock or an unreadable lock: `//...`. |
| Any lock or `go.mod` named by an extension tag | `//...` when another module in the graph also uses that extension (such as `rules_go` with `go_deps`), when a module's patch makes an edit listed under [Patches](#patches), when a module has a non-registry override, or when the extension's repos are passed by label to another `MODULE.bazel` call. Most real extension edits fall here. |
| `pnpm_lock` named by `npm.npm_translate_lock` | The users of the changed packages. A change to top-level settings: `//...`. |
| `maven_install.json` | The users of the changed artifacts. |
| `go.mod` and `go.sum` named by `go_deps.from_file` | Every user of a `go_deps` repo. `replace`, `exclude`, `go`, or `toolchain` edits: `//...`. |
| Root `MODULE.bazel`, a `*.MODULE.bazel` it includes, or `MODULE.bazel.lock` | Changed or added `bazel_dep`s and changed overrides: the repos of those modules and their dependents. Changed extension tags, added `use_repo` names, and changed `use_repo_rule` calls: the repos of that extension or rule. Changed `go_deps` tags, including in `dev_dependency = True` usages, select every `go_deps` repo. Changed extension entries in `MODULE.bazel.lock`: the repos of that extension. Each plus reverse dependencies. `//...` when a module registers toolchains from the changed extension's repos (such as `go_sdk` or `python.toolchain`), when another module also uses the changed extension, when a module's patch makes an edit listed under [Patches](#patches), when the extension's module has no `MODULE.bazel` in the registry lock, or when a changed repo is passed by label to another call, `inject_repo`, or `override_repo`. Comment and layout edits select nothing. |
| A file that an extension tag, `use_repo_rule` call, or override in `MODULE.bazel` names by label (such as `requirements_lock.txt` or a patch) | The repos of that extension, rule, or module, plus reverse dependencies. |
| Any other edit to the root `MODULE.bazel`, such as `register_toolchains`, a removed `bazel_dep` or `use_repo` name, or a call dx cannot read | `//...`. |
| The root `.bazelrc` or a file it imports, when the edit only changes comments, layout, or flags that do not change outputs (such as `--jobs`, `--disk_cache`, `--remote_cache`, `--color`, or `--show_progress`) | The targets that use the file as an input. |
| The root `.bazelversion`, `.bazeliskrc`, `.bazelignore` or `REPO.bazel`, any other edit to the root `.bazelrc` or a file it imports, a file a module extension reads (a `FILE:` entry under `recordedInputs` in `MODULE.bazel.lock`), or a file `MODULE.bazel` names by label for an extension dx cannot resolve | `//...`. |
| A nested `MODULE.bazel` or `MODULE.bazel.lock`, a `*.MODULE.bazel` the root does not include, or a `.bazelrc*` file the root `.bazelrc` does not import | Nothing, unless a target uses it as an input. |
| A `local_path_override` path outside the workspace | `//...`. |
| Any `pnpm-lock.yaml`, `package-lock.json`, `go.mod`, `go.sum`, `go.work`, `go.work.sum`, `maven_install.json`, or `requirements_lock.txt` when dx cannot read every `MODULE.bazel` value | `//...`. |

A module change also widens to `//...` when the lock does not list the version, an override hides the `MODULE.bazel` of a changed module or patches it as listed under [Patches](#patches), a changed module or a module that depends on it registers toolchains, a changed module uses an extension outside its deps, a root `register_toolchains` or `register_execution_platforms` call names a changed repo, or dx cannot read a cached module file. In registry modules, `dev_dependency = True` `bazel_dep`s and `register_toolchains` or `register_execution_platforms` calls do not count. CI that restores the repository cache keeps the narrow selection.

### Patches

dx reads each patch that a `single_version_override` or `multiple_version_override` applies. It looks at the lines a patch adds or removes in a `MODULE.bazel` file. When such a line is inside a call or other statement that spans several lines, dx also reads the first line of that statement. When the patch does not show that first line, dx reads the whole statement from the module's `MODULE.bazel` in the repository cache.

- A changed line with `bazel_dep` or `_override`: `//...`. Removing a whole one-line `bazel_dep` call does not widen.
- A changed line with `register_`, `use_extension`, `use_repo_rule`, or `include`: `//...` when the patched module changed, or when the change touches an extension that a module other than the root owns.
- A changed line inside a statement whose first line the patch does not show, when the module has no single cached `MODULE.bazel` or the patch does not match it: `//...`.
- `patch_cmds` do not widen.
- A patch dx cannot read: `//...`.

Other patch edits do not widen.

### Output

dx prints `dx: affected: resolving changes since <sha>` and then a summary on stderr. It names each widening and its reason, for example `dx: affected: 4 targets from 1 changed files since 1a2b3c4d5e6f; widened to //app:all (loads tools/defs.bzl)`. `--quiet`, `--diff`, and `--output=json` print neither.

`--output=json` adds `affected` to `command_started` with `base`, `changed_files`, `targets`, `widened` (a list of `scope` and `reason`), `whole_repo`, true when the changes select every target, and `resolved_by`. `resolved_by` is `files` when dx planned from git and its caches alone, and `bazel` when it had to run Bazel, which starts a Bazel server if none is running. dx caches the rule graph in `.dx/local`, keyed by the BUILD, `.bzl` and MODULE files, the names of all other files, the Bazel options and the dx and Bazel binaries. Slots of one `dx worktree` pool share these entries, so a slot whose tree another slot already planned needs no Bazel. Then `check --affected` runs every test, or only the tests of `whole_repo_tests` when [dx.toml](config.md) sets it. `check --affected` adds `tests`. With `--coverage`, `tests` lists the tests of the `test` phase and `coverage_tests` the tests of the `coverage` phase.

With `--plan-only` on `build`, `test`, `coverage` or `check`, `--output=json` prints `command_started` with `affected`, then `command_finished`, and text prints one affected target per line on stdout. Nothing is built, linted or tested, and the exit code is `0`. `--plan-only` takes no build slot, so it never waits behind builds in other worktrees.

### Errors

All exit `2` unless noted.

- Not in a git checkout: `<dir> is not inside a git work tree`.
- No default branch: `cannot find the default branch: expected origin/HEAD, main, or master`.
- Shallow checkout: run `git fetch --unshallow` or pass explicit scopes.
- A failed `bazel query`: `query_failed`. A query that cannot start emits `query_launch_failed` and exits `1`.
- `--affected` with `--here`, or with scopes on `generate`, `security`, `license`, or `deploy`.
- `--base` with `--since`, or without `--affected`.
- `--plan-only` without `--affected`.
