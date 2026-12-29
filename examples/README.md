# Examples

These examples show you how to set up CI with rules_dx, and one app built for
many platforms. To start a repository of your own, run
[`dx init`](../docs/cli/commands/init.md).

## Copy into your repository

- [consumer-ci](https://github.com/devhusdk/rules_dx/tree/main/examples/consumer-ci): a GitHub Actions caller for the consumer workflow.
- [docs-ci](docs-ci/): a GitHub Actions caller for the docs workflow.
- [gitlab-ci](gitlab-ci/): the GitLab CI setup that `dx init --ci gitlab` writes, with its inputs and remote cache.

## Read and run in a rules_dx checkout

- [shared-rust](https://github.com/devhusdk/rules_dx/tree/main/examples/shared-rust): one Rust task board built for the command line, the browser, WASI, Android and Apple.

  Its `BUILD.bazel` works only inside rules_dx. To use it in your repository, copy the folder and change it:

  1. In `BUILD.bazel` and `adler2.BUILD.bazel`, load the rules from `@rules_dx`, such as `@rules_dx//rust:defs.bzl`. Write `//rust:wasm_bindgen` as `@rules_dx//rust:wasm_bindgen`.
  2. Remove the loads from `//core` and `//tools` and the targets that use them. Also remove the tests that use targets from `//cli`, `//deploy`, `//rust` or `//tools`, and delete the `tests/` folder, which holds their files. Otherwise `dx generate` writes targets for them again.
  3. Replace `":web_wasm32"` with `"@platforms//cpu:wasm32"`, then run `dx generate --apply` to add the `platforms` module.
  4. Declare the `adler2` crate in `MODULE.bazel`. Change `shared-rust` to the folder you copied to:

     ```starlark
     http_archive = use_repo_rule("@bazel_tools//tools/build_defs/repo:http.bzl", "http_archive")

     http_archive(
         name = "shared_tasks_adler2",
         build_file = "//shared-rust:adler2.BUILD.bazel",
         sha256 = "320119579fcad9c21884f5c4861d16174d0e06250625266f50fe6898340abefa",
         strip_prefix = "adler2-2.0.1",
         type = "tar.gz",
         urls = ["https://static.crates.io/crates/adler2/adler2-2.0.1.crate"],
     )
     ```

  `tasks_apk` needs the [Android setup](https://github.com/devhusdk/rules_dx/blob/main/android/README.md). Remove it if you don't build for Android.

```sh
dx test //examples/...
```
