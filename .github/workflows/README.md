# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | pull request, merge queue, dispatch, called by `nightly.yml` | A pull request and the merge queue run one `check (<host>)` job per host. They run `dx check --affected` against `HEAD^1`, which is `main`, and run every test the Bazel graph says the change reaches, whatever its tags. The `e2e` consumer checks are the tests `//tools/ci:e2e_consumer_generate_test`, `//tools/ci:e2e_consumer_format_test`, `//tools/ci:e2e_consumer_lint_test`, `//tools/ci:e2e_consumer_typecheck_test`, `//tools/ci:e2e_generate_clean_test`, `//tools/ci:e2e_internal_bzl_test` and `//tools/ci:e2e_root_only_tag_test`. They read `//:module_srcs`, the `e2e/` snapshot `@dx_consumer_fixtures//:e2e.json` and the `dx` CLI, so `--affected` selects them only when one of those changes. Every run, from a fork or not, passes `--//config:cross_tests` through `tools/ci/check.sh`, so the foreign-platform tests run without `--config=ci`; local runs leave it off. The nested Bazel of the `e2e` tests gets the remote cache flags of the job through `DX_E2E_BAZEL_FLAGS`; the credential helper reads the key from a file next to it, so no key reaches the test env. Called by `nightly.yml` or dispatched, it runs the full `dx check` with every test on every host, and adds `--coverage` on `linux_x86_64`. Each pull request has its own concurrency group, and a newer run cancels the older one. Closing a pull request starts a run whose jobs all skip, which cancels the older runs without using a runner. Any other run finishes, but only the newest run waiting in its group starts. |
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
