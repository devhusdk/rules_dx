# `dx status`

Use `dx status` to see whether your workspace is healthy and what dx would fix. It only reads: it downloads, installs and repairs nothing.

```sh
dx status
dx status --output json
dx status --capabilities
dx --version
```

## Usage

```text
dx status [--capabilities] [--files] [--output text|json]
```

## Flags

| Flag | What it does |
| --- | --- |
| `--capabilities` | Adds one capability record per command and one for `workspace:tools`. |
| `--files` | Adds one record per file `dx init` writes: its path, what dx owns (`whole`, `extends`, `keys`, `block`, `lines`, `pin` or `once`) and its state. |
| `-o, --output text\|json` | Choose the output format. |
| `--workspace <dir>` | Use this workspace directory. |
| `-q, --quiet` | Hide summaries. |
| `-v, --verbose` | Show more logs. |
| `--color auto\|always\|never` | Set color output. |
| `--build-slots <auto\|n\|off>` | Set build slots: `auto`, a count, or `off`. |
| `--build-slots-wait <duration>` | Give up waiting for a build slot after this long. `0` fails at once. |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. |

## Scopes

None. A scope is a usage error.

## Checks

| Check | Reports |
| --- | --- |
| `toolchain` | Rust and `rules_rs` versions of a rules_rs `toolchains.toolchain` tag in `MODULE.bazel`. `ok` with `not applicable` when there is none. `warn` when the version is missing, unparsed, overridden or different from the tested versions. |
| `toolchain.<lang>` | One record per language found in `MODULE.bazel`, for `python`, `go`, `node`, `jdk`, `dotnet` and `swift`, with the version from its extension tag (`python.toolchain`, `go_sdk.download`, `node.toolchain`, `dotnet.toolchain`, `swift.toolchain`). `warn` with `unknown` when no literal version is declared, as for `jdk`. |
| `bazel` | `.bazelversion` and `bazel` or `bazelisk` on `PATH`. |
| `module` | `rules_dx` version in `MODULE.bazel` (or an `include()`d file) against the `dx` version. A `single_version_override` version wins over `bazel_dep`. |
| `init_plan` | Read-only `dx init` plan. `warn` names hard conflicts. |
| `host` | Host is linux_x86_64, linux_arm64, macos_arm64, windows_x86_64 or windows_arm64. |
| `exec_tools` | `warn` when `--host_compilation_mode=fastbuild` is not set for `build` or `dx_build_dev`. |
| `tools` | Tools selected by `dx sync`. `warn` when none; `error` when a link or `values.json` is missing or corrupt. |
| `pin` | The `rules_dx` version in `MODULE.bazel` against the `dx` version. `warn` when missing, empty or another version: run `dx upgrade` or `dx init --apply`. |
| `shim` | `warn` when `DX_SHIM` is unset: dx ran directly, not through the [global shim](README.md#global-shim). |
| `init` | Files `dx init` writes that are missing or out of date. |
| `ide` | After `.dx/local/ide/state.json` exists: `ok`, or `error` with the failing plug-ins. Fix with `dx sync`. |
| `lease` | Inside a `dx worktree` slot: holder and branch. |
| `share` | While build slots are held: held slots and the CPUs and memory a new run gets. |
| `slots` | `warn` naming each `slot-N.lock` file dx cannot open. |
| `remote_cache` | The `dx.toml` `[cache]` URL, where the key came from (never the key), whether the host answers, and the remote cache hits of the last build. `warn` when the key is missing, the cache is off, or the host does not answer. |
| `dx.toml` | `warn` when `dx.toml` does not parse or its tool configs cannot be bound. |
| `workspace` | `warn` when dx cannot list the workspace root. |

`ok` passes. `warn` does not fail. `error` fails, and its hint is the fix.

## Output

Text prints one line per check:

```text
toolchain: ok (available: rust 1.99.1 via rules_rs 0.2.6 declared in MODULE.bazel) hint: bazel build //...
```

After the checks, text prints the bound root tool configs:

```text
config ruff: ruff.toml
```

One `config <tool>: <root file>` line follows for each tool of a detected family whose root config file exists; `//.dx:<tool>` binds that file. One `tools <family> <capability>: <tool>, ...` line follows for each detected, enabled family and capability that has tools, after `skip_tools` and the `+`/`-` edits in `dx.toml`.

With `--capabilities`, text adds one `capability <name>` line per command.

With `--files`, text adds one `file <path> <owns> <state>` line per file `dx init` writes. `state` is `current`, `stale` (a dx-owned value is out of date), `missing` (an essential file is gone), `absent` (an optional file is gone) or `yours` (a `once` file that exists, which dx never rewrites). `docs/cli/commands/init.md` lists the labels.

JSON streams `command_started`, one `status` event per check (`name`, `severity`, `detail`, `hint`), where `severity` is `info`, `warning` or `error`, then `command_finished`. With `--capabilities` it adds one `capability` event per command (`name`, `source`, `availability`, `detail`, `flags`, `outputs`, `reports`, `scope_policy`, `effect`, `passthrough`). `source` is `cli-grammar` or `workspace-record`. `availability` is `available`, `unavailable` or `unknown`.

JSON adds one `config_file` event (`tool`, `file`, `role` `root`) per bound root config, and one `tools` event (`family`, `capability`, `tools`) per line above, before any `capability` events.

With `--files` JSON adds one `owned_file` event per file (`path`, `owns`, `state`).

A failed check emits `status_check_failed` naming the checks. When `--files` cannot plan the files dx init owns, dx emits `init_failed`.

```text
dx: status_check_failed: failed checks: module, tools (see hint)
```

`dx --version` prints the binary version and exits `0`.

`dx status` writes no reports.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | All checks pass. |
| `1` | A check failed, or `--files` could not plan the files dx init owns, for example because `dx.toml` does not parse. |
| `2` | Usage error. |
| `3` | `--files` could not read a file it needs to plan the files dx init owns. |
