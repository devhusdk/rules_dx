# Helm

This directory helps you format and check Helm charts with rules_dx.
The [Helm page](https://devhusdk.github.io/rules_dx/docs/languages/helm.html) shows setup, every rule and the tools dx runs.

## Quality

`dx lint` runs `helm` on each `helm_library`. `dx generate` writes one for each
chart, a folder with a `Chart.yaml`. A chart in the `charts/` folder of another
chart joins the `srcs` of that chart, and a `.tgz` there goes in `subcharts`.

prettier formats `Chart.yaml`, `values.yaml` and the other plain YAML and
JSON files in a chart. `dx format` leaves these files as written:

- Go templates: the files under `templates/` next to a `Chart.yaml`, and `*.tpl` files.
- Files of a type prettier does not know, such as `Chart.lock` and `LICENSE`.

## Checks

To run one check of one target, name both:

```sh
dx lint //charts/app
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each `helm_library` also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Packaging

### Charts

`helm_library` owns one chart, in the Bazel package that holds `Chart.yaml`
(a package is a directory with a `BUILD.bazel` file). Every file in `srcs`
must live in that package. Put vendored subchart archives, `.tgz` files under `charts/`, in
`subcharts`.

```python
load("@rules_dx//helm:defs.bzl", "helm_library")

helm_library(
    name = "chart",
    srcs = [
        "Chart.yaml",
        "templates/cm.yaml",
        "values.yaml",
    ],
    subcharts = ["charts/redis-20.1.0.tgz"],
)
```

### Charts with dependencies

`dx lint` renders the chart without network access, so the archives of its dependencies must be in the repository.
Without them it reports `found in Chart.yaml, but missing in charts/ directory`.

1. Download the archives with Helm:

   ```sh
   helm dependency update charts/app
   ```

2. If `.gitignore` has a line for `charts/app/charts/` or `*.tgz`, remove it. dx leaves out files that Git ignores.
3. Add the archives to `subcharts`:

   ```sh
   dx generate --apply
   ```

4. Commit `Chart.lock` and the archives.

To update a dependency, change its version in `Chart.yaml` and repeat the steps.
