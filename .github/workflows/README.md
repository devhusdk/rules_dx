# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | pull request, merge queue, push to `main`, dispatch, called by `nightly.yml` | One `check (<host>)` job per host runs `dx check //...`. `linux_x86_64` adds `--coverage`. Each Windows host also runs `check (<host>, symlinks off)`. A pull request from a fork reads the remote cache and does not write it. |
| `prebuilt.yml` | dispatch; push to `main` and closed pull request that change `cli/prebuilt/prebuilt.json` | A dispatch builds the prebuilt tools on every host, a push publishes the drafts `main` pins, and a closed pull request deletes its drafts. `docs/design/tool-prebuilts.md` describes the steps. |
| `nightly.yml` | 02:41 UTC, dispatch | Calls `ci.yml` and the check-only `reusable-docs.yml`. A failure opens the issue `nightly CI failed` or comments on it; the next pass closes it. |
| `audit.yml` | 03:17 UTC, dispatch | Issue upkeep, and the daily `dx-update.yml` dispatch. |
| `evidence.yml` | dispatch, or the `/evidence` comment | Runs a scope on chosen hosts and posts `evidence/<platform>/...` commit statuses. |
| `lock-refresh.yml` | 03:17 UTC, dispatch | Runs `dx generate --apply` and keeps one auto-merge pull request on `locks/refresh` while a lock is stale. |
| `dx-update.yml` | dispatch (from `audit.yml` daily) | Opens dependency update pull requests that auto-merge once CI is green. |
| `release.yml` | dispatch | Builds and uploads a release through `release-cells.yml` and `release-tools.yml`. |
| `release-consumer.yml` | release published, dispatch | Checks the published archives on every host. |
| `docs.yml` | push to `main` that touches the docs or a documented crate | Calls `reusable-docs.yml` with `publish: true`, which checks the book and deploys it to Pages. |
| `comment-command.yml` | issue or pull request comment | Runs the slash commands. |
| `hosts.yml` | called | Reads `tools/ci/input_validation/hosts.txt` for every workflow that fans out over hosts. |
| `release-cells.yml`, `release-tools.yml` | called by `release.yml` | One archive per release cell; the tool binaries. |
| `reusable-consumer.yml`, `reusable-release.yml`, `reusable-docs.yml` | called by consumers | The [consumer contract](../../docs/github-ci.md). |

`.github/rulesets/main.json` names the check jobs that main requires.

The host table is `tools/ci/input_validation/hosts.txt`; `input_validation_test` pins every other copy to it.
