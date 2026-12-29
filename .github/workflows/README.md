# CI Workflows

When each workflow runs. The steps are in the YAML.

| Workflow                                                             | Trigger                                                | Purpose                                                                                                                                   |
| -------------------------------------------------------------------- | ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `ci.yml`                                                             | every 2 hours on `main`, dispatch                      | Runs `reusable-consumer.yml`, what users get, on Linux and Windows. With `targets`, checks only those.                                    |
| `docs.yml`                                                           | push to `main` that touches docs or documented code    | Checks the book and deploys it to Pages.                                                                                                  |
| `reusable-consumer.yml`, `reusable-release.yml`, `reusable-docs.yml` | called by consumers                                    | The [consumer contract](../../docs/github-ci.md).                                                                                         |
| `evidence.yml`                                                       | dispatch, or a `/evidence` review                      | Runs a scope on chosen hosts and posts `evidence/<platform>/...` statuses.                                                                |
| `comment-command.yml`                                                | pull request review                                    | Runs the slash commands.                                                                                                                  |
| `security.yml`                                                       | dispatch                                               | Runs `dx security //...` and `dx license //...`.                                                                                          |
| `outside-repos.yml`                                                  | dispatch                                               | Runs `dx init`, `check`, `build` and `test` in each repository of `tools/ci/outside_repos/repos.json`, without secrets.                   |
| `switched-off.yml`                                                   | dispatch                                               | Fails when the off list below is wrong.                                                                                                   |
| `audit.yml`                                                          | 03:17 UTC, dispatch                                    | Issue upkeep.                                                                                                                             |
| `lock-refresh.yml`                                                   | 03:17 UTC, dispatch                                    | Regenerates locks into one pull request on `locks/refresh`.                                                                               |
| `dx-update.yml`                                                      | 04:17 UTC, dispatch                                    | Runs `dx update` and hands a patch per update to `publish-updates.yml`.                                                                   |
| `publish-updates.yml`                                                | called by `dx-update.yml` and `lock-refresh.yml`       | Checks each patch and opens, edits or closes its pull request.                                                                            |
| `tested-merge.yml`, `tested-merge-round.yml`                         | called by `publish-updates.yml`                        | Merges `main` into the pull request, runs `dx check`, and merges that exact commit when it passes.                                        |
| `prebuilt.yml`                                                       | dispatch on `main` with a `branch`                     | Builds and publishes prebuilt tools, or only those in `tools`, and pushes the pins to the branch. See `docs/design/prebuilt-releases.md`. |
| `prebuilt-pins.yml`                                                  | pull request that changes `cli/prebuilt/prebuilt.json` | Verifies every changed pin.                                                                                                               |
| `prebuilt-rebuild.yml`                                               | 01:17 UTC Saturday, dispatch, called by `release.yml`  | Rebuilds every prebuilt tool twice and fails unless it matches the pins. Publishes nothing.                                               |
| `prebuilt-clean.yml`                                                 | dispatch on `main`                                     | Lists, or with `delete` removes, old unpinned releases.                                                                                   |
| `release.yml`                                                        | dispatch                                               | Builds and uploads a release through `release-cells.yml` and `release-tools.yml`.                                                         |
| `release-consumer.yml`                                               | release published, dispatch                            | Checks the published release on every host.                                                                                               |

Workflows never push to `main`: changes go through pull requests. `publish-updates.yml` refuses changes under `.github/` or `tools/ci/`, so open those yourself with `dx update --pr --allow-major <group>`.

`.github/rulesets/main.json` names the check that `main` requires. The host table is `tools/ci/input_validation/hosts.txt`.

## What is switched off

`tools/ci/ci_workflow/off.json` lists every workflow, job, host, step or input that no automatic run covers, each with a reason and either the issue that will turn it on or `"stays_off": true`. `ci_layout_test` fails when the list and the workflows differ. `switched-off.yml` checks what only GitHub knows: disabled workflows, dropped triggers, workflows without a recent green run, and limits or issues that are over.

## Compare two test runs

To check that another way of running the tests (such as with coverage) runs the same tests, run both on one commit with `--report results=<directory>/results.json`, one directory per run, then:

```sh
bazel run //tools/ci/producers:producers_bin -- --lost-tests before/ after/
```

It fails when a test of the first run is missing, skipped, unbuilt or ran fewer shards, configurations or cases in the second. It ignores pass or fail. A test without its own `test.xml`, such as a Rust test binary, counts as one case.
