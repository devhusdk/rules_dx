# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | pull request, merge queue, dispatch, called by `nightly.yml` | A pull request and the merge queue run one `check (<host>)` job per host on a checkout with `fetch-depth: 1`, with `--config=ci-pr` so the remote cache and the affected baseline are read and never written. The merge queue runs `dx check --affected` against the baseline in the remote cache and runs every test the Bazel graph says the change reaches, whatever its tags. A pull request runs `dx check --affected --shadow --output=json`: the full run, plus a report of what `--affected` would have selected. `tools/ci/check.sh` prints the line `affected shadow: selected N of M tests, misses K`, adds it to the job summary, and the job uploads the report as `affected-shadow-<host>`. The nightly run writes the baseline: every host runs `dx check --affected --shadow --output=json` on the default branch, which publishes the baseline to the remote cache when it exits `0`, and `linux_x86_64` runs that shadow run first, in the step `Publish the affected baseline`, then `dx check --coverage //...` even when the shadow run fails, so the remote cache gets every test that built. The `e2e` consumer checks are the tests `//tools/ci:e2e_consumer_test` and `//tools/ci:e2e_prebuilt_test`. They read `//:module_srcs`, the `e2e/` snapshot `@dx_consumer_fixtures//:e2e.json` and the `dx` CLI, so `--affected` selects them only when one of those changes. Every run, from a fork or not, passes `--//config:cross_tests` through `tools/ci/check.sh`, so the foreign-platform tests run without `--config=ci`; local runs leave it off. The `check` job restores the `repository-cache` of the nested root (`/var/tmp/dx-nested`, `D:/dx-nested` on Windows) from the GitHub cache `dx-nested-repository-cache-<os>-<arch>-<hash of the MODULE.bazel.lock files>`, with the same prefix as the fallback; only nightly and default-branch runs save it, pull requests and the merge queue restore only. Every nested Bazel gets the remote cache and downloader flags of the job through `DX_NESTED_BAZEL_FLAGS`; the credential helper reads the key from a file next to it, so no key reaches the test env. Called by `nightly.yml` or dispatched, it runs the full `dx check` with every test on every host. Each pull request has its own concurrency group, and a newer run cancels the older one. Closing a pull request starts a run whose jobs all skip, which cancels the older runs without using a runner. Any other run finishes, but only the newest run waiting in its group starts. |
| `nightly.yml` | 02:41 UTC, dispatch | Calls `ci.yml` for the full run and the check-only `reusable-docs.yml` as the nightly run. A failed nightly opens the issue `nightly CI failed`, or comments on it while it is open; the next passing nightly closes it. |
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
