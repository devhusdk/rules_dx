# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | pull request, merge queue, push to `main`, nightly, dispatch | A pull request, the merge queue and push to `main` run one `check (<host>)` job per host. Each runs `tools/dx check --affected` against `HEAD^1`, the base of the change; a pull request leaves out the tests tagged `resources:nested_bazel:1`, the merge queue and push to `main` leave out the tests tagged `network-consumer`, `requires-network` or `audit`. The `e2e scope` job lists the changes that reach `//:module_srcs` or `e2e/`; when there are any, an `e2e (<host>)` job per host writes the gitignored `.dx` and rules_dx patch wiring of `e2e` with `tools/dx generate --apply`, then runs `bazel test //...` and `dx check` there. Otherwise the `e2e (<host>)` jobs are skipped and take no runner. Nightly and dispatch run the full `tools/dx check`, every test included, on every host, with `--coverage` on `linux_x86_64`, and always run `e2e`. Nightly runs at 02:41 UTC. A failed nightly opens the issue `nightly CI failed`, or comments on it while it is open; the next passing nightly closes it. Runs share a concurrency group per workflow and ref (per commit for a push to main); a newer pull request run cancels the older one, and closing a pull request starts a run whose jobs all skip and which cancels the older ones, so no runner is needed; a push to main has a group of its own, so every merge gets a run and the `trim main queue` job cancels the older ones that have started no `check` job, except the oldest of them, so a main run always finishes and the queue stays short; any other run finishes, and only the newest run waiting behind it starts. |
| `audit.yml` | daily, dispatch | Issue upkeep, and the daily `dx-update.yml` dispatch. |
| `evidence.yml` | dispatch, or the `/evidence` comment | Native evidence for a scope on chosen hosts; posts `evidence/<platform>/...` commit statuses. |
| `lock-refresh.yml` | nightly at 03:17 UTC, dispatch | Runs `tools/dx generate --apply`; when a lock changed, opens or updates the one pull request on `locks/refresh` with auto-merge on, and closes it when the locks are current again. No workflow pushes to `main`; locks change only through pull requests, and `check (linux_x86_64)` fails a pull request whose locks are stale. |
| `dx-update.yml` | dispatch (from `audit.yml` daily) | Opens dependency update pull requests that auto-merge once CI is green. |
| `release.yml` | dispatch | Builds and uploads a release through `release-cells.yml` and `release-tools.yml`. |
| `release-consumer.yml` | release published, dispatch | Checks the published archives on every host. |
| `release-e2e.yml` | tag `v0.0.0-e2e.*` | Runs `reusable-release.yml` against the e2e fixtures. |
| `docs.yml` | push to `main` touching the docs | Publishes the book through `reusable-docs.yml`. |
| `comment-command.yml` | issue or pull request comment | Runs the slash commands. |
| `hosts.yml` | called | Reads `tools/ci/input_validation/hosts.txt` for every workflow that fans out over hosts. |
| `release-cells.yml`, `release-tools.yml` | called by `release.yml` | One archive per release cell; the tool binaries. |
| `reusable-consumer.yml`, `reusable-release.yml`, `reusable-docs.yml` | called by consumers | The [consumer contract](../../docs/github-ci.md). |

`.github/rulesets/main.json` requires one check on main: `check (linux_x86_64)`.

The host table is `tools/ci/input_validation/hosts.txt`; `input_validation_test` pins every other copy to it.
