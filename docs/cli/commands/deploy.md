# `dx deploy`

Use `dx deploy` to see what a deploy target would publish, then publish it with `--apply`.

```sh
dx deploy //app:deploy
NPM_PUBLISH_APPROVED=1 dx deploy --apply //pkg:npm
dx deploy --debug //app:deploy
dx deploy //app:deploy -- <launcher-args>
dx deploy //...
```

A deploy target is a `deployment` or one of the [deploy rules](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md).

## Usage

```text
dx deploy [--apply] [--debug|--release] <label> [-- app-args ...]
dx deploy [--debug|--release] <pattern> [-- app-args ...]
```

## Dry run and publish

Without `--apply`, dx builds the target and runs its launcher with `DX_DEPLOY_LIVE=0`: it stages, validates and prints what it would publish, needing no credentials. A plain executable that isn't a deploy rule is only built.

With `--apply`, `DX_DEPLOY_LIVE=1`, and the launcher needs its approval variable (such as `NPM_PUBLISH_APPROVED=1`) and registry credentials from your shell or CI. The deploy rules reference lists both. A plain executable then runs too.

`--apply` behaves the same in an AI agent session.

A pattern such as `//...` dry runs every `deployment` tagged `release` in it, such as in a pull request job. Folders with [`# dx:exclude`](config.md#leave-out-a-folder) are skipped. A deployment that this platform cannot build, such as through `target_compatible_with`, is skipped with a `targets_skipped` notice. A pattern with no release deployment prints `no release deployments in <pattern>` and exits `0`.

Go, Julia, Swift and dub are released by git tag instead: see [Registries released by tag](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#registries-released-by-tag).

## Flags

| Flag                                                                                   | What it does                            |
| -------------------------------------------------------------------------------------- | --------------------------------------- |
| `--apply`                                                                              | Publishes.                              |
| `--debug`, `--release`                                                                 | Picks the build mode.                   |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).  |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags). |

The build mode is your flag, else the target's `build_mode`, else release. The launcher sees it in `DX_BUILD_MODE`.

## Scopes

One label, or one pattern without `--apply`. Anything else is a usage error that lists every `deployment` label.

## Output

Text prints a summary, the build and launcher output, and for a dry run:

- `Size of <label>: <size> (size_budget <budget>)` when there is a budget;
- `SBOM of <label>: <file> <n> packages` for [`*_deploy` targets](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#sbom) with files;
- `Dry run of <label> (nothing published; publish with: <command>)`.

With `--output json`, `command_started` has `mode` `check` or `default`, an `operation` names each target, and `notice` codes are `deploy_size`, `deploy_sbom`, `deploy_dry_run`, `deploy_validated`, `targets_skipped` and `no_release_deployments`. Errors are `application_failed` (launcher) and `query_failed`. Build and launcher output goes to stderr. There are no reports.

## Exit codes

| Code                | Meaning                                                                                                                                                                  |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `0`                 | Success.                                                                                                                                                                 |
| `1`                 | Failure, including a package in the pattern that does not load.                                                                                                          |
| `2`                 | Usage or scope error: no label, a pattern with `--apply`, several scopes, a target that is neither a deploy rule nor executable, or one that this platform cannot build. |
| `36`                | dx could not lock the [worktree slot](worktree.md) it runs in.                                                                                                           |
| Bazel's code        | The build failed.                                                                                                                                                        |
| The launcher's code | The launcher exited nonzero.                                                                                                                                             |
| `128`+N             | A signal stopped the launcher or dx.                                                                                                                                     |

With a pattern, every release deployment runs, and dx exits with the first failure's code.
