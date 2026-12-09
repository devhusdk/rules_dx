# GitLab CI example

This example helps you run rules_dx checks, builds and tests on GitLab CI.

Write the setup into your repository:

```sh
dx init --ci gitlab --apply
```

It writes a `.gitlab-ci.yml` that includes the rules_dx template
`ci/gitlab/dx.gitlab-ci.yml` at a pinned commit. To update, change the commit in the
`include:` URL. The template runs three jobs on Linux runners: `check`,
`test` and `coverage`, plus `fuzz`, `bench` and `deploy_dry_run` when
their inputs are set. Each of the three runs one `dx` line. `test` also builds every
non-test target in scope. On merge requests, `check` and `test` use `--affected` instead of `//...`, `check` adds `--coverage --report lcov=reports/coverage.lcov`, and the `coverage` job is skipped:

```sh
bazel run @rules_dx//dx/launch:dx -- check --report sarif=reports/dx.sarif //...
bazel run @rules_dx//dx/launch:dx -- test --report junit=reports/junit.xml //...
bazel run @rules_dx//dx/launch:dx -- coverage --report lcov=reports/coverage.lcov //...
```

## Inputs

The template takes the inputs of the GitHub reusable workflow
(`.github/workflows/reusable-consumer.yml`) under the same names. Pass them
in the `include:` entry:

```yaml
include:
  - remote: https://raw.githubusercontent.com/devhusdk/rules_dx/<commit>/ci/gitlab/dx.gitlab-ci.yml
    inputs:
      bench: true
      fuzz: true
```

| Input | Meaning |
|---|---|
| `affected_on_pr` | Default `true`. On merge requests, `check` and `test` use `--affected`, `check` also collects coverage with `--coverage`, and the `coverage` job is skipped. |
| `buf_breaking_on_pr` | Default `false`. On merge requests, `check` also runs `dx lint --breaking-against`. |
| `link_check_online` | Default `false`. Outside merge requests, `check` also runs `dx lint --online //...`. |
| `deploy_dry_run` | Default `false`. Adds a `deploy_dry_run` job that runs `dx deploy --affected`, the dry run, on every `deployment` tagged `release`. On merge requests with `affected_on_pr` it dry-runs only the deployments the change reaches. The log is `reports/deploy.log`. |
| `fuzz` | Default `false`. Adds a `fuzz` job that runs `dx fuzz` on `dx-fuzz` targets. The log is `reports/fuzz.log`; a crash fails the job and keeps `.dx/local/fuzz` under `reports/`. |
| `fuzz_time` | Default `300s`. Time budget per fuzz target: `90s`, `5m` or `1h`. |
| `bench` | Default `false`. Adds a `bench` job that runs `dx bench`. On merge requests it first benchmarks the merge base in a worktree under `.cache/`, then runs `dx bench --compare` against it. The table is `reports/bench.txt` and the results are `reports/last.json`. |
| `bench_max_regression` | Default `20`. Percent a benchmark may be slower than the merge base before the `bench` job fails. |

The coverage minimums come from `[coverage]` in `dx.toml` (`min` and
`min_changed_lines`), not from template inputs, so CI and local runs apply the
same ones.

On merge requests the template fetches the target branch and points
`origin/HEAD` at it, so `--affected`, `--breaking-against` and changed-line
coverage find the merge base. On other pipelines it points `origin/HEAD` at
the commit itself, so the changed-line minimum has no lines to check.

Not included, compared with the GitHub reusable workflow:

- Platforms other than Linux x86_64. The GitHub input is `platforms`.
- The `security-audit` and `license-audit` checks. The GitHub input is
  `invocation_id`.
- A `remote_cache` input. Set the `DX_REMOTE_CACHE` variable below.
- The `dx-fuzz-corpus` artifact. Each `fuzz` job starts from the checked-in
  seeds.

## Other CI providers

To run the same steps on another CI provider:

1. Install Bazelisk as `bazel` and check its SHA-256.
2. Commit `.bazelversion`.
3. Set `XDG_CACHE_HOME` to `.cache` inside the checkout.
4. Run `mkdir -p reports`, then the `dx` lines above.

## Consumer setup

Declare the module in `MODULE.bazel`:

```python
bazel_dep(name = "rules_dx", version = "<release>")
```

Commit `MODULE.bazel.lock` and `.bazelversion`. The cache key reads both.

Add to `.gitignore`:

```text
.cache/
reports/
bazel-*
.dx/
```

Add to `.bazelignore`:

```text
.cache
```

## Reports

Every job keeps `reports/` as an artifact, also when the job fails. A job
that hits its timeout keeps nothing.

- `reports/junit.xml` shows in the merge request test widget.
- `reports/coverage.lcov` and `reports/dx.sarif` are plain artifacts. GitLab coverage reports take only Cobertura or
  JaCoCo, and the SARIF widget needs GitLab Ultimate.

## Exit status

A job exits with the `dx` exit code. When `dx` passes, the job still fails
with `1` if its report is missing or empty, or if the run changed tracked
or untracked files. The job prints the missing path or the changed files.

## Caching

The jobs share one cache of the Bazel repository cache under `.cache/bazel/`.
The key is `MODULE.bazel.lock` and `.bazelversion`. GitLab
keeps separate caches for protected and unprotected branches, so merge
request pipelines never write the cache that default branch pipelines read.
Bazel checks every cached file by its hash. Bazelisk is downloaded fresh in
every job.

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

The template sets a digest-pinned `buildpack-deps:noble-scm` image. Jobs run
on the default GitLab runner. Override `default:` in your `.gitlab-ci.yml` to
change it.
