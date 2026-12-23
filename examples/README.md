# Examples

These examples show you how to set up CI with rules_dx, and what one app for many platforms looks like.

To start a repository, run [`dx init`](../docs/cli/commands/init.md).

## Copy into your repository

- [consumer-ci](https://github.com/devhusdk/rules_dx/tree/main/examples/consumer-ci): a GitHub Actions caller for the consumer workflow.
- [docs-ci](docs-ci/): a GitHub Actions caller for the docs workflow.
- [gitlab-ci](gitlab-ci/): the GitLab CI setup that `dx init --ci gitlab` writes, with its inputs and remote cache.

## Read and run in a rules_dx checkout

- [shared-rust](https://github.com/devhusdk/rules_dx/tree/main/examples/shared-rust): one Rust task board built for the command line, the browser, WASI, Android and Apple.

  Its `BUILD.bazel` works only inside rules_dx. In your repository, load the rules with `@rules_dx` in front, such as `@rules_dx//rust:defs.bzl`, and leave out what it loads from `//core` and `//tools`.

```sh
dx test //examples/...
```
