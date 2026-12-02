# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | pull request, merge queue, nightly, dispatch | `check`, `preflight` and the `ci` aggregate. Nightly adds `dogfood`, `coverage-cells`, `analysis-scaling` and `in-graph-prebuilt-guard`, and runs every `check` and `preflight` on every host. Nightly linux tests and coverage run in `coverage`, after the `coverage-shard` jobs fill the remote cache in parallel. |
| `audit.yml` | daily, dispatch | Tests that need the network, clean-machine consumer qualifications, determinism shards, pin and advisory checks, issue upkeep. Owns the `network-consumer` tests. |
| `evidence.yml` | dispatch, or the `/evidence` comment | Native evidence for a scope on chosen hosts; posts `evidence/<platform>/...` commit statuses. |
| `lock-refresh.yml` | a pull request that changes a lock input, the `lock-refresh-all-hosts` label, nightly, or dispatch | Pushes `lock: refresh` to a same-repo pull request; nightly records every host and opens an auto-merge pull request. |
| `dx-update.yml` | dispatch (from `audit.yml` daily) | Opens dependency update pull requests that auto-merge once CI is green. |
| `release.yml` | dispatch | Builds and uploads a release through `release-cells.yml` and `release-tools.yml`. |
| `release-consumer.yml` | release published, dispatch | Checks the published archives on every host. |
| `release-e2e.yml` | tag `v0.0.0-e2e.*` | Runs `reusable-release.yml` against the e2e fixtures. |
| `docs.yml` | push to `main` touching the docs | Publishes the book through `reusable-docs.yml`. |
| `cancel-on-close.yml` | pull request closed | Cancels the runs on the closed branch. |
| `comment-command.yml` | issue or pull request comment | Runs the slash commands. |
| `hosts.yml` | called | Reads `tools/ci/input_validation/hosts.txt` for every workflow that fans out over hosts. |
| `release-cells.yml`, `release-tools.yml` | called by `release.yml` | One archive per release cell; the tool binaries. |
| `reusable-consumer.yml`, `reusable-release.yml`, `reusable-docs.yml` | called by consumers | The [consumer contract](../../docs/github-ci.md). |

`.github/rulesets/main.json` requires one check on main: `ci`. On pull requests and in the merge queue `hosts` is skipped, `ci` needs `check`, `lock` and `preflight`, and neither `check` nor `preflight` waits for it. In the merge queue the `check` first step requires the evidence statuses to be green; nightly and on dispatch it needs every other job too. The `.github/actions/needs-gate` action derives that from `toJSON(needs)`.

Land a pull request with `gh pr merge <n> --squash --auto`. It joins the merge queue and merges once `ci` passes on the queued commit. Never use `--admin`.

Nightly `ci.yml` opens, updates or closes the issue labelled `nightly-red`; `audit.yml` rewrites the pinned issue labelled `known-red`.

The host table is `tools/ci/input_validation/hosts.txt`; `input_validation_test` pins every other copy to it.
