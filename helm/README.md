# Helm

This directory helps you format and check Helm charts with rules_dx.

Load its rules in a `BUILD.bazel` file, the file that declares what Bazel
builds, from `@rules_dx//helm:defs.bzl`.
The tests live in `tests/`. The [Helm page](https://devhusdk.github.io/rules_dx/docs/languages/helm.html) shows
setup, every rule and the tools dx runs.

Run the Helm tests from a rules_dx checkout:

```sh
dx test //helm/...
```

## Quality

`dx lint` runs `helm` only when the scope holds a `Chart.yaml`.

prettier formats `Chart.yaml`, `values.yaml` and the other plain YAML and
JSON files in a chart. `dx format` leaves Go templates, the files under
`templates/` next to a `Chart.yaml` and `*.tpl` files, as written.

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
