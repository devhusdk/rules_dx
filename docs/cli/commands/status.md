# `dx status`

Use `dx status` to see what is wrong in your workspace and how to fix it. It only reads: it downloads, installs and repairs nothing.

```sh
dx status
dx status --all
dx status --output json
dx status --capabilities
dx --version
```

## Usage

```text
dx status [--all] [--capabilities] [--files] [--output text|json]
```

## Flags

| Flag                             | What it does                                                                                                                                     |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `--all`                          | Also shows the checks that pass, the config each tool reads and the tools of each language.                                                       |
| `--capabilities`                 | Adds one capability record per command and one for `workspace:tools`.                                                                            |
| `--files`                        | Adds one record per file `dx init` writes: its path, what dx owns (`whole`, `extends`, `keys`, `block`, `lines`, `pin` or `once`) and its state. |
| `-o, --output text\|json`        | Choose the output format.                                                                                                                        |
| `--workspace <dir>`              | Use this workspace directory.                                                                                                                    |
| `-q, --quiet`                    | Hide summaries.                                                                                                                                  |
| `-v, --verbose`                  | Show more logs.                                                                                                                                  |
| `--color auto\|always\|never`    | Set color output.                                                                                                                                |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                                                                       |

## Scopes

None. A scope is a usage error.

## Checks

| Check                         | Reports                                                                                                                                                                                                                                                                                                                                            |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `toolchain`                   | `warn` when dx cannot read `MODULE.bazel`.                                                                                                                                                                                                                                                                                                         |
| `toolchain.<lang>`            | One record per language found in `MODULE.bazel`, for `python`, `go`, `rust`, `node`, `jdk`, `dotnet` and `swift`, with the version from its extension tag (`python.toolchain`, `go.download`, `rust.toolchain`, `node.toolchain`, `dotnet.toolchain`, `swift.toolchain`). `warn` with `unknown` when no literal version is declared, as for `jdk`. |
| `bazel`                       | `.bazelversion` and `bazel` or `bazelisk` on `PATH`. `warn` names the version this `dx` needs when `.bazelversion` has an older `devhusdk/` version or a Bazel without the rules_dx patches. `error` when `.bazelversion` is empty.                                                                                                                |
| `module`                      | `rules_dx` version in `MODULE.bazel` (or an `include()`d file) against the `dx` version. A `single_version_override` version wins over `bazel_dep`. `error` when it is missing or another version: run `dx init` or `dx upgrade`. `warn` when another override sets it.                                                                            |
| `init_plan`                   | Whether `dx init` can compare `MODULE.bazel` and `.bazelrc` for its [plan](init.md#init-plan). `warn` names what it could not read.                                                                                                                                                                                                                |
| `host`                        | Host is linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64 or windows_arm64. Says why when no language supports it.                                                                                                                                                                                                              |
| `exec_tools`                  | `warn` when `--host_compilation_mode=fastbuild` is not set for `build` or `dx_build_dev`.                                                                                                                                                                                                                                                          |
| `tools`                       | Tools selected by `dx sync`. `warn` when none; `error` when a link or `values.json` is missing or corrupt.                                                                                                                                                                                                                                         |
| `shim`                        | `warn` when `DX_SHIM` is unset: dx ran directly, not through the [global shim](README.md#global-shim).                                                                                                                                                                                                                                             |
| `init`                        | Files `dx init` writes that are missing or out of date.                                                                                                                                                                                                                                                                                            |
| `graph`                       | With `--files`: `warn` when dx cannot read the build graph to tell whether you need `.github/workflows/release.yml`.                                                                                                                                                                                                                               |
| `ide`                         | After `.cache/dx/ide/state.json` exists: `ok`, or `error` with the failing plug-ins. Fix with `dx sync`.                                                                                                                                                                                                                                           |
| `lease`                       | Inside a `dx worktree` slot: holder and branch.                                                                                                                                                                                                                                                                                                    |
| `remote_cache`                | The [remote cache](../../remote-cache.md) URL of your `.bazelrc`, where the key came from (never the key), whether the cache accepts the key, whether the host answers, and the remote cache hits of the last build. `warn` when the key is missing or rejected, the cache is off, or the host does not answer.                                    |
| `git`                         | `warn` when there is no `git` on `PATH`. Not on Windows, where dx brings its own Git.                                                                                                                                                                                                                                                              |
| `proxy`                       | The proxy dx downloads through and the variable that names it, never its password. `error` when the value is not a proxy URL. `warn` when only `ALL_PROXY` or `HTTP_PROXY` is set, because Bazel reads `HTTPS_PROXY`. See [Corporate proxy and custom CA](../../proxy-and-ca.md).                                                                  |
| `ca`                          | The certificates dx trusts: those of the operating system, or the file in `SSL_CERT_FILE`. `error` when dx cannot read that file or it holds no certificate.                                                                                                                                                                                       |
| `disk`                        | The least free space among the workspace, your home directory, a temporary directory you set and the Bazel directories in `--bazel-startup-option`. `warn` below 20 GiB, or below the bytes in `DX_DISK_WARN_BELOW_BYTES`.                                                                                                                         |
| `unsupported.<lang>`          | One `ok` record per language that does not run on this host, with the reason. The hint lists the platforms it runs on. A reason of `unknown` means nobody has found out why yet.                                                                                                                                                                   |
| `unsupported.<rule>`          | The same for each rule or compiler that runs on fewer platforms than its language, such as `unsupported.cc_msvc`, and for each target that some builds skip on every platform, such as `unsupported.cuda_without_gpu`.                                                                                                                             |
| `unsupported.tool_<tool>`     | The same for each pinned tool with no release for this host.                                                                                                                                                                                                                                                                                       |
| `unsupported.<family>.<tool>` | The same for each tool this host lacks, from the detected, enabled families.                                                                                                                                                                                                                                                                       |
| `MODULE.bazel`                | `warn` when the `dx` tags in `MODULE.bazel` are not valid.                                                                                                                                                                                                                                                                                         |
| `workspace`                   | `warn` when dx cannot list the workspace root.                                                                                                                                                                                                                                                                                                     |

By default dx shows only `warn` and `error` checks. Add `--all` to see the `ok` ones too. `ok` passes. `warn` does not fail. `error` fails, and its hint is the fix.

## Output

Text prints one line per check that needs attention, then how many are ok. `--quiet` hides the count:

```text
tools: warn (unknown: no managed environment is selected in .cache/dx/setups/current) hint: dx sync
24 checks ok; run `dx status --all` to see every check
```

With `--all`, text prints one line for every check:

```text
toolchain.rust: ok (declared: rust 1.99.1 in MODULE.bazel) hint: bazel build //...
```

After the checks, `--all` prints the config each tool reads:

```text
config ruff: ruff.toml  override of .cache/dx/config/ruff/base.toml  edited
config taplo: .cache/dx/config/taplo/base.toml  dx base
```

One `config <tool>: <file>` line follows for each tool your workspace uses. The file is the root config file when there is one, else the base dx writes under `.cache/dx/config/`. `override of <base>` means your root file replaces the base. `dx base` means the tool reads the base itself. `edited` means the root file starts with the `dx: override of base <sha>` comment of [`dx config override`](config.md#dx-config). One `tools <family> <capability>: <tool>, ...` line follows for each detected, enabled family and capability that has tools, after `skip_tools` and the `+`/`-` edits in `MODULE.bazel`.

With `--capabilities`, text adds one `capability <name>` line per command.

With `--files`, text adds one `file <path> <owns> <state>` line per file `dx init` writes. `state` is `current`, `stale` (a dx-owned value is out of date), `missing` (an essential file is gone), `absent` (an optional file is gone), `unreadable` (dx could not read or parse the file; the `init` check gives the reason), `unknown` (dx cannot tell whether the repo needs the file) or `yours` (a `once` file that exists, which dx never rewrites). [`dx init`](init.md) lists the labels.

When a GitHub repo has no `.github/workflows/release.yml`, `--files` asks Bazel for `deployment` targets, also those made by a macro. dx lists the file as `absent` when there is one, and leaves it out when there is none. Folders with `# dx:exclude` do not count. When Bazel cannot load the other BUILD files, the file is `unknown` and the `graph` check gives the reason.

JSON streams `command_started`, one `status` event per check it shows (`name`, `severity`, `detail`, `hint`), where `severity` is `warning` or `error`, or `info` with `--all` for a check that is ok, then `command_finished`. With `--capabilities` it adds one `capability` event per command (`name`, `source`, `availability`, `detail`, `flags`, `outputs`, `reports`, `scope_policy`, `effect`, `passthrough`). `source` is `cli-grammar` or `workspace-record`. `availability` is `available`, `unavailable` or `unknown`.

With `--all`, JSON adds one `config_file` event (`tool`, `path`, `role` `root` or `base`, `base`, `edited`) per config line above, and one `tools` event (`family`, `capability`, `tools`) per line above, before any `capability` events.

With `--files` JSON adds one `owned_file` event per file (`path`, `owns`, `state`).

A failed check emits `status_check_failed` naming the checks. When `--files` cannot plan the files dx init owns, dx emits `init_failed`.

```text
dx: status_check_failed: failed checks: module, tools (see hint)
next: follow the hint of each failed check and run `dx status` again.
```

`dx --version` prints the binary version and exits `0`.

`dx status` writes no reports.

## Exit codes

| Code | Meaning                                                                                                                             |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | All checks pass.                                                                                                                    |
| `1`  | A check failed, or `--files` could not plan the files dx init owns, for example when a `dx` tag in `MODULE.bazel` is not valid.     |
| `2`  | Usage error.                                                                                                                        |
| `36` | dx could not create its temporary or profile directory, or `--files` could not read a file it needs to plan the files dx init owns. |
