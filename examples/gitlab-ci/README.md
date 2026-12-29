# GitLab CI example

This example helps you run rules_dx checks, builds and tests on GitLab CI.

Write the setup into your repository:

```sh
dx init --ci gitlab --apply
```

It writes a `.gitlab-ci.yml` that includes the rules_dx template at a pinned
commit; to update, change the commit in the `include:` URL. The template runs
`check`, `test` and `coverage` on Linux, plus `fuzz`, `bench` and
`deploy_dry_run` when you turn them on:

```sh
bazel run @rules_dx//dx/launch:dx -- check --report sarif=reports/dx.sarif //...
bazel run @rules_dx//dx/launch:dx -- test --report junit=reports/junit.xml //...
bazel run @rules_dx//dx/launch:dx -- coverage --report lcov=reports/coverage.lcov //...
```

## Inputs

The inputs have the same names as in the GitHub workflow:

```yaml
include:
  - remote: https://raw.githubusercontent.com/devhusdk/rules_dx/<commit>/ci/gitlab/dx.gitlab-ci.yml
    inputs:
      bench: true
      fuzz: true
```

| Input                  | What it does                                                                                                     |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `link_check_online`    | Default `false`. Outside merge requests, `check` also runs `dx lint --online //...`.                             |
| `deploy_dry_run`       | Default `false`. Runs `dx deploy //...` as a dry run. Log in `reports/deploy.log`.                               |
| `fuzz`                 | Default `false`. Runs `dx fuzz`. A crash fails the job and keeps `.cache/dx/fuzz` under `reports/`.              |
| `fuzz_time`            | Default `300s`. Time per fuzz target: `90s`, `5m` or `1h`.                                                       |
| `bench`                | Default `false`. Runs `dx bench`, and on merge requests compares with the merge base. See `reports/bench.txt`.   |
| `bench_max_regression` | Default `20`. Percent a benchmark may slow down before the job fails.                                            |
| `rules_dx_repo`        | Default `rules_dx`. The `repo_name` your `MODULE.bazel` gives rules_dx; `dx init --apply` sets it in a new file. |

Coverage minimums come from `dx.settings` in `MODULE.bazel` (`coverage_min`,
`coverage_min_changed_lines`).

Unlike the GitHub workflow, this one runs on Linux x86_64 only and has no
`security-audit` job (`dx security` and `dx license`), `invocation_id`,
`remote_cache` input or fuzz corpus artifact.

## Other CI providers

To run the same steps on another CI provider:

1. Install Bazelisk as `bazel` and check its SHA-256.
2. Commit `.bazelversion`.
3. Set `XDG_CACHE_HOME` to `.cache/home` inside the checkout.
4. Run `mkdir -p reports`, then the `dx` lines above.

## Consumer setup

`dx init --ci gitlab --apply` declares rules_dx in `MODULE.bazel`: a `bazel_dep`
line and the `archive_override` that downloads the release. A `bazel_dep` line
alone does not work, because the Bazel Central Registry does not have rules_dx.
See [`dx init`](../../docs/cli/commands/init.md#new-and-existing-trees).

Commit `MODULE.bazel.lock` and `.bazelversion`, add `.cache/` and `reports/` to
`.gitignore`, and add `".cache",` to `ignore_directories` in `REPO.bazel`.

## Reports

Every job keeps `reports/` as an artifact, even when it fails (not when it
times out). `reports/junit.xml` shows in the merge request;
`coverage.lcov` and `dx.sarif` are plain artifacts.

A job exits with the `dx` exit code. It also fails with `1` if a report is
missing or empty, or the run changed files.

## Caching

Jobs share the Bazel repository cache under `.cache/home/bazel/`, keyed on
`MODULE.bazel.lock` and `.bazelversion`.

## Remote cache

Opt in with GitLab CI/CD variables:

1. Add `DX_REMOTE_CACHE` with the cache URL, for example
   `grpcs://cache.example.com`. Mark it protected.
2. If the cache needs a header, add `DX_REMOTE_CACHE_HEADER` as `name=value`.
   Mark it protected and masked.

The template writes `common --remote_cache=...` and, with a header,
`common --remote_header=...` to the gitignored `user.bazelrc` before each job.
Only protected branches get the variables. Merge request pipelines run
without them.

## Image and runner

The template uses a digest-pinned `buildpack-deps:noble-scm` image on the
default runner. Override `default:` in your `.gitlab-ci.yml` to change it.
