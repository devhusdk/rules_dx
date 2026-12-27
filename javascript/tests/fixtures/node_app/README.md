# Node app example

A multi-package TypeScript and JavaScript app. It has a package registry CLI, a `registry` library that checks versions through `semver`, a generated `build_info` module and a packaged `packages.json` resource.

| Package       | Role                                                                               |
| ------------- | ---------------------------------------------------------------------------------- |
| `registry`    | Typed registry model, `semver` helpers, generated `build_info.ts`, `packages.json` |
| `cli`         | `registry` binary with `list`, `latest`, `next`, `satisfy`, `schema` and `where`   |
| `diagnostics` | Files with deliberate errors, and the checks that must reject them                 |

```sh
bazel build //javascript/tests/fixtures/node_app/...
bazel test //javascript/tests/fixtures/node_app/...
bazel run //javascript/tests/fixtures/node_app/cli:registry -- list
bazel run //javascript/tests/fixtures/node_app/cli:registry -- next core minor
bazel run //javascript/tests/fixtures/node_app/cli:registry -- satisfy net '^2.0.0'
bazel run //javascript/tests/fixtures/node_app/cli:registry -- --file path/to/packages.json list
```

Without `--file` or `REGISTRY_FILE`, `registry` reads the packaged `packages.json`, so the binary runs from any directory. Relative `--file` paths resolve against the directory you ran `bazel run` from. `latest` and `next` ignore prerelease versions.

Exit codes: `0` ok, `2` usage or invalid range, `3` unreadable or malformed registry file, `4` unknown package or no matching version. `exit_codes_test` runs the binary through each code. `registry where` prints the entry script, the data file and the `semver` directory the binary resolved.

Tests use both runners. `registry_test` and `cli_test` run Jest. `plain_test` runs `node:test`. Every TypeScript target also gets a typecheck test with `isolatedDeclarations`. `semver` and the test tools come from the locked `npm_node_app` hub. `cli` imports `registry` as the workspace package `@node-app/registry`, so the lock covers both `package.json` files. Refresh it with `dx update --apply dx_js_node_app`.

Sources use the repo Biome settings. `diagnostics_test` runs `tsc` and Biome on files with a syntax error, a type error, an inferred export under `isolatedDeclarations`, an import of a package that is not installed, a lint finding in `.ts` and `.js`, and bad formatting, and expects each to fail.

`bazel coverage //javascript/tests/fixtures/node_app/...` writes LCOV for both runners. The Jest tests cover `registry.ts`, `build_info.ts` and `cli.ts`, and `plain_test` covers `registry.ts` with `node:test`.
