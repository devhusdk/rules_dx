# Kubernetes

This directory helps you check Kubernetes manifests with rules_dx.
The [Kubernetes page](https://devhusdk.github.io/rules_dx/docs/languages/kubernetes.html) shows setup, every rule and the tools dx runs.

## Quality

`dx generate` writes a `kubernetes_library` for the manifests of a folder. A
manifest is a YAML file with `apiVersion` and `kind` at the top level.

```sh
dx lint //k8s:kubernetes
```

For Helm charts, see the [Helm page](https://devhusdk.github.io/rules_dx/docs/languages/helm.html).

## Check manifests against schemas

`dx lint` runs `kubeconform` once you give it the JSON schemas of your Kubernetes
version. dx downloads no schemas, so save one file for each kind you use:

1. Copy the files from
   [kubernetes-json-schema](https://github.com/yannh/kubernetes-json-schema) into a
   folder beside your manifests. Take them from the folder of your version that ends in
   `-standalone-strict`:

   ```sh
   mkdir -p k8s/schemas
   curl -fL -o k8s/schemas/deployment-apps-v1.json \
     https://raw.githubusercontent.com/yannh/kubernetes-json-schema/master/v1.32.0-standalone-strict/deployment-apps-v1.json
   ```

2. Declare them in `k8s/BUILD.bazel` and name them in `aspect_hints` of the library:

   ```starlark
   load("@rules_dx//kubernetes:defs.bzl", "kubernetes_library", "kubernetes_schemas")

   kubernetes_schemas(
       name = "kubernetes_schemas",
       kubernetes_version = "1.32.0",
       schemas = glob(["schemas/*.json"]),
       skip_kinds = ["Kustomization"],
       visibility = ["//visibility:public"],
   )

   kubernetes_library(
       name = "kubernetes",
       srcs = ["deployment.yaml"],
       aspect_hints = [":kubernetes_schemas"],
   )
   ```

3. Run `dx generate --apply`. It adds the schema files to a `json_library`. Add
   `tags = ["no-format", "no-lint", "no-typecheck"]` to that target, so dx does not check
   files you copied.

- A kind without a schema fails with `could not find schema for <kind>`. Add its file, or
  list the kind in `skip_kinds`.
- For a custom resource, list the schema of its definition in `crd_schemas`, with the API
  group: `crd_schemas = {"schemas/widget_v1.json": "example.com"}`. Name the file
  `<kind>_<version>.json` in lowercase.
- To check a chart against the same schemas, add
  `aspect_hints = ["//k8s:kubernetes_schemas"]` to its `helm_library`.
