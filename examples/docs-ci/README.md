# Docs CI example

This example helps you check and publish the site `dx docs` builds on GitHub Actions.

Copy `.github/workflows/docs.yml` from this directory to the same path in your repository.

Then add rules_dx to `MODULE.bazel`, the file at the root of your repository that lists the Bazel modules you depend on:

```sh
dx init --apply
```

It writes the `bazel_dep` line and the `archive_override` that downloads the release. A `bazel_dep` line alone does not work, because the Bazel Central Registry does not have rules_dx. See [`dx init`](../../docs/cli/commands/init.md#new-and-existing-trees).

[GitHub CI](../../docs/github-ci.md) lists the workflow inputs and the repository settings it needs.
