# JavaScript

This directory helps you build, run and test JavaScript code with rules_dx.
The [JavaScript page](https://devhusdk.github.io/rules_dx/docs/languages/javascript.html) shows setup, every rule and the tools dx runs.

## Dependencies

Add the package to the root `package.json`, then run `dx generate --apply`.
dx writes `pnpm-lock.yaml` if it is missing. An import of a package listed in
the root `package.json` resolves to `//:node_modules/<package>`.

### Writing targets

`javascript_binary` runs `main` with Node. Without `main`, it runs the file
named after the target, such as `<name>.js`, or its only source.

`javascript_test` runs `jest` by default, with the packages of
`//:node_modules` and the manifest `//:package_json`. Set `node_modules` or
`package_json` to use those of another package. On Windows, Jest coverage uses
the v8 provider.

Set `runner = "vitest"` to run the test with Vitest. `config` is then the label
of the library that holds the Vitest or Vite configuration file. For coverage,
add `@vitest/coverage-v8` to `package.json` and to `data`.

Set `runner = "node"` and a `main` to run the file with Node.

`dx generate` picks the runner. A file that imports `node:test`, `vitest` or
`@jest/globals` gets that one. Any other test file gets the runner that the
nearest `package.json` lists. When it lists both Jest and Vitest, the nearest
`jest.config` or `vitest.config` file decides, and without one the test runs
with Jest.

## Quality

`biome` formats and lints JavaScript. It reads `biome.json` at the workspace
root. JavaScript has no typecheck tool by default.

```sh
dx format --apply
dx lint
```

To lint with `eslint` too, add it in `MODULE.bazel`. dx binds an
`eslint.config.mjs` at the workspace root:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "javascript", lint = ["+eslint"])
```

### Checks

To run one check of one target, name both:

```sh
dx lint //hello:hello
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each JavaScript target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. For `javascript_fuzz_test`, they start with `<name>_bin`
instead of `<name>`. Svelte, Vue, Astro and MDX libraries and tests declare them too.
These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Bench and fuzz

`javascript_bench` runs a tinybench `Bench` for `dx bench`.
`javascript_fuzz_test` runs a Jazzer.js target for `dx fuzz`. List `tinybench`
or `@jazzer.js/core` in the root `package.json`, or set `node_modules` to the
packages of another one. See
[`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md)
and [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md).

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
