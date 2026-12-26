# Docs CI example

This example helps you check and publish an mdBook docs site on GitHub Actions.

Copy `.github/workflows/docs.yml` from this directory to the same path in your repository.

Set `site` in the copied file to the label of the target that builds your rendered mdBook site.

Then add `rules_dx` to `MODULE.bazel`, the file at the root of your repository that lists the Bazel modules you depend on:

```python
bazel_dep(name = "rules_dx", version = "<release>")
```

[GitHub CI](../../docs/github-ci.md) lists the workflow inputs and the repository settings it needs.
