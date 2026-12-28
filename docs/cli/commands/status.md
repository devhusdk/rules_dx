# `dx status`

Use `dx status` to see what is wrong in your workspace and how to fix it. It only reads: nothing is downloaded, installed or repaired.

```sh
dx status
dx status --all
dx status --output json
dx --version
```

## Usage

```text
dx status [--all] [--capabilities] [--files] [--output text|json]
```

## Flags

| Flag             | What it does                                                                               |
| ---------------- | ------------------------------------------------------------------------------------------ |
| `--all`          | Also show passing checks, the root tool configs dx binds and each language's tools.        |
| `--capabilities` | Add a record per command and one for `workspace:tools`.                                    |
| `--files`        | Add a record per file [`dx init`](init.md) writes, with what dx owns and the file's state. |

The [global flags](README.md) work too. There are no scopes (passing one is a usage error) and no reports.

## Checks

Only `warn` and `error` checks show unless you pass `--all`. `warn` doesn't fail; `error` does, and its hint is the fix.

| Check                                                                                                | Tells you about                                                                                                  |
| ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `toolchain`, `toolchain.<lang>`                                                                      | The language versions declared in `MODULE.bazel`.                                                                |
| `bazel`                                                                                              | Bazel or Bazelisk on `PATH`, and a `.bazelversion` that matches what this dx needs.                              |
| `module`                                                                                             | The `rules_dx` version in `MODULE.bazel` differs from `dx`. Run `dx init` or `dx upgrade`.                       |
| `MODULE.bazel`                                                                                       | Invalid `dx` tags.                                                                                               |
| `init`, `init_plan`                                                                                  | Files `dx init` writes that are missing or stale, or files it can't compare ([plan](init.md#init-plan)).         |
| `graph`                                                                                              | With `--files`: the build graph can't say whether you need `.github/workflows/release.yml`.                      |
| `host`                                                                                               | Whether your platform is supported.                                                                              |
| `exec_tools`                                                                                         | `--host_compilation_mode=fastbuild` is not set for `build` or `dx_build_dev`.                                    |
| `tools`, `ide`                                                                                       | Tool links from `dx sync` are missing or broken. Fix with `dx sync`.                                             |
| `shim`                                                                                               | dx ran directly, not through the [global shim](README.md#global-shim).                                           |
| `lease`                                                                                              | In a `dx worktree` slot, who holds it and its branch.                                                            |
| `remote_cache`                                                                                       | The [remote cache](../../remote-cache.md) URL, where the key came from, whether it works, and last build's hits. |
| `git`                                                                                                | No `git` on `PATH` (not on Windows).                                                                             |
| `proxy`, `ca`                                                                                        | The [proxy and certificates](../../proxy-and-ca.md) dx uses. Bazel reads `HTTPS_PROXY`.                          |
| `disk`                                                                                               | Less than 20 GiB free, or less than `DX_DISK_WARN_BELOW_BYTES`.                                                  |
| `workspace`                                                                                          | The workspace root can't be listed.                                                                              |
| `unsupported.<lang>`, `unsupported.<rule>`, `unsupported.tool_<tool>`, `unsupported.<family>.<tool>` | What doesn't run on this host, and why.                                                                          |

## Output

```text
tools: warn (unknown: no managed environment is selected in .cache/dx/setups/current) hint: dx sync
24 checks ok; run `dx status --all` to see every check
```

With `--all` every check prints, followed by a `config <tool>: <file>` line for each tool the workspace uses and `tools <family> <capability>: <tool>, ...` after your `skip_tools` and `+`/`-` edits.

The config line names the file the tool reads: your root file, else the base under `.cache/dx/config/`. `edited` means the root file starts with the `dx: override of base <sha>` comment from [`dx config override`](config.md#dx-config):

```text
config ruff: ruff.toml  override of .cache/dx/config/ruff/base.toml  edited
config taplo: .cache/dx/config/taplo/base.toml  dx base
```

`--capabilities` adds `capability <name>` lines. `--files` adds `file <path> <owns> <state>` lines, where `owns` is `whole`, `extends`, `keys`, `block`, `lines`, `pin` or `once`, and `state` is `current`, `stale`, `missing`, `absent`, `unreadable`, `unknown` or `yours` (never rewritten). Without a `release.yml`, it is listed only when your repo has a `deployment` target outside `# dx:exclude` folders.

JSON streams `command_started`, a `status` event per check (`name`, `severity`, `detail`, `hint`), then `command_finished`. `severity` is `warning`, `error`, or `info` for a passing check with `--all`, which also adds `config_file` (`tool`, `path`, `role` `root` or `base`, `base`, `edited`) and `tools` (`family`, `capability`, `tools`) events. `--capabilities` adds `capability` events (`name`, `source`, `availability`, `detail`, `flags`, `outputs`, `reports`, `scope_policy`, `effect`, `passthrough`), and `--files` adds `owned_file` events (`path`, `owns`, `state`).

A failed check emits `status_check_failed`, and a failed `--files` plan emits `init_failed`:

```text
dx: status_check_failed: failed checks: module, tools (see hint)
next: follow the hint of each failed check and run `dx status` again.
```

`dx --version` prints the version and exits `0`.

## Exit codes

| Code | Meaning                                                                                    |
| ---- | ------------------------------------------------------------------------------------------ |
| `0`  | All checks pass.                                                                           |
| `1`  | A check failed, or `--files` could not plan the files, for example on an invalid `dx` tag. |
| `2`  | Usage error.                                                                               |
| `36` | dx could not create a temporary directory, or `--files` could not read a file it needs.    |
