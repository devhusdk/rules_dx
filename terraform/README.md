# Terraform

This directory helps you check Terraform code with rules_dx.
The [Terraform page](https://devhusdk.github.io/rules_dx/docs/languages/terraform.html) shows setup, every rule and the tools dx runs.

## Checks

To run one check of one target, name both:

```sh
dx lint //infra:network
```

Use `dx format` to format it.

`dx typecheck` runs `terraform validate`. It needs the `providers` of the module, and the local modules it calls in `deps`.
`dx generate` writes both. It takes the providers from `terraform.lock.json`.
A module whose provider is not locked is not checked, and `dx typecheck` says so.

`dx lint` runs `tflint` with the `.tflint.hcl` or `.tflint.json` at the workspace root instead of the config rules_dx ships. To start from a copy of the shipped rules, run `dx config override tflint`. See [configs you copy](../docs/cli/commands/config.md#configs-you-copy).

dx does not run Terraform tests. Run them with `terraform test`. `dx typecheck` reads them:
`dx generate` adds the `*.tftest.hcl` and `*.tfmock.hcl` files of the module folder and of
its `tests/` folder to `srcs` of the `terraform_library`.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each `terraform_library` also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## License

Terraform is BUSL-1.1. That is not an open-source license and it restricts some uses. Read it before you enable terraform.
