# Command Reference

This page shows you how to run any `dx` command: the flags every command shares, what dx prints and what the exit code means.

## Run a command

```sh
dx build //...
dx test //app/... -- --test_output=errors
dx lint //pkg/...
dx lint //... --output=json
```

Put the [global shim](#global-shim) on your PATH as `dx`. `dx` flags go after the command name, and everything after `--` goes to Bazel unchanged.

A few Bazel words:

- A **target** is one thing Bazel can build, test or run. A `BUILD.bazel` file declares targets.
- A **package** is a directory with a `BUILD.bazel` file, plus the files under it that no other package owns.
- A **label** names one target: `//app:server` is `server` in the package `app`.
- A **pattern** names many targets: `//app/...` is everything under `app`, `//...` is everything.

`dx <command> --help` lists a command's flags, and [Command flags](https://devhusdk.github.io/rules_dx/docs/command-flags.html) lists them all on one page.

## Commands

- [`dx build`](build.md): build targets.
- [`dx test`](test.md): run tests.
- [`dx coverage`](coverage.md): collect LCOV coverage.
- [`dx bench`](bench.md): run `dx-bench` tests and print their numbers.
- [`dx fetch`](fetch.md): download what targets need, for offline builds.
- [`dx run`](run.md): build and run a target.
- [`dx deploy`](deploy.md): dry run deploy targets, or publish with `--apply`.
- [`dx lint`](quality.md): run linters.
- [`dx typecheck`](quality.md): run type checkers.
- [`dx format`](quality.md): check or rewrite formatting.
- [`dx check`](check.md): run generate, format, lint and typecheck in order.
- [`dx clean`](clean.md): reset the rebuildable state in `.cache/dx`.
- [`dx generate`](generate.md): update BUILD files with Gazelle.
- [`dx sync`](sync.md): select the tools and generated sources, and refresh the IDE files.
- [`dx security`](audit.md): run the security audit.
- [`dx license`](audit.md): run the license audit.
- [`dx add`](add.md): add a package and refresh its lock.
- [`dx remove`](remove.md): remove a package and refresh its lock.
- [`dx update`](update.md): check, list and apply dependency updates. [Dependency sets](dependency-sets.md) lists what it can update.
- [`dx docs`](docs.md): build and serve the docs site.
- [`dx fuzz`](fuzz.md): run fuzz targets for a time budget.
- [`dx init`](init.md): set up a workspace.
- [`dx status`](status.md): report workspace status.
- [`dx completion`](completion.md): print shell completions.
- [`dx upgrade`](upgrade.md): move the rules_dx version.
- [`dx watch`](watch.md): rebuild on changes.
- [`dx worktree`](worktree.md): lease warm checkout slots for agents.
- [`dx config`](config.md): copy a tool's config to edit it, and show what you changed.

Most commands that take `--apply` only check until you add it. To work without network, see [Offline builds](fetch.md#offline-builds).

## Scopes

A scope tells a command what to work on: a label, a pattern, a file or a directory. Files and directories turn into the targets that use them. Paths are relative to the workspace root. `app/...` means the same as `app`.

```sh
dx test //app:server_test
dx lint app/server.py
dx lint --here
```

No scope means `//...`. `--here` uses the directory you are in and doesn't combine with scopes. See [Scope Defaults](scope-defaults.md) for each command's shapes.

## Global Flags

| Flag                             | What it does                                                            |
| -------------------------------- | ----------------------------------------------------------------------- |
| `-h`, `--help`                   | Print help.                                                             |
| `-V`, `--version`                | Print the dx version. Only on `dx` itself.                              |
| `--workspace <dir>`              | Run in another workspace.                                               |
| `-q`, `--quiet`                  | Hide summaries.                                                         |
| `-v`, `--verbose`                | Show more logs.                                                         |
| `--color auto\|always\|never`    | Color output. Default `auto`.                                           |
| `--bazel-startup-option <token>` | Pass `--output_base=<path>` or `--output_user_root=<path>`. Repeatable. |

## Shared Flags

These mean the same on every command that takes them.

| Flag                             | What it does                                                                          | Commands                                                                                                                                       |
| -------------------------------- | ------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `-o`, `--output text\|json`      | Output format. See [Output](#output).                                                 | Every command except `completion`.                                                                                                             |
| `--report <format>=<dest>`       | Write a report file. Repeatable.                                                      | `build`, `test`, `coverage`, `lint`, `typecheck`, `check`, `security`, `license`.                                                              |
| `--fail-on info\|warning\|error` | Lowest finding severity that fails the run. Default `warning`.                        | `lint`, `typecheck`, `format`, `check`, `security`, `license`, `coverage`, `update --outdated`.                                                |
| `--apply`                        | Write the changes instead of only checking.                                           | `lint`, `typecheck`, `format`, `generate`, `check`, `clean`, `add`, `remove`, `update`, `deploy`, `init`, `upgrade`, `watch`.                  |
| `--diff`                         | Print the edits as a patch.                                                           | `lint`, `typecheck`, `format`, `generate`, `check`.                                                                                            |
| `--here`                         | Scope to the current directory tree.                                                  | See [Scope shapes](scope-defaults.md#scope-shapes).                                                                                            |
| `--offline`                      | No network. Builds use only what [`dx fetch`](fetch.md) or an earlier run downloaded. | `build`, `test`, `coverage`, `bench`, `run`, `fuzz`, `check`, `lint`, `typecheck`, `format`, `security`, `license`, `add`, `remove`, `update`. |
| `--debug`, `--release`           | Build in debug or release mode.                                                       | `build`, `test`, `bench`, `run`, `deploy`, `fetch`, `watch`.                                                                                   |
| `--platform <name>`              | Build for another platform. See [Platforms](build.md#platforms).                      | `build`, `test`, `coverage`, `bench`, `run`.                                                                                                   |
| `--all-platforms`                | Build each target for every platform it lists.                                        | `build`.                                                                                                                                       |
| `--timings`                      | Print where build time went.                                                          | `build`, `test`, `coverage`, `run`.                                                                                                            |

`dx watch` passes some of these to the command it watches. See [`dx watch`](watch.md#flags).

## Reports

`--report <format>=<dest>` writes one report file; repeat it for more. Relative paths start at the workspace root, parent directories must exist, and two reports can't share a path. Write them to a folder git ignores, or `dx generate` takes them for project files.

```sh
dx lint //... --report sarif=out/lint.sarif
dx test //... --report junit=out/junit.xml --report failures=out/failures.json
```

| Command                         | Formats                                                          |
| ------------------------------- | ---------------------------------------------------------------- |
| `build`                         | `failures`                                                       |
| `test`                          | `junit`, `failures`, `results`                                   |
| `coverage`                      | `lcov`, `sources`, `failures`, `results`                         |
| `lint`, `typecheck`, `security` | `sarif`                                                          |
| `check`                         | `sarif`, `results`, and with `--coverage` also `lcov`, `sources` |
| `license`                       | `sarif`                                                          |

## Output

The default `text` output is for people. A failed command names an error code on stderr. It then says why that happens, and a `next:` line says what to do.

`--output json` prints one JSON object per line on stdout, and logs go to stderr. An `error` event has an `explanation` of its `code` and a `next` step. `dx completion` prints text only.

```sh
dx lint //... --output=json
```

- Every object has an `event` name and a `schema` with `major` and `minor`. Accept new fields and any `minor`, reject an unknown `major`.
- The stream runs from `command_started` to `command_finished`, which carries `exit_code` and `status` (`ok` or `failed`).
- An `error` event has a `path` (and `line` when known) when a file is the problem, and the `exit_code` of a program dx ran if that failed.

The schema is [`cli/output/schema/events.schema.json`](https://github.com/devhusdk/rules_dx/blob/main/cli/output/schema/events.schema.json).

When a coding agent runs dx, the default output is `json` (except in CI). dx sees an agent when one of `CLAUDECODE`, `CODEX_THREAD_ID`, `CODEX_SANDBOX`, `CURSOR_AGENT`, `GEMINI_CLI`, `QWEN_CODE`, `AMP_CURRENT_THREAD_ID`, `AUGMENT_AGENT`, `OPENCODE`, `COPILOT_CLI`, `AI_AGENT`, `AGENT` or `GOOSE_TERMINAL` is set. Agents should also see [`dx worktree`](worktree.md).

## Exit Codes

| Code                  | Meaning                                                                            |
| --------------------- | ---------------------------------------------------------------------------------- |
| `0`                   | Success.                                                                           |
| `1`                   | A check failed, or the command failed.                                             |
| `2`                   | Usage error: a bad flag, scope or owner.                                           |
| `3`                   | Tests failed.                                                                      |
| `4`                   | No tests in the scope you named.                                                   |
| `36`                  | Infrastructure failure, such as a host I/O error.                                  |
| Bazel's code          | Bazel failed and dx passes its code on. `dx <command> --help` lists them.          |
| `1` after success     | A dx-owned Bazel call lost Bazel state. See [Bazel State Loss](#bazel-state-loss). |
| `101`                 | dx crashed.                                                                        |
| `128` plus the signal | A signal stopped dx. Ctrl-C gives `130`.                                           |

## Bazel State Loss

dx watches for Bazel throwing away its server or analysis cache, because that makes the next build slow. It prints a `dx: error:` or `dx: warning:` line, and with `--output json` a `diagnostic` event with `tool` `bazel` and one of these rules:

| Rule                       | What happened                                                                                     |
| -------------------------- | ------------------------------------------------------------------------------------------------- |
| `bazel_server_restarted`   | Bazel killed its server: startup options or Bazel version differ, or it didn't respond.           |
| `bazel_analysis_discarded` | A build option changed, or `--discard_analysis_cache` ran. The message names the changed options. |
| `bazel_action_conflict`    | Two actions write the same file, or one output path is a prefix of another.                       |

When dx itself caused it, a successful run exits `1`. Otherwise it only reports, and `command_finished` counts it in `diagnostics`. To keep your cache, put options you always use in `.bazelrc` instead of passing them after `--`.

## Disk Space

Outside CI, dx warns (`disk_low`) when a disk it uses has less than 20 GiB free. Set `DX_DISK_WARN_BELOW_BYTES` to change that, and free space with:

```sh
dx clean --disk --apply
```

The `.dx/bazelrc` preset from `dx init` limits Bazel's caches:

| Cache                                    | Limit                                          |
| ---------------------------------------- | ---------------------------------------------- |
| Repository downloads                     | 30 GB, 30 days unused                          |
| Disk cache                               | 40 GB, 14 days unused                          |
| Repository contents (unpacked downloads) | 80 GB, 14 days unused (60 under `--config=ci`) |
| Free space Bazel keeps on the cache disk | 5 GB                                           |

When `dx` runs Bazel, smaller disks get smaller limits, and a limit you set
yourself always wins. Below the free-space limit, Bazel deletes cached downloads
and repositories, and fetches them again when a build needs them. To keep more of
your disk free, raise it:

```sh
echo 'common --repo_contents_cache_gc_min_free_space=20G' >> user.bazelrc
```

The caches can stay over a limit while a command, a `bazel run` program or a running Bazel server uses entries, so start dev servers with `bazel run`, not from `bazel-bin`. On Linux and macOS, fetched repositories are read-only; if a build step writes into one, copy the files first.

## Environment

A flag on the command line wins over these. In CI, dx ignores `DX_OUTPUT`.

| Variable                           | What it does                                                                                         |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `DX_OUTPUT=<mode>`                 | Default for `--output`.                                                                              |
| `DX_BUILD_SLOT_MEMORY=<size>`      | Memory planned per `dx worktree` lane. Default `8g`.                                                 |
| `DX_DISK_WARN_BELOW_BYTES=<bytes>` | Low-disk warning threshold. Default 20 GiB.                                                          |
| `DX_CACHE_DIR=<dir>`               | dx cache root (absolute). Default `$XDG_CACHE_HOME/dx`, else `~/.cache/dx`.                          |
| `DX_PROFILE_DIR=<dir>`             | Keep a trace of each Bazel call. See [Timings](build.md#timings).                                    |
| `DX_WORKTREE_MAX_SLOTS=<n>`        | Most slots `dx worktree` makes. Default `24`, `0` for no limit.                                      |
| `DX_REMOTE_CACHE_KEY=<key>`        | Key of the [remote cache](../../remote-cache.md). Wins over key files.                               |
| `DX_REMOTE_CACHE_OFF=1`            | Turn the remote cache off for one run.                                                               |
| `DX_REMOTE_CACHE_READ_ONLY=1`      | No remote cache uploads for one run. `0` turns them on in a `dx worktree` slot.                      |
| `DX_AUDIT_TODAY=<YYYY-MM-DD>`      | Date `dx security` and `dx license` use for expiry.                                                  |
| `DX_ADVISORY_BASE=<url>`           | Mirror for advisory downloads. See [Advisory data](audit.md#advisory-data).                          |
| `DX_STOP_AT=<seconds>`             | Unix time at which dx stops the run like Ctrl-C and writes its results.                              |
| `DX_AGENT_BYPASS=1`                | Turn worktree slot-cap and lease refusals into warnings. See [bypass mode](worktree.md#bypass-mode). |
| `NO_COLOR=<non-empty>`             | No color in `auto` mode.                                                                             |
| `BUILD_WORKSPACE_DIRECTORY=<dir>`  | Where dx looks for the workspace under `bazel run`.                                                  |
| `BUILD_WORKING_DIRECTORY=<dir>`    | Your current directory under `bazel run`.                                                            |

## Global Shim

The shim is the `dx` binary on your PATH. Install it from a release or build `//cli/shim:dx_shim_bin`. It runs the dx version your workspace names and never edits the workspace.

```sh
dx build //...
dx shim where
```

The version is `DX_VERSION`, else the `rules_dx` version in your `MODULE.bazel` (a `single_version_override` wins). With no `MODULE.bazel` it is the shim's own, so `dx init` works in a new directory. A `MODULE.bazel` with no `bazel_dep` for `rules_dx` stops the shim, which prints the line to add. The binary is downloaded from the GitHub release into `<cache>/bin/<version>/` and must match the sha256 in `MODULE.bazel.lock`, so commit that file. A cached binary runs offline.

When the shim can't tell which release you use (no sha256 in the lock yet, your own `rules_dx` override, a non-semver version) it runs `bazel run @rules_dx//dx/launch:dx` instead. In the rules_dx repo itself it builds dx from source; `dx worktree` there uses one shared build of the main checkout's `HEAD`.

After you move to a newer rules_dx, the files in `third_party/rules_dx/` can be out of date, and then Bazel can't build dx in your workspace. Run `dx generate --apply`. The shim builds dx from the rules_dx source in its own cache and uses it to rewrite those files. The first time takes a few minutes. This also works for `init --apply` and `upgrade --apply`, but not for `bazel run @rules_dx//dx/launch:dx`. A newer rules_dx can also need a newer Bazel. When `.bazelversion` holds an older `-dx` release, any command that refreshes `.dx/` moves it forward and says so.

`dx shim version` prints the shim's version. `dx shim where` shows which dx would run and whether it is cached, without downloading. `dx status` warns on `shim` if you run dx without it.

Shim environment:

- `DX_VERSION=<semver>`: run this version. Needs `DX_SHA256`.
- `DX_SHA256=<sha256>`: sha256 of that binary (not the archive), from the release's `dx-sha256sums.txt`.
- `DX_CACHE_DIR=<dir>`: cache root, absolute.
- `DX_RELEASE_BASE_URL=<url>`: download from a mirror instead of GitHub. `https://`, or `http://` to localhost.

Shim exit codes: `0` success, `2` usage error (bad environment or `dx shim` command), `1` any other shim failure, and otherwise the dx binary's own code.

## Main Entry Points

Binary, test, benchmark and fuzz rules (and `zig_library`) pick the file they run from `main`, else the source named `<name>.<ext>`, else the only file in `srcs`. Otherwise they ask you to set `main`. A `javascript_test` or `typescript_test` with `runner = "node"` always needs it.

## Supported Surface

[Supported surface](https://devhusdk.github.io/rules_dx/docs/supported-surface.html) lists the files you can load, their rules, and the dx rule that replaces each upstream rule.

## Debuggers

rules_dx does not set up debuggers or generate debugger configs. You can set one up yourself.
