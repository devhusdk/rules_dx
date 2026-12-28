# Command Reference

This page shows you how to run any `dx` command: what to type, the flags every
command shares, what dx prints, and what its exit code means.

## Run a command

```sh
dx build //...
dx test //app/... -- --test_output=errors
dx lint //pkg/...
dx lint //... --output=json
```

Put the [global shim](#global-shim) on your PATH as `dx`. It runs the dx version
your `MODULE.bazel` names.

Put `dx` flags after the command name. Put Bazel flags after `--`. dx passes
everything after `--` to Bazel as it is.

A few Bazel words you will see on this page:

- A **target** is one thing Bazel can build, test or run, such as a library or a
  test. A `BUILD.bazel` file declares targets.
- A **package** is a directory with a `BUILD.bazel` file, plus the files under it
  that are not in another package.
- A **label** names one target: `//app:server` is the target `server` in the
  package `app`.
- A **pattern** names many targets. `//app/...` is every target under `app`.
  `//...` is every target in the workspace.

`dx <command> --help` prints the full flag list for one command.
[Command flags](https://devhusdk.github.io/rules_dx/docs/command-flags.html) lists
the flags of every command on one page.

## Commands

- [`dx build`](build.md): build targets.
- [`dx test`](test.md): run tests.
- [`dx coverage`](coverage.md): collect LCOV coverage.
- [`dx bench`](bench.md): run `dx-bench` tests and print their numbers.
- [`dx fetch`](fetch.md): download what targets need, for offline builds.
- [`dx run`](run.md): build and run a target.
- [`dx deploy`](deploy.md): dry run one deploy target or every release deployment in a pattern, or publish one with `--apply`.
- [`dx lint`](quality.md): run linters.
- [`dx typecheck`](quality.md): run type checkers.
- [`dx format`](quality.md): check or rewrite formatting.
- [`dx check`](check.md): run generate, format, lint and typecheck in order.
- [`dx clean`](clean.md): reset the rebuildable state in `.cache/dx`.
- [`dx lock`](lock.md): check that `MODULE.bazel.lock` is current, or update it with `--apply`.
- [`dx generate`](generate.md): update BUILD files with Gazelle.
- [`dx sync`](sync.md): select the tools and generated sources, and refresh the IDE files.
- [`dx security`](audit.md): run the security audit.
- [`dx license`](audit.md): run the license audit.
- [`dx add`](add.md): add a package to your project and refresh its lock.
- [`dx remove`](remove.md): remove a package from your project and refresh its lock.
- [`dx update`](update.md): check, list and apply dependency updates. [Dependency sets](dependency-sets.md) lists what it can update.
- [`dx docs`](docs.md): build and serve the docs site.
- [`dx fuzz`](fuzz.md): run fuzz targets for a time budget.
- [`dx init`](init.md): set up a workspace.
- [`dx status`](status.md): report workspace status.
- [`dx completion`](completion.md): print shell completions.
- [`dx explain`](explain.md): say what an error code means and what to run next.
- [`dx upgrade`](upgrade.md): move the rules_dx version.
- [`dx watch`](watch.md): rebuild on changes.
- [`dx worktree`](worktree.md): lease warm checkout slots for agents.
- [`dx config`](config.md): list each tool's root config file, its base and whether you edited it.

Most commands that take `--apply` only check until you add it.
For airgapped hosts, see [Offline Bundle](offline-bundle.md).

## Scopes

A scope tells a command what to work on. It can be a label, a pattern, a file
or a directory. dx turns a file or directory into targets with a Bazel query, a
lookup of the targets that use it.

```sh
dx test //app:server_test
dx lint app/server.py
dx lint --here
```

- No scope means `//...` for commands that take scopes.
- `--here` uses the directory tree you are in. It does not combine with
  explicit scopes.

Each command's defaults and the accepted shapes are in
[Scope Defaults](scope-defaults.md).

## Global Flags

Every command takes these.

| Flag                             | What it does                                                                                            |
| -------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `-h`, `--help`                   | Print help.                                                                                             |
| `-V`, `--version`                | Print the dx version. Only on `dx` itself.                                                              |
| `--workspace <dir>`              | Run in another workspace.                                                                               |
| `-q`, `--quiet`                  | Hide summaries.                                                                                         |
| `-v`, `--verbose`                | Show more logs.                                                                                         |
| `--color auto\|always\|never`    | Color output. Default `auto`.                                                                           |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. Takes `--output_base=<path>` or `--output_user_root=<path>`. |

## Shared Flags

These flags mean the same thing on every command that takes them. The command
pages list the rest.

| Flag                             | What it does                                                                                           | Commands                                                                                                                                       |
| -------------------------------- | ------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `-o`, `--output text\|json`      | Output format. See [Output](#output).                                                                  | Every command except `completion` and `explain`.                                                                                               |
| `--report <format>=<dest>`       | Write a report file. Repeatable.                                                                       | `build`, `test`, `coverage`, `lint`, `typecheck`, `check`, `security`, `license`.                                                              |
| `--fail-on info\|warning\|error` | Lowest finding severity that fails the run. Default `warning`.                                         | `lint`, `typecheck`, `format`, `check`, `security`, `license`, `coverage`, `update --outdated`.                                                |
| `--apply`                        | Write the changes instead of only checking.                                                            | `lint`, `typecheck`, `format`, `generate`, `check`, `lock`, `add`, `remove`, `update`, `deploy`, `init`, `upgrade`, `worktree`.                |
| `--diff`                         | Print the edits as a patch.                                                                            | `lint`, `typecheck`, `format`, `generate`, `check`.                                                                                            |
| `--here`                         | Scope to the current directory tree.                                                                   | See [Scope shapes](scope-defaults.md#scope-shapes).                                                                                            |
| `--offline`                      | Use no network. Commands that build use only what [`dx fetch`](fetch.md) or an earlier run downloaded. | `build`, `test`, `coverage`, `bench`, `run`, `fuzz`, `check`, `lint`, `typecheck`, `format`, `security`, `license`, `add`, `remove`, `update`. |
| `--debug`, `--release`           | Build in debug or release mode.                                                                        | `build`, `test`, `bench`, `run`, `deploy`, `fetch`, `watch`.                                                                                   |
| `--platform <name>`              | Build for another platform. See [Platforms](build.md#platforms).                                       | `build`, `test`, `coverage`, `bench`, `run`.                                                                                                   |
| `--all-platforms`                | Build each target for every platform it lists. See [Platforms](build.md#platforms).                    | `build`.                                                                                                                                       |
| `--timings`                      | Print where build time went.                                                                           | `build`, `test`, `coverage`, `run`.                                                                                                            |

`dx watch` passes some of these to the command it watches. See
[`dx watch`](watch.md#flags).

## Reports

`--report <format>=<dest>` writes one report file. Pass it again for more.
A relative destination starts at the workspace root. Its parent directory must
already exist. Two reports with the same path fail before anything runs.
Write reports to a folder that git ignores. In any other folder, `dx generate`
takes them for files of your project.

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
| `license`                       | `sarif`, `spdx`, `cyclonedx`                                     |

## Output

`--output text` prints for people. It is the default.

A failed command names an error code on stderr. [`dx explain <code>`](explain.md)
says what it means and what to run next.

`--output json` prints one JSON object per line on stdout. Logs go to stderr.

```sh
dx lint //... --output=json
```

- Every object has an `event` name and a `schema` with `major` and `minor`.
- The stream starts with `command_started` and ends with `command_finished`.
- `command_finished` carries `exit_code` and `status`: `ok` for exit code 0,
  `failed` otherwise.
- Commands that run Bazel write events while they run. `dx <command> --help`
  marks them.
- An `error` event has a `path` when the problem is in a file or directory, such
  as a `MODULE.bazel` or `BUILD.bazel` that does not parse, and a `line` when dx
  knows it. The path is relative to the workspace root. A file outside the
  workspace has its absolute path.
- An `error` event has an `exit_code` when a program dx ran failed: the exit code
  of that program. The one of dx is in `command_finished`.
- Accept added fields and any `minor`. Reject a `major` you do not know.

The schema is
[`cli/output/schema/events.schema.json`](https://github.com/devhusdk/rules_dx/blob/main/cli/output/schema/events.schema.json).

`dx completion` and `dx explain` print text only.

When a coding agent runs dx, the default output is `json`. dx sees an agent
when one of these is set to a non-empty value: `CLAUDECODE`,
`CODEX_THREAD_ID`, `CODEX_SANDBOX`, `CURSOR_AGENT`, `GEMINI_CLI`, `QWEN_CODE`,
`AMP_CURRENT_THREAD_ID`, `AUGMENT_AGENT`, `OPENCODE`, `COPILOT_CLI`, `AI_AGENT`,
`AGENT` or `GOOSE_TERMINAL`. In CI this default is
off. More for agents: [`dx worktree`](worktree.md).

## Exit Codes

| Code                  | Meaning                                                                                                  |
| --------------------- | -------------------------------------------------------------------------------------------------------- |
| `0`                   | Success.                                                                                                 |
| `1`                   | A check failed, or the command failed.                                                                   |
| `2`                   | Usage error: a bad flag, scope or owner.                                                                 |
| `3`                   | Tests failed.                                                                                            |
| `4`                   | No tests in the scope you named.                                                                         |
| `36`                  | Infrastructure failure, such as a host I/O error.                                                        |
| Bazel's code          | Bazel failed, and the command passes its code on. `dx <command> --help` lists the codes of each command. |
| `1` after success     | A dx-owned Bazel call lost Bazel state. See [Bazel State Loss](#bazel-state-loss).                       |
| `101`                 | dx crashed.                                                                                              |
| `128` plus the signal | A signal stopped dx. Ctrl-C gives `130`.                                                                 |

## Bazel State Loss

dx reads the stderr and build event file of every Bazel call it runs. When
Bazel throws away server or analysis state, dx prints a `dx: error:` line on
stderr, or a `dx: warning:` line when the finding does not change the exit
code. With `--output json` it also prints a `diagnostic` event with that
`severity`, `tool` `bazel` and one of these `rule` values before
`command_finished`:

| Rule                       | Bazel event                                                                                                                                                                                  |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bazel_server_restarted`   | Bazel killed its server: the startup options differ, the server runs another Bazel version, or it did not respond. The message names the options only in the old and only in the new server. |
| `bazel_analysis_discarded` | Bazel discarded its analysis cache: a build option changed, or `--discard_analysis_cache` ran before. The message names the changed options.                                                 |
| `bazel_action_conflict`    | Two actions write the same file, or one output path is a prefix of another.                                                                                                                  |

The message names the Bazel command, such as `bazel build`.

A finding turns exit code `0` into `1` when dx caused it:

- It comes from any Bazel call after dx's first one in the run. When the dx shim
  started dx through `bazel run`, the first call counts too.
- A `bazel_analysis_discarded` finding also needs an earlier `build`, `test`,
  `coverage`, `run`, `cquery` or `aquery` call in the run.
- The first analysis after the shim's `bazel run` does not count when you asked
  for other build options, such as `--release` or options after `--`. Put
  options you always use in `.bazelrc` to keep the cache.

Any other finding only reports, and the exit code stays as it was.
`command_finished` counts them in `diagnostics.error` and `diagnostics.warning`.

These discards are not findings:

- a `dx lint --hosts` host build where only `--platforms` changed;
- a switch between coverage and plain runs, when the changed options are
  `--collect_code_coverage` and, at most, `--instrument_test_targets` and
  `--instrumentation_filter`;
- a change of only options that dx itself just rewrote in its `.dx/bazelrc`;
- a change of only `--compilation_mode` or `--host_compilation_mode` during
  `dx deploy`.

## Disk Space

Before each Bazel run outside CI, dx checks free space on the workspace, your
home directory, `TMPDIR` when you set it, and an output base (where Bazel keeps
its build outputs) that you pass. Under 20 GiB free, it prints a `disk_low` line
to stderr and keeps going. Set `DX_DISK_WARN_BELOW_BYTES` to change the
threshold. Free space with:

```sh
dx worktree prune --apply
```

The `.dx/bazelrc` preset of `dx init` limits Bazel's caches. Bazel trims them
once its server has idled for 10 seconds, and applies the size limits also after
each command that added to the cache:

- Repository cache downloads: 30 GB, and 30 days unused
  (`--experimental_repository_cache_gc_max_size`,
  `--experimental_repository_cache_gc_max_age`). When `dx` runs Bazel, the size
  limit is an eighth of the disk if that is less.
- Disk cache: 40 GB, and 14 days unused (`--disk_cache_gc_max_size`,
  `--disk_cache_gc_max_age`). When `dx` runs Bazel, the size limit is a quarter
  of the disk if that is less.
- Repository contents cache, the unpacked downloads: 80 GB
  (`--repo_contents_cache_gc_max_size`), and 14 days unused, or 60 days under
  `--config=ci` (`--repo_contents_cache_gc_max_age`). When `dx` runs Bazel, the
  size limit is a quarter of the disk if that is less. The files take about 3%
  more on disk than the limit. On a network filesystem, `dx` leaves the limits
  in place.
- Free disk space: when a command adds a repository to the contents cache or
  ends, and that disk has less than 20 GB free, Bazel deletes repository cache
  downloads and then contents cache entries until it has, without waiting for
  the server to idle (`--repo_contents_cache_gc_min_free_space`).
  When `dx` runs Bazel, the limit is a twentieth of the disk if that is less.

  Plain `bazel` keeps the 20 GB limit on a disk of any size. If the disk rarely
  has that much free, every command deletes entries that are not in use, and
  later commands download them again. Set a lower limit in `user.bazelrc`, or
  `0` to turn the check off:

  ```sh
  echo 'common --repo_contents_cache_gc_min_free_space=5G' >> user.bazelrc
  ```

Here "the disk" is the filesystem that holds the repository contents cache,
without the blocks only an administrator can use. The limits `dx` sets are at
least 1 GiB. A limit you set in a bazelrc or on the command line wins.

The size and free space limits of the repository contents cache delete the
entries that only queries used first, then the least recently used ones. They
keep the entries that a running command uses, and those of a program started
with `bazel run` until it exits, so the cache can stay over a limit. A program
that you start from `bazel-bin` or with a `--script_path` script does not keep
its entries: it can lose files such as its interpreter while it runs. Start a
dev server with `bazel run` instead.

On Linux and macOS, the preset also makes a fetched repository read-only when it
enters the repository contents cache
(`--experimental_repo_contents_cache_read_only`), so a build cannot edit the
copy that your worktrees share through `external/`. A build step that writes
into an external repository then fails with a permission error. Copy the files
into the step's output and make the copies writable instead.

## Environment

A flag on the command line wins over these.

| Variable                           | What it does                                                                                                                                                                                                               |
| ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `DX_OUTPUT=<mode>`                 | Default for `--output`.                                                                                                                                                                                                    |
| `DX_BUILD_SLOT_MEMORY=<size>`      | Memory planned per `dx worktree` lane. Default `8g`.                                                                                                                                                                       |
| `DX_DISK_WARN_BELOW_BYTES=<bytes>` | Overrides the low-disk notice threshold in bytes. Default 20 GiB.                                                                                                                                                          |
| `DX_CACHE_DIR=<dir>`               | Absolute path of the dx cache root. Default `$XDG_CACHE_HOME/dx`, else `~/.cache/dx` (`%USERPROFILE%\.cache\dx` on Windows).                                                                                               |
| `DX_PROFILE_DIR=<dir>`             | Keeps a trace of each Bazel `build`, `test`, `coverage` and `run` call dx makes. See [Timings](build.md#timings).                                                                                                          |
| `DX_WORKTREE_MAX_SLOTS=<n>`        | Most slots `dx worktree` makes. Default `24`, `0` for no limit.                                                                                                                                                            |
| `DX_REMOTE_CACHE_KEY=<key>`        | Key of the [remote cache](../../remote-cache.md). Wins over the key files.                                                                                                                                                 |
| `DX_REMOTE_CACHE_OFF=1`            | Turns the remote cache off for one run.                                                                                                                                                                                    |
| `DX_REMOTE_CACHE_READ_ONLY=1`      | Turns remote cache uploads off for one run. `0` turns them on in a `dx worktree` slot.                                                                                                                                     |
| `DX_AUDIT_TODAY=<YYYY-MM-DD>`      | The date `dx security` and `dx license` use for expiry. Default today in UTC.                                                                                                                                              |
| `DX_ADVISORY_BASE=<url>`           | Mirror that `dx security` reads advisory downloads from. See [Advisory data](audit.md#advisory-data).                                                                                                                      |
| `DX_STOP_AT=<seconds>`             | Unix time at which dx stops the run as on Ctrl-C, kills what still runs after 10 seconds, writes its results, and exits non-zero.                                                                                          |
| `DX_AGENT_BYPASS=1`                | Turns worktree slot-cap and lease refusals into warnings, in `dx worktree` and in commands run in a leased slot. `dx worktree hook guard` sets it in `bypassPermissions` mode. See [bypass mode](worktree.md#bypass-mode). |
| `NO_COLOR=<non-empty>`             | Turn off color in `auto` mode.                                                                                                                                                                                             |
| `BUILD_WORKSPACE_DIRECTORY=<dir>`  | Where dx starts looking for the workspace under `bazel run`.                                                                                                                                                               |
| `BUILD_WORKING_DIRECTORY=<dir>`    | Your current directory under `bazel run`, for `--here` and a relative `worktree release <path>`.                                                                                                                           |

In CI, dx ignores `DX_OUTPUT`. Flags still work.

## Global Shim

The shim is the global `dx` binary you put on your PATH. Build it from
`//cli/shim:dx_shim_bin`, or install it from a release. It runs the dx version your
workspace names, and never edits the workspace.

```sh
dx build //...
dx shim where
```

How it picks and runs dx:

1. The version is `DX_VERSION` when set. Otherwise it is the version in the
   `bazel_dep` named `rules_dx` in the nearest `MODULE.bazel` above your
   current directory, or in a file it includes. A `single_version_override`
   with a `version` wins over the `bazel_dep`. With no `MODULE.bazel` and no
   `DX_VERSION`, it is the shim's own version, so `dx init` can start a
   project.
2. The binary is `<cache>/bin/<version>/dx-<os>-<arch>` (`.exe` on Windows),
   unpacked from the GitHub release archive when it is missing. A cached binary
   runs with no network access.
3. The shim runs only a binary with the expected sha256. The sha256 comes from
   your `MODULE.bazel.lock`, where Bazel records it, so commit that file. With
   `DX_VERSION`, it is `DX_SHA256`. With no `MODULE.bazel`, or for the shim's
   own version before the lock records it, it is built into
   a released shim, and a shim you built yourself stops with an error. A
   download with another sha256 is deleted. A cached binary that changed is
   refused until you delete it.
4. The shim runs `bazel run @rules_dx//dx/launch:dx -- ...` when it cannot tell
   which release you use:
   - `MODULE.bazel.lock` has no sha256 for the version, and it is not the
     shim's own version. Bazel then checks dx itself and updates the lock, so
     the next run uses the release binary.
   - A `local_path_override`, `git_override`, `archive_override` or
     `multiple_version_override` names `rules_dx`.
   - The version is missing, computed, or not semver, such as `1.2.3.bcr.1`.
   - `MODULE.bazel` has two `rules_dx` deps, a dep or override with a computed
     name, or something the shim cannot read.

   If your `bazel_dep` sets a `repo_name`, the shim uses that name in the label.
   With no `bazel_dep` for `rules_dx`, Bazel cannot find dx either, so the shim
   stops and prints the line to add.

   In the rules_dx repo itself, the shim always builds dx from source, as
   `dx/launch/shim.json` says, and skips Bazel when nothing changed since the
   last build. `dx worktree ...` is different: every checkout of the repo runs
   one shared dx, built from a copy of the main checkout's committed `HEAD`
   under `<cache>/source/`. In the main checkout, the shim builds it again when
   `HEAD` has changed. In a slot, the shim runs the last one that built, and
   builds it only when there is none. So adding or releasing a slot never builds
   the slot's sources, and Bazel never runs in the main checkout.
   `dx worktree prune` cleans these builds up. `dx --version` in a slot prints
   the version in the slot's `MODULE.bazel` and builds nothing.

5. The shim runs the binary with the same arguments, stdin, stdout and stderr,
   and sets `DX_SHIM=1`.

Shim commands:

- `dx shim version` prints `dx-shim <version>`.
- `dx shim where` prints the dx version, where it came from (`DX_VERSION`,
  `MODULE.bazel`, `dx-shim` or `bazel`), the binary path, and whether it is
  cached. It never downloads.

When the shim cannot run dx, it prints the error to stderr. With `--output=json`
it also prints an `error` event with the code and the message to
stdout. If dx does not build from source, the message and its excerpt hold
Bazel's errors.

The dx binary itself rejects `shim` as a command name.

```sh
dx status
```

`dx status` warns on the `shim` check when `DX_SHIM` is unset, which means the
full dx ran directly. Put the shim on your PATH as `dx` instead.

Shim environment:

- `DX_VERSION=<semver>`: run this version instead of the `MODULE.bazel`
  version. It needs `DX_SHA256`.
- `DX_SHA256=<sha256>`: the sha256 of the `DX_VERSION` binary for your
  platform. Copy it from `dx-sha256sums.txt` of that release. It is the sha256
  of the unpacked binary, not of the archive.
- `DX_CACHE_DIR=<dir>`: cache root, an absolute path. Otherwise
  `$XDG_CACHE_HOME/dx` when that is absolute, then `~/.cache/dx`
  (`%USERPROFILE%\.cache\dx` on Windows). Empty values count as unset.
- `DX_RELEASE_BASE_URL=<url>`: download from `<url>/v<version>/<archive>`
  instead of the GitHub release. `<archive>` is `dx-<os>-<arch>.tar.gz`, or
  `.zip` on Windows. It must be `https://` with a host and no
  credentials, or `http://` to `127.0.0.1`, `[::1]` or `localhost`. The
  expected sha256 stays the same.

Shim errors print one `dx: ` line on stderr. Shim exit codes:

- `0`: success.
- `2`: usage error: a bad `DX_VERSION`, a missing or bad `DX_SHA256`, a bad
  `DX_RELEASE_BASE_URL`, a relative `DX_CACHE_DIR`, `HOME` or `USERPROFILE`,
  or an unknown `dx shim` command.
- `1`: any other failure: no `bazel_dep` for `rules_dx`, no binary for your
  platform, a failed download, a sha256 mismatch, or a cache it cannot write.
- Otherwise the exit code or signal is the dx binary's own.

## Main Entry Points

Binary, test, benchmark and fuzz rules pick the source file they run the same
way, unless you set `main`. `zig_library` picks its root file this way too:

1. The source named `<name>.<ext>`, where `<name>` is the target name.
2. Otherwise, the only file in `srcs`.
3. Otherwise, the rule fails and asks you to set `main`.

A `javascript_test` or `typescript_test` with `runner = "node"` always needs `main`.

dx lints `main` with the target's sources, unless you set it to a label.

## Supported Surface

[Supported surface](https://devhusdk.github.io/rules_dx/docs/supported-surface.html)
lists the files you can load, the rules in each, and the dx rule that replaces
each upstream rule.

## Debuggers

rules_dx does not set up debuggers. It does not download, launch or attach a
debugger, ship Debug Adapter Protocol adapters, or generate debugger configs.
Debug builds and editor language-server settings do not add debugger support.
You can set up an external debugger yourself.
