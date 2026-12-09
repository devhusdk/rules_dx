# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | pull request, merge queue, push to `main`, dispatch, called by `nightly.yml` | A pull request and the merge queue run one `check (<host>)` job per host. Push to `main` checks `//...` split into four shards per host (two on macOS) by top-level directory, listed in `tools/ci/shards.txt`, with a 120-minute timeout and at most 10 jobs at once, and only shard 0 runs `e2e`; a pull request and the merge queue run `dx check --affected` against `HEAD^1`, which is `main`; the merge queue and push to `main` leave out the tests tagged `network-consumer`, `requires-network` or `audit`, and a pull request also leaves out the tests tagged `resources:nested_bazel:1`. After `dx check`, each `check (<host>)` job runs the `e2e` consumer: a pull request and the merge queue list the changes that reach `//:module_srcs` or `e2e/` and run it only when there are any; push to `main`, nightly and dispatch always run it. It writes the gitignored `.dx` and rules_dx patch wiring of `e2e` with `dx generate --apply`, then runs `bazel test //...` and `dx check` there. The `e2e` steps run even when `dx check` failed, so one run shows both results. Nightly and dispatch run the full `dx check`, every test included, on every host, with `--coverage` on `linux_x86_64`. Nightly runs through `nightly.yml`. Runs share a concurrency group per workflow and ref; a newer pull request run cancels the older one, and closing a pull request starts a run whose jobs all skip and which cancels the older ones, so no runner is needed; any other run finishes, and only the newest run waiting behind it starts. |
| `nightly.yml` | 02:41 UTC, dispatch | Calls `ci.yml` and the check-only `reusable-docs.yml` as the nightly run. A failed nightly opens the issue `nightly CI failed`, or comments on it while it is open; the next passing nightly closes it. |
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
