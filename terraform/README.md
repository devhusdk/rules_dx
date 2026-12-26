# Terraform

This directory helps you build, test and check Terraform code with rules_dx.
The [Terraform page](https://devhusdk.github.io/rules_dx/docs/languages/terraform.html) shows setup, every rule and the tools dx runs.

## Checks

To run one check of one target, name both:

```sh
dx lint //infra:network
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each `terraform_library` also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## License

Terraform is BUSL-1.1. That is not an open-source license and it restricts some uses. Read it before you enable terraform.
