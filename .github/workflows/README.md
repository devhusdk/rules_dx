# CI Workflows

The job lists and steps live in the YAML; this table says when each workflow runs.

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `ci.yml` | push to `main`, dispatch | One `check (<host>)` job per host runs `dx check //...`. `linux_x86_64` adds `--coverage`, which runs the tests once, under coverage, in the same build as the checks. Coverage below `coverage_min` does not fail that job: `coverage (linux_x86_64)` waits for the check jobs, reads the coverage report of `linux_x86_64` and fails when the report is missing, unusable or below the minimum. Main does not require it. Each Windows host also runs `check (<host>, symlinks off)`. One run per branch is active. The newest waiting run starts when it ends, and replaces an older waiting one. The token of every job can only read. |
| `prebuilt.yml` | dispatch on `main` with a `branch` | Builds the prebuilt tools of the branch on every host, publishes them in `devhusdk/rules_dx_prebuilts` and pushes the pins to the branch. `docs/design/tool-prebuilts.md` describes the steps. |
| `prebuilt-pins.yml` | pull request that changes `cli/prebuilt/prebuilt.json` | Downloads every changed pin without a login and verifies that `prebuilt.yml` on `main` attested it. |
| `prebuilt-clean.yml` | dispatch on `main`, with `delete` to delete | Lists the old releases in `devhusdk/rules_dx_prebuilts` that nothing ever pinned. |
| `audit.yml` | 03:17 UTC, dispatch | Issue upkeep. |
| `evidence.yml` | dispatch, or a review that starts with `/evidence` | Runs a scope on chosen hosts and posts `evidence/<platform>/...` commit statuses. |
| `lock-refresh.yml` | nightly at 03:17 UTC, dispatch | Runs `dx generate --apply` with a token that can only read, and hands the changed locks to `publish-updates.yml` as a patch for the one pull request on `locks/refresh`. When the locks are current, that pull request is closed. No workflow pushes to `main`; locks change only through pull requests, and `check (linux_x86_64)` fails a pull request whose locks are stale. |
| `security.yml` | dispatch | Runs `dx security //...` and `dx license //...`. The license step also runs when the security step fails. |
| `outside-repos.yml` | dispatch | Runs `dx init --apply`, `dx check`, `dx build` and `dx test` in each repository of `tools/ci/outside_repos/repos.json`, one job per repository. A repository with `expect_findings` passes only when `dx check` works and reports problems in the repository's own files, all from the tools that the entry names. `user_steps` are the lines that dx asks the user to add; the job adds them and runs `dx generate --apply`. A repository has five hours for all its steps, and the report is written after each step. Those jobs run code that we did not write, so they hold no secret and their token can only read. Each job shows its result in the run summary. |
| `switched-off.yml` | dispatch | Runs `//tools/ci/off_state:off_state_bin` with a token that can only read. It fails when GitHub shows something as off that `off.json` does not list, when an entry is no longer true, when an issue named there or by a pending conformance test is closed, when the `evidence` of a platform limit in a `lang.json` no longer holds, and when GitHub or PyPI gives no usable answer. It cannot report that it is disabled itself. |
| `dx-update.yml` | 04:17 UTC, dispatch | Runs `dx update --pr --export` with a token that can only read, and hands a patch for each update to `publish-updates.yml`. |
| `release.yml` | dispatch | Builds and uploads a release through `release-cells.yml` and `release-tools.yml`. |
| `release-consumer.yml` | release published, dispatch | Checks the published archives on every host. |
| `docs.yml` | push to `main` that touches the docs, the command or error code definitions or a documented crate | Calls `reusable-docs.yml` with `publish: true`, which checks the book and deploys it to Pages. |
| `comment-command.yml` | pull request review | Runs the slash commands. |
| `publish-updates.yml` | called by `dx-update.yml` and `lock-refresh.yml` | Checks each patch without running anything from it: `tools/ci/maintenance/check_update.sh` names the files an update may change. Then opens, edits or closes the pull requests with the update App token and calls `tested-merge.yml` for each one, one at a time. It publishes no change under `.github/` or `tools/ci/`: the run warns, and you open that pull request with `dx update --pr --allow-major <group>`. |
| `tested-merge.yml` | called by `publish-updates.yml` | Runs up to three rounds of `tested-merge-round.yml` for one pull request. It is called with the commit that `publish-updates.yml` pushed, and a round accepts only that commit or the merge commit of the round before. The next round starts only when `main` changed a file of the update during the checks. All runs share one concurrency group. |
| `tested-merge-round.yml` | called by `tested-merge.yml` | Merges `main` into the pull request, then runs `dx check` on that commit, on the hosts and with the scope of `ci.yml`, with a token that can only read. When every job passes, it checks the files of the pull request against the update rules again and merges exactly that commit. `main` may have moved meanwhile when it changed no file of the update and the merge is clean. When a job fails, is cancelled, times out or did not run, when anyone else pushed to the branch, or when `main` changed a file of the update in the last round, the pull request stays open with a comment that names the reason. |
| `release-cells.yml`, `release-tools.yml` | called by `release.yml` | One archive per release cell; the tool binaries. |
| `reusable-consumer.yml`, `reusable-release.yml`, `reusable-docs.yml` | called by consumers | The [consumer contract](../../docs/github-ci.md). |

`.github/rulesets/main.json` names the check jobs that main requires.

`tools/ci/ci_workflow/off.json` lists what no automatic run covers: a workflow, a job, a host, a step that may fail, or an input that is off. The test cannot read repository variables, so it counts each one as unset. Each entry gives a reason and either the open issue that will switch it on again or `"stays_off": true`, a decision to leave it off. `ci_layout_test` fails when the list and the workflows differ.

Three kinds of entry are only visible on GitHub, so `switched-off.yml` checks them: `disabled`, a workflow that is switched off there; `event`, a `push`, `schedule`, `pull_request` or `pull_request_target` trigger that once ran and that the workflow no longer has, while another trigger still starts it (runs of `push` and `schedule` count only on `main`); and `green run`, a workflow whose last green run on `main` is more than 7 days old for a push trigger, or older than twice the longest wait between two runs of its schedule. A schedule cannot name a day of the month or a month. A new trigger counts as red until its first green run, except in `switched-off.yml` itself, which could otherwise never turn green.

Limits: GitHub does not list a deleted or renamed workflow under its old path, so nothing reports the triggers it had. A pull request that tries out a `pull_request` trigger counts as a run of that trigger. Of the `if` conditions, only `github.event_name` and repository variables are evaluated, so a job that `github.ref` or another context turns off is not reported.

To see whether another way of running the check job, such as with coverage, runs the same tests, run it both ways on the same commit. Download the `test-timings-<host>` artifact of each run into its own directory and compare them:

```sh
bazel run //tools/ci/producers:producers_bin -- --lost-tests before/ after/
```

It fails when a test of the first run is missing from the second, was skipped or not built there, or ran there with a missing shard, a missing configuration or fewer executed cases. It ignores whether a test passed. A test that writes no `test.xml` of its own, such as a Rust test binary, counts as one case, so a case lost inside it does not show. Coverage gives every configuration another ID. A label that ran in one configuration in each run is compared across that change. It fails on a label with several configurations, skipped ones included, whose IDs differ, because it cannot tell which one was lost. A label that is in one configuration per report, and ran in only one of the reports of a run, counts as one configuration. It rejects a run that dx marked as incomplete, and one whose results lack case counts, as coverage results of older dx versions do.

The host table is `tools/ci/input_validation/hosts.txt`; `input_validation_test` pins every other copy to it.
