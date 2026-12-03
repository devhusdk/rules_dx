# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | pull request, push to `main`, merge queue, nightly, dispatch | Two tiers. A pull request runs `check` on `linux_x86_64` only: plain `dx check --affected` without coverage and without the tests tagged `resources:nested_bazel:1`. Push to `main` (every merge, since pull requests land by admin squash), the merge queue and nightly add the repo-wide steps (crate locks, locks, generate, `api/forwards.json`, foreign repos), the `preflight` job on the hosts, coverage and the nested tests (`coverage`, after the `coverage-shard` jobs fill the remote cache in parallel). Push and nightly run `check` on every host. Nightly also adds `dogfood`, `coverage-cells`, `analysis-scaling` and `in-graph-prebuilt-guard`. Nightly runs at 02:41 UTC. Runs share a concurrency group per workflow and ref; a newer pull request or push to `main` run cancels the older one, while the merge queue, nightly and dispatch runs are never cancelled. Push to `main` also runs `gate-tools`, which, after publishing, runs the affected check once with `continue-on-error` so the rule graph is saved on `main` and a pull request starts with it (a pull request restores caches only from its own ref and `main`; the push `check` is often cancelled before it can save). It publishes two bundles to the `gate-tools` release: `dx` with the gate binaries, and the `//dx:generate_check` runner. Each bundle is keyed by its own inputs. A pull request downloads a bundle when its inputs are unchanged. Otherwise it builds the gate binaries, or leaves `dx` to build the generate runner itself. The gate action hands a downloaded runner to its `dx` step alone, through `DX_GENERATE_CHECK_BIN`. |
| `audit.yml` | daily, dispatch | Tests that need the network, clean-machine consumer qualifications, determinism shards, pin and advisory checks, issue upkeep. Owns the `network-consumer` tests. |
| `evidence.yml` | dispatch, or the `/evidence` comment | Native evidence for a scope on chosen hosts; posts `evidence/<platform>/...` commit statuses. |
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

`.github/rulesets/main.json` requires one check on main: `ci`. On pull requests `hosts` and `preflight` are skipped and `ci` requires `check` alone; in the merge queue `hosts` is skipped and `ci` requires `check` and `preflight`. On push to `main` the nightly-only jobs may skip. Neither `check` nor `preflight` waits for `hosts`. In the merge queue the `check` first step requires the evidence statuses to be green; nightly and on dispatch it needs every other job too. The `.github/actions/needs-gate` action derives that from `toJSON(needs)`.

Nightly and push-to-`main` `ci.yml` open, update or close the issue labelled `nightly-red`; `audit.yml` rewrites the pinned issue labelled `known-red`.

The host table is `tools/ci/input_validation/hosts.txt`; `input_validation_test` pins every other copy to it.
