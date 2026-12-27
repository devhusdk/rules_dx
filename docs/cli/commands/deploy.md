# `dx deploy`

Use `dx deploy` to check what a deploy target would publish, then publish it with `--apply`.

A target is one thing Bazel builds. A label names it, such as `//app:deploy`: the package directory `app`, then the target name. A deploy target is a `deployment` or one of the deploy rules in the [deploy rules reference](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md).

## Examples

Dry run one target. Nothing is published:

```sh
dx deploy //app:deploy
```

Publish it:

```sh
NPM_PUBLISH_APPROVED=1 dx deploy --apply //pkg:npm
```

Dry run with a debug build:

```sh
dx deploy --debug //app:deploy
```

Pass arguments to the deploy launcher after `--`:

```sh
dx deploy //app:deploy -- <launcher-args>
```

Dry run as JSON events, for a script or an agent:

```sh
dx deploy //app:deploy --output=json
```

Dry run every `deployment` tagged `release`, as in a CI pull request job:

```sh
dx deploy //...
```

## Usage

```text
dx deploy [--apply] [--debug|--release] <label> [-- app-args ...]
dx deploy [--debug|--release] <pattern> [-- app-args ...]
```

## Dry run

Without `--apply`, dx builds the target, then runs its launcher with `DX_DEPLOY_LIVE=0`. The launcher stages, validates and prints what it would publish. It uploads nothing and needs no credentials. Rules with a public API check read earlier releases from the registry.

A plain executable target that is not a deploy rule is only built in a dry run.

With a pattern such as `//...`, dx dry runs every `deployment` tagged `release` in it, one after another. Targets in a folder with [`# dx:exclude`](config.md#leave-out-a-folder) are skipped. A package that does not load is skipped, its Bazel error is printed, and the run exits `1`. When the pattern holds no release deployment, dx prints `no release deployments in <pattern>` and exits `0`.

## Publish

With `--apply`, dx runs the launcher with `DX_DEPLOY_LIVE=1`. The launcher also needs its approval variable, such as `NPM_PUBLISH_APPROVED=1`, and its registry credentials from your shell or CI. The deploy rules reference lists both for each rule.

```sh
NPM_PUBLISH_APPROVED=1 dx deploy --apply //pkg:npm
```

`--apply` on a plain executable target runs it with `DX_DEPLOY_LIVE=1`.

## Agent sessions

`--apply` runs the same in an AI agent session, such as Claude Code or Codex, as in a shell. The dx agent hook neither asks nor refuses. The launcher still needs its approval variable and credentials.

## Registries released by tag

Go, Julia, Swift and dub have no deploy rule. You release them with a git tag, as [Registries released by tag](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#registries-released-by-tag) shows.

## Flags

| Flag                             | What it does                                        |
| -------------------------------- | --------------------------------------------------- |
| `--apply`                        | Publish. Runs the launcher with `DX_DEPLOY_LIVE=1`. |
| `--debug`                        | Build in debug mode.                                |
| `--release`                      | Build in release mode.                              |
| `-o, --output text\|json`        | Choose the output format.                           |
| `--workspace <dir>`              | Run in this workspace.                              |
| `-q, --quiet`                    | Hide summaries.                                     |
| `-v, --verbose`                  | Show more logs.                                     |
| `--color auto\|always\|never`    | Set color output.                                   |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.          |

`--debug` and `--release` conflict. The build mode is the flag you pass, else the target's `build_mode` attribute, else release. The launcher sees it in `DX_BUILD_MODE`.

## Scopes

Exactly one label in your workspace, such as `//app:deploy`, or one pattern such as `//...` without `--apply`. A pattern with `--apply`, several scopes, or a file path is a usage error. The error lists every `deployment` label in the repository and marks the ones tagged `release`.

## Output

Text prints a summary line, then the build and the launcher output as they run. A dry run also prints:

- `Size of <label>: <checked size> (size_budget <budget>)` when the target sets a size budget. When the build left no size stamp to read, the size is `size unknown, <stamp> is missing`.
- `SBOM of <label>: <file> <n> packages` for each [`*_deploy` target](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#sbom) that ships files.
- `Dry run of <label> (nothing published; publish with: <command>)`.
- `Validated <label> (built, not published; publish with: <command>)` for a plain executable target.

`--quiet` hides these lines. A launcher that exits nonzero prints `dx: <label> exited <code>`, even with `--quiet`, so a pattern run names each deployment that failed.

`--output=json` prints one event per line on stdout. The build and launcher output goes to stderr. The [stream rules](README.md#output) apply.

- `command_started` has `mode` `check` for a dry run and `default` with `--apply`.
- `operation` names each deploy target in `scope`. The events about that target have the same `correlation`.
- `notice` carries the dry-run lines above. Its `code` is `deploy_size`, `deploy_sbom`, `deploy_dry_run` or `deploy_validated`. The last two put the publish command in `related_command`. A pattern without a release deployment gives `no_release_deployments`.
- `error` names a failure. Its `code` is `application_failed` when the launcher exits nonzero, with the exit code in `exit_code`, and `query_failed` when a package in the pattern does not load.

`dx deploy` writes no reports.

## Exit codes

| Code                | Meaning                                                                                                                             |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `0`                 | Success.                                                                                                                            |
| `1`                 | Operational failure.                                                                                                                |
| `2`                 | Usage or scope error: no label, a pattern with `--apply`, several scopes, or a target that is neither a deploy rule nor executable. |
| `36`                | dx could not lock the [worktree slot](worktree.md) it runs in.                                                                      |
| Bazel's code        | The build failed.                                                                                                                   |
| The launcher's code | The launcher exited nonzero.                                                                                                        |
| `128`+N             | Signal N stopped the launcher or dx.                                                                                                |

With a pattern, every release deployment runs, and dx exits with the code of the first one that failed.
