# JavaScript

This directory helps you build, run and test JavaScript code with rules_dx.
The [JavaScript page](https://devhusdk.github.io/rules_dx/docs/languages/javascript.html) shows setup, every rule and the tools dx runs.

## Dependencies

Add the package to the root `package.json`, then run `dx generate --apply`.
dx writes `pnpm-lock.yaml` if it is missing. For that first lock,
`package.json` must name the pnpm version:

```json
"packageManager": "pnpm@10.18.0"
```

An import of a package listed in
the root `package.json` resolves to `//:node_modules/<package>`.

To add another package and refresh the lock:

```sh
dx add --apply npm:zod
```

### Packages that use a package they do not list

A build gives each npm package only the packages it lists in its own
`package.json`. Some packages use another one without listing it. That works in
an installed `node_modules`, but a test then fails with
`Cannot find module '<package>'`. Name the missing packages in
`pnpm-workspace.yaml`, for example for `@vue/test-utils`:

```yaml
packageExtensions:
  "@vue/test-utils":
    dependencies:
      "@vue/compiler-dom": "*"
      "@vue/server-renderer": "*"
```

Then refresh the lock:

```sh
dx update --apply npm
```

### Writing targets

`javascript_binary` runs `main` with Node. Without `main`, it runs the file
named after the target, such as `<name>.js`, or its only source.

`javascript_test` runs `jest` by default, with the packages of
`//:node_modules` and the manifest `//:package_json`. Set `node_modules` or
`package_json` to use those of another package. On Windows, Jest coverage uses
the v8 provider.

A Jest test gets the `jest.config.js`, `.mjs` or `.cjs` of its folder, or else
of the nearest folder above it, up to its `package.json`. `<rootDir>` is the
folder of the test, so name other files in the config with `require.resolve`.

Without `testMatch` or `testRegex` in its `config`, Jest runs the files in
`srcs` named `*.test.*`, `*.spec.*` or `*_test.*`, and those in `__tests__`.
With `--test_filter`, Jest runs the files whose path matches that regular
expression, and ignores `testMatch` and `testRegex`. With `shard_count`, each
shard runs a part of the files, and a shard without files passes.

Set `runner = "vitest"` to run the test with Vitest. `config` is then the label
of the library that holds the Vitest or Vite configuration file. For coverage,
add `@vitest/coverage-v8` to `package.json` in the same version as `vitest`, and run
`dx generate --apply` to add it to `data`.
Vitest runs the files in `srcs` with a test name, such as `greet.test.js`, and
the other files in `srcs` that call `test`, `it`, `describe` or `suite`.
`dx generate` adds the snapshot file of the test to `data`, such as
`__snapshots__/greet.test.js.snap`. It also adds the files that are not modules
and that a source imports, such as CSS and SVG files, to the `data` of its target.

Set `runner = "node"` and a `main` to run the file with Node.

`dx generate` picks the runner. A file that imports `node:test`, `vitest` or
`@jest/globals` gets that one. Any other test file gets the runner that the
nearest `package.json` lists. When it lists both Jest and Vitest, the nearest
`jest.config` or `vitest.config` file decides, and without one the test runs
with Jest.

### Build and run a SvelteKit app

`svelte_build` builds a plain Vite app. For a SvelteKit app, run Vite's own
command. These steps are for an app that uses `@sveltejs/adapter-node`.

1. Create `server.js` next to `vite.config.ts`:

   ```js
   import "./build/index.js";
   ```

2. Add this to the `BUILD.bazel` file in the same folder:

   ```starlark
   # gazelle:dx_ignore_import javascript build/index
   load("@npm//:vite/package_json.bzl", vite = "bin")
   load("@rules_dx//javascript:defs.bzl", "javascript_binary")

   vite.vite(
       name = "app",
       srcs = [
           "package.json",
           "tsconfig.json",
           "vite.config.ts",
           ":node_modules",
           "//src:types_srcs",
           "//src/routes:types_srcs",
           "//static:types_srcs",
       ],
       args = ["build"],
       out_dirs = ["build"],
       patch_node_fs = False,
   )

   javascript_binary(
       name = "server",
       srcs = ["server.js"],
       data = [
           ":app",
           ":node_modules",
       ],
       main = "server.js",
   )
   ```

3. In `srcs`, list the `types_srcs` target of every folder under `src` and
   `static`. The `data` of the `framework_types` target, which `dx generate`
   writes in the same file, has the full list. When you add a folder, add it to
   `srcs` too.

4. Start the server, then open `http://localhost:3000`:

   ```sh
   dx generate --apply
   dx run //:server
   ```

`patch_node_fs = False` lets SvelteKit and Vite see the same path for each source
file. Without it the build stops with
`Could not find file "src/routes/..." in Vite manifest`.

### Build and run a Vue app

These steps are for a project that `npm create vue@latest` made with TypeScript
and the router.

1. In `package.json`, set `"packageManager": "pnpm@10.18.0"`. Then run
   `dx generate --apply`. It writes `pnpm-lock.yaml` and `pnpm-workspace.yaml`.
   If the project tests with `@vue/test-utils`, now follow
   [Packages that use a package they do not list](#packages-that-use-a-package-they-do-not-list).

2. Replace `tsconfig.json`, so your targets get the options of the app:

   ```json
   {
     "extends": "./tsconfig.app.json"
   }
   ```

3. Run `dx generate --apply` again.

4. Add the files that `dx generate` puts in no library to `src/BUILD.bazel`:

   ```starlark
   load("@rules_dx//javascript:defs.bzl", "javascript_types_sources")

   javascript_types_sources(
       name = "entry",
       data = ["main.ts"] + glob(["assets/**"]),
       visibility = ["//visibility:public"],
   )
   ```

5. Add the app to the root `BUILD.bazel`. In `srcs`, list every library that
   `main.ts` imports:

   ```starlark
   load("@npm//:vite/package_json.bzl", vite = "bin")
   load("@rules_dx//vue:defs.bzl", "vue_build")

   vue_build(
       name = "site",
       srcs = [
           "index.html",
           "tsconfig.app.json",
           "tsconfig.json",
           "//src:App",
           "//src:entry",
           "//src/router:index",
       ],
       config = "vite.config.ts",
       node_modules = ":node_modules",
       package_json = "package.json",
       public = glob(["public/**"]),
       deps = [":node_modules"],
   )

   vite.vite_binary(
       name = "preview",
       args = [
           "preview",
           "--outDir=site",
       ],
       chdir = package_name(),
       data = [
           "package.json",
           "vite.config.ts",
           ":node_modules",
           ":site",
       ],
   )
   ```

6. Build the app into `bazel-bin/site` and serve it. Vite prints the address:

   ```sh
   dx build //:site
   dx run //:preview
   ```

## Quality

| Check     | Tools                                  |
| --------- | -------------------------------------- |
| Format    | `biome`                                |
| Lint      | `ast_grep`, `biome`, `eslint`, `typos` |
| Typecheck | `tsc`                                  |

`biome` reads `biome.json` at the workspace root, and `eslint` reads
`eslint.config.mjs` there. `ast_grep` reports comments that turn off a check,
see [Block lint suppressions](https://github.com/devhusdk/rules_dx/blob/main/docs/ast-grep.md).

```sh
dx format --apply
dx lint
dx typecheck
```

`tsc` checks the types of a file that starts with `// @ts-check`. To check
every file, set `"checkJs": true` in a `tsconfig.json` and add it to `srcs`. In
other files `tsc` reports only syntax errors.

To turn a tool off, remove it in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "javascript", lint = ["-eslint"])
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

`javascript_bench` runs a tinybench `Bench` for `dx bench`. `dx test` runs each
benchmark once and measures nothing.
`javascript_fuzz_test` runs a Jazzer.js target for `dx fuzz`. List `tinybench`
or `@jazzer.js/core` in the root `package.json`, or set `node_modules` to the
packages of another one. See
[`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md)
and [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md).

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
