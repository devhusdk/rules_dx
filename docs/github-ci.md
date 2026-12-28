# GitHub CI

This page helps you run rules_dx checks, docs, updates and releases in GitHub Actions.

Your workflows call reusable workflows from rules_dx with `uses:`, pinned to a rules_dx commit.

## Set up

1. Write the workflow files, with `dx` installed as in the [tutorial](tutorial.md#install). A project you made with `dx init --apply` already has them. A Bazel repository you set up by hand needs `bazel_dep(name = "rules_dx", version = "...")` first, as in [Adopting an existing Bazel repo](adopting-existing-bazel.md).

   ```sh
   dx init --apply
   ```

   Init writes `.github/workflows/ci.yml` and, when missing, `dx-update.yml`. It adds `release.yml` when a BUILD file declares a `deployment` or a `*_deploy` target. In an existing `ci.yml` it only updates the rules_dx commit. See [`dx init`](cli/commands/init.md).

2. Commit what init wrote, including `.dx/bazelrc` and `MODULE.bazel.lock`, and open a pull request.

3. Once the checks have run, require `dx / dx-ci (aggregate)` in branch protection. Don't require the per-platform jobs.

4. Set the [repository settings](#repository-settings). For update pull requests, also follow [Dependency updates](#dependency-updates).

A [remote cache](#caches) is optional.

## Example: the CI workflow

This `ci.yml` checks Linux x86_64 and dry-runs the release deployments:

<!-- snippet: examples/consumer-ci/.github/workflows/ci.yml -->

```yaml
---
name: ci
on:
  pull_request: {}
  merge_group:
    types: [checks_requested]
  push:
    branches: [main]
  workflow_dispatch: {}
permissions: {}
jobs:
  dx:
    uses: devhusdk/rules_dx/.github/workflows/reusable-consumer.yml@4da106e0d3a6662f51ee2fc39c28c74fe45861f0
    with:
      platforms: '["linux_x86_64"]'
      deploy_dry_run: true
    secrets:
      BUILDBUDDY_API_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}
      REMOTE_CACHE_HEADER: ${{ secrets.REMOTE_CACHE_HEADER }}
    permissions:
      actions: read # Why: the last job reads the results of the other jobs.
      contents: read # Why: each job checks out the repository.
      pull-requests: write # Why: the checks job comments its report on the pull request.
```

The `ci.yml` that init writes uses your default branch under `push` (it tells you if it had to guess it) and takes `remote_cache` from `vars.DX_REMOTE_CACHE`. Change behaviour with the [inputs](#inputs) under `with:`.

## What the job runs

Each platform gets a `checks (<platform>)` job, which runs these in order. A failing check doesn't stop the next one.

| Check           | Command               | Reports                                                     |
| --------------- | --------------------- | ----------------------------------------------------------- |
| `check`         | `dx check --coverage` | `check.sarif`, and `coverage.lcov` in the coverage artifact |
| `license-audit` | `dx license //...`    | none                                                        |
| `build`         | `dx build --timings`  | `failures.json`                                             |

[`dx check --coverage`](cli/commands/check.md) checks generated files, formatting, lint and types, builds everything and runs every test once. So the summary shows no separate build or test step. CI never builds without coverage, so run `dx build` to catch errors only a normal build has.

The other jobs:

| Job                               | What it does                                                                                                  |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `validate (inputs)`               | Checks the inputs. Runs first.                                                                                |
| `security-audit`                  | Runs `dx security //...` on each platform with current advisory data.                                         |
| `coverage`                        | Fails when line coverage is below `coverage_min`. A missed minimum doesn't turn `checks` red.                 |
| `fuzz`, `bench`, `deploy dry run` | Run when their inputs are set.                                                                                |
| `dx-ci (aggregate)`               | The overall result of `validate`, `checks`, `security-audit` and `coverage`. A skipped required job fails it. |

To turn a tool off, change the `dx.tools` tag in `MODULE.bazel` ([Choose tools](cli/commands/quality.md#choose-tools)), so CI and local runs agree.

A new push to a pull request cancels the older run. On the default branch, jobs queue per platform and only the newest waiting one starts. A superseded job counts as passed.

On GitHub-hosted runners, the jobs free disk space on Linux and macOS, and on Windows use the runner's Git bash unless you set `BAZEL_SH` ([Git and shell](cli/commands/windows.md#git-and-shell)).

## Read a failure

1. Open the run summary. It shows each check's exit code and the `dx` command it ran. A failed `check` also lists its phases and the first findings.
2. Open the failed job log.
3. Download the reports:

   ```sh
   gh run download <run-id> -n dx-reports-check-linux_x86_64
   gh run download <run-id> -p 'dx-reports-*'
   ```

Reports are named `dx-reports-check-<platform>`, `-build-` and `-coverage-`, plus `-<invocation_id>` when set, and are kept 3 days. They hold test output and log tails, so treat them like logs.

For slow runs, the `dx-profiles-checks-<platform>` and `dx-profiles-security-audit-<platform>` artifacts hold Bazel profiles (open in [Perfetto](https://ui.perfetto.dev)) and execution logs that show cache hits.

Pull requests from the same repository also get a comment per platform with coverage, cache hit rate and timings.

| Message                                            | Fix                                                                           |
| -------------------------------------------------- | ----------------------------------------------------------------------------- |
| Rejected input                                     | Use a value listed under [Inputs](#inputs).                                   |
| `Config value 'ci' is not defined in any .rc file` | Add the `.bazelrc` lines under [Caches](#caches).                             |
| `advisory_refresh_failed`                          | Rerun the workflow. See [Advisory Data](cli/commands/audit.md#advisory-data). |
| Stale `MODULE.bazel.lock`                          | Run `bazel mod deps` and commit the lock file.                                |
| Skipped, cancelled or missing check                | Rerun the pull request run.                                                   |

## Caches

A remote cache stores build and test results on a server so later runs reuse them. You pass the secret and the workflow hands it to Bazel. Never put the key in `--remote_header` or an rc file.

1. For BuildBuddy, set the `BUILDBUDDY_API_KEY` secret:

   ```yaml
   secrets:
     BUILDBUDDY_API_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}
   ```

2. For another REAPI cache (Bazel's remote cache protocol), set `remote_cache`. If it needs a header, add the `REMOTE_CACHE_HEADER` secret as `name=value`; it replaces `BUILDBUDDY_API_KEY`.

   ```yaml
   with:
     remote_cache: grpcs://cache.example.com
   secrets:
     REMOTE_CACHE_HEADER: ${{ secrets.REMOTE_CACHE_HEADER }}
   ```

3. Add the cache URL to `.bazelrc`. The workflow passes `--config=ci` when a cache is set.

   ```ini
   common:ci --remote_cache=grpcs://remote.buildbuddy.io
   common:ci --remote_downloader=grpcs://remote.buildbuddy.io
   common:ci --remote_downloader_local_fallback
   ```

`dx init --apply` puts the other CI flags in `.dx/bazelrc`. Pull requests don't upload to the cache.

Without a remote cache, the workflow keeps Bazel's caches in GitHub Actions caches. Pull requests from forks have no secrets and use those too, unless you set `remote_cache`. See [Remote cache](remote-cache.md).

## Inputs

The `with:` inputs of `reusable-consumer.yml`:

| Input                  | Meaning                                                                                                                                                                                                                                                                                 |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `platforms`            | JSON array, not empty. Default `["linux_x86_64"]`. Values: `linux_x86_64`, `linux_arm64`, `macos_arm64`, `macos_x86_64`, `windows_x86_64`, `windows_arm64`.                                                                                                                             |
| `link_check_online`    | Default `false`. Also run `dx lint --online` to check external links. Ignored on pull requests, so call the workflow from a `schedule` trigger. Reports: `dx-reports-lint-<platform>`.                                                                                                  |
| `fuzz`                 | Default `false`. Run [`dx fuzz`](cli/commands/fuzz.md) on Linux x86_64. The corpus carries over between default-branch runs. A crash fails the job; the log shows how to reproduce it and `dx-fuzz-crashes` holds the files. Artifact names end in `-<invocation_id>` when you set one. |
| `fuzz_time`            | Default `300s`. Time per fuzz target, such as `90s`, `5m` or `1h`.                                                                                                                                                                                                                      |
| `bench`                | Default `false`. Run [`dx bench`](cli/commands/bench.md) on Linux x86_64. Pull requests compare with the base branch. A failed bench step uploads nothing, and the artifact name ends in `-<invocation_id>` when you set one.                                                           |
| `bench_max_regression` | Default `20`. Percent (0 to 100) a benchmark may slow down before the pull request fails.                                                                                                                                                                                               |
| `deploy_dry_run`       | Default `false`. Dry-run [`dx deploy`](cli/commands/deploy.md) on Linux x86_64 for every `deployment` tagged `release`, except in [`# dx:exclude`](cli/commands/config.md#leave-out-a-folder) folders.                                                                                  |
| `remote_cache`         | REAPI cache URL.                                                                                                                                                                                                                                                                        |
| `rules_dx_repo`        | Default `rules_dx`. The `repo_name` your `MODULE.bazel` gives rules_dx. Init sets it.                                                                                                                                                                                                   |
| `invocation_id`        | 1 to 40 letters, digits, `_` or `-`. Set a different one per call when a run calls the workflow several times.                                                                                                                                                                          |
| `coverage_may_fail`    | Default `false`. `true` lets `coverage` fail while `dx-ci` passes.                                                                                                                                                                                                                      |

| Secret                | Meaning                                              |
| --------------------- | ---------------------------------------------------- |
| `BUILDBUDDY_API_KEY`  | BuildBuddy API key. Optional.                        |
| `REMOTE_CACHE_HEADER` | Header for `remote_cache` as `name=value`. Optional. |

Coverage minimums come from `MODULE.bazel`, so CI and local runs match:

```starlark
dx.settings(
    coverage_min = 80,
    coverage_min_changed_lines = 90,
)
```

`coverage_min_changed_lines` fails `checks` when a pull request covers too few of the lines it adds. Outside pull requests there are none to check. See [Coverage](cli/commands/coverage.md#coverage-minimums).

## Docs workflow

To check and publish the site [`dx docs`](cli/commands/docs.md) builds from your API docs and [your own pages](cli/commands/docs.md#your-own-pages):

1. Copy the YAML below to `.github/workflows/docs.yml`.
2. Set the Pages source to GitHub Actions in the repository settings.
3. Require `docs / docs-check` in branch protection, and `docs / docs-publish (GitHub Pages)` if you publish.

<!-- snippet: examples/docs-ci/.github/workflows/docs.yml -->

```yaml
---
name: docs
on:
  pull_request: {}
  merge_group:
    types: [checks_requested]
  push:
    # Change to your default branch if it is not main.
    branches: [main]
  workflow_dispatch: {}
permissions: {}
jobs:
  docs:
    uses: devhusdk/rules_dx/.github/workflows/reusable-docs.yml@342a6a6635be74ff0e75f434b904329551c24f68
    with:
      docs_scope: "//..."
      publish: ${{ github.event_name == 'push' && github.ref == format('refs/heads/{0}', github.event.repository.default_branch) }}
    secrets:
      BUILDBUDDY_API_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}
    permissions:
      contents: read # Why: each job checks out the repository.
      pages: write # Why: the publish job deploys the site.
      id-token: write # Why: GitHub Pages checks which workflow deploys.
```

Pull requests only check. `docs-publish (GitHub Pages)` deploys the site that `docs-check` built.

| Input           | Meaning                                                                               |
| --------------- | ------------------------------------------------------------------------------------- |
| `docs_scope`    | Space-separated target patterns for `dx lint`. Default `//...`. Empty skips the lint. |
| `site`          | Target that builds your own mdBook tree. Default: the `dx docs` site.                 |
| `site_check`    | Target label for `dx docs`. Default empty, which skips it.                            |
| `publish`       | Deploy to Pages. Default `false`. Needs `pages: write` and `id-token: write`.         |
| `environment`   | Pages environment. Default `github-pages`.                                            |
| `forbid`        | Text the site must not contain, one per line.                                         |
| `landing`       | Require a landing page. Default `false`.                                              |
| `smoke_test`    | Test run after the deploy, with `DX_PAGES_URL` set and network allowed.               |
| `rules_dx_repo` | Default `rules_dx`. The `repo_name` your `MODULE.bazel` gives rules_dx.               |

## Dependency updates

`dx-update.yml` runs `dx update --pr --allow-major --automerge=all` daily at 04:00 UTC and on demand. Edit the file to change the schedule or flags.

Every update, major ones included, merges by itself once the required checks pass. With no required check, the pull request waits for you.

1. Require `dx / dx-ci (aggregate)` on the base branch.
2. Allow auto-merge in the repository settings.
3. Allow GitHub Actions to create and approve pull requests (Settings, Actions, General, Workflow permissions).
4. Create a GitHub App with read and write on Contents, Pull requests and Workflows. It lets CI run on update pull requests and lets dx update Actions pins.
5. Set the secrets `DX_UPDATE_APP_ID` and `DX_UPDATE_APP_PRIVATE_KEY`.

## Releases

`release.yml` calls `reusable-release.yml` when you push a `v*` tag.

1. Tag each `deployment` target to publish with exactly `tags = ["release"]`. A `github_deploy` also needs `tag_from_head = True`, or publishing fails on the placeholder version `v0.0.0-dryrun`.
2. Store registry tokens, such as `NPM_API_TOKEN`, as repository secrets.
3. Push a tag:

   ```sh
   git tag v1.0.0
   git push origin v1.0.0
   ```

The workflow lists the deployables, dry-runs `dx deploy` on every platform, then runs `dx deploy --apply` for each in order. If one fails, the rest stop, and the job summary shows the command that resumes.

To try it without publishing, run the workflow by hand: `publish` defaults to `false` there. Pass `true` on a tag to publish. An existing `release.yml` keeps its triggers, so add the `workflow_dispatch` input `publish` yourself and this line under `with:`:

```yaml
publish: ${{ github.event_name != 'workflow_dispatch' || inputs.publish }}
```

The caller grants `contents`, `id-token`, `attestations` and `packages` write.

A `github_deploy` creates a draft release. With signing, verify an asset with either command:

```sh
gh attestation verify <asset> -R <owner>/<repo> \
  --signer-workflow devhusdk/rules_dx/.github/workflows/reusable-release.yml
cosign verify-blob <asset> --bundle <asset>.sigstore.json \
  --certificate-identity-regexp '^https://github\.com/devhusdk/rules_dx/\.github/workflows/reusable-release\.yml@' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

A [`pypi_deploy`](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#pypi_deploy) here uploads with `PYPI_API_TOKEN` and no attestations. For trusted publishing, upload from a workflow in your own repository.

| Input           | Meaning                                                                                |
| --------------- | -------------------------------------------------------------------------------------- |
| `deployables`   | JSON array of labels, such as `["//pkg:npm"]`. Empty means every one tagged `release`. |
| `platforms`     | JSON array of platforms for the dry run. Default `["linux_x86_64"]`.                   |
| `publish`       | Default `true`. Publish after the dry run.                                             |
| `runner`        | Runner label for the `release` job. Default `ubuntu-latest`.                           |
| `rules_dx_repo` | Default `rules_dx`. The `repo_name` your `MODULE.bazel` gives rules_dx. Init sets it.  |

## Repository settings

- Approval policy for fork pull request workflows: `all_external_contributors`.
- Merge gate: require up-to-date branches, or use a merge queue.
- Workflow permissions: read-only default.
