# Docs CI example

This example helps you check and publish the site `dx docs` builds on GitHub Actions.

Copy `.github/workflows/docs.yml` from this directory to the same path in your repository.

Then add `rules_dx` to `MODULE.bazel`, the file at the root of your repository that lists the Bazel modules you depend on:

```python
bazel_dep(name = "rules_dx", version = "<release>")
```

[GitHub CI](../../docs/github-ci.md) lists the workflow inputs and the repository settings it needs.
