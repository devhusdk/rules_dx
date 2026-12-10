# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | pull request, merge queue, dispatch, called by `main.yml` and `nightly.yml` | A pull request and the merge queue run one `check (<host>)` job per host. They run `dx check --affected` against `HEAD^1`, which is `main`. The merge queue leaves out the tests tagged `network-consumer`, `requires-network` or `audit`. A pull request also leaves out the tests tagged `resources:nested_bazel:1`. The `main` mode checks `//...` split into four shards per host (two on macOS) by top-level directory, as listed in `tools/ci/shards.txt`. It has a 120-minute timeout, runs at most 10 jobs at once, leaves out the same tags as the merge queue, and runs `e2e` only in shard 0. The `full` mode runs the full `dx check` with every test on every host, and adds `--coverage` on `linux_x86_64`. Dispatch runs `full` unless you pass `-f mode=main`. After `dx check`, each `check (<host>)` job runs the `e2e` consumer. A pull request and the merge queue first list the changes that reach `//:module_srcs` or `e2e/`, and run it only when there are any. The `main` and `full` modes always run it. It writes the gitignored `.dx` and rules_dx patch wiring of `e2e` with `dx generate --apply`, then runs `bazel test //...` and `dx check` there. The `e2e` steps run even when `dx check` failed, so one run shows both results. Each pull request has its own concurrency group, and a newer run cancels the older one. Closing a pull request starts a run whose jobs all skip, which cancels the older runs without using a runner. A `main` run has one group per commit, so every run it starts finishes. Any other run finishes too, but only the newest run waiting in its group starts. |
| `main.yml` | every 3 hours, dispatch | Calls `ci.yml` in `main` mode on the newest `main` commit. A scheduled run skips a commit that an earlier `main.yml` run already took; dispatch always runs. |
| `nightly.yml` | 02:41 UTC, dispatch | Calls `ci.yml` in `full` mode and the check-only `reusable-docs.yml` as the nightly run. A failed nightly opens the issue `nightly CI failed`, or comments on it while it is open; the next passing nightly closes it. |
| `audit.yml` | daily, dispatch | Issue upkeep, and the daily `dx-update.yml` dispatch. |
| `evidence.yml` | dispatch, or the `/evidence` comment | Native evidence for a scope on chosen hosts; posts `evidence/<platform>/...` commit statuses. |
| `lock-refresh.yml` | nightly at 03:17 UTC, dispatch | Runs `dx generate --apply`; when a lock changed, opens or updates the one pull request on `locks/refresh` with auto-merge on, and closes it when the locks are current again. No workflow pushes to `main`; locks change only through pull requests, and `check (linux_x86_64)` fails a pull request whose locks are stale. |
| `dx-update.yml` | dispatch (from `audit.yml` daily) | Opens dependency update pull requests that auto-merge once CI is green. |
| `release.yml` | dispatch | Builds and uploads a release through `release-cells.yml` and `release-tools.yml`. |
| `release-consumer.yml` | release published, dispatch | Checks the published archives on every host. |
| `release-e2e.yml` | tag `v0.0.0-e2e.*` | Runs `reusable-release.yml` against the e2e fixtures. |
| `docs.yml` | push to `main` touching the docs | One job: checks, builds and publishes the book. |
| `comment-command.yml` | issue or pull request comment | Runs the slash commands. |
| `hosts.yml` | called | Reads `tools/ci/input_validation/hosts.txt` for every workflow that fans out over hosts. |
| `release-cells.yml`, `release-tools.yml` | called by `release.yml` | One archive per release cell; the tool binaries. |
| `reusable-consumer.yml`, `reusable-release.yml`, `reusable-docs.yml` | called by consumers | The [consumer contract](../../docs/github-ci.md). |

`.github/rulesets/main.json` requires the six `check (<host>)` jobs on main.

The host table is `tools/ci/input_validation/hosts.txt`; `input_validation_test` pins every other copy to it.
