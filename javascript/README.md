# JavaScript

Build, run and test JavaScript code with rules_dx.
The [JavaScript page](https://devhusdk.github.io/rules_dx/docs/languages/javascript.html) shows setup, every rule and the tools dx runs.

## Dependencies

Add the package to the root `package.json` and run `dx generate --apply`. An
import of it resolves to `//:node_modules/<package>`. dx writes `pnpm-lock.yaml`
if it is missing. To choose the pnpm version, or when you use workspaces, name it
in `package.json`:

```json
"packageManager": "pnpm@10.18.0"
```

pnpm downloads a version that differs from the one dx ships, the first time it
runs on a machine. Leave `packageManager` out to skip that download.

Once `package.json` has a dependency and you have generated, `dx add` adds the next
one in one step:

```sh
dx add --apply npm:zod
```

### Packages that use a package they do not list

Each npm package gets only what its own `package.json` lists. If a test fails with
`Cannot find module '<package>'`, name the missing ones in `pnpm-workspace.yaml`
and run `dx update --apply npm`:

```yaml
packageExtensions:
  "@vue/test-utils":
    dependencies:
      "@vue/compiler-dom": "*"
      "@vue/server-renderer": "*"
```

### Writing targets

`javascript_binary` runs `main` with Node, or else the file named after the target
or its only source.

Put each test next to the file it tests and name it `*.test.*`. `dx generate`
fails on a test with another name, such as `*_test.*` or `*.spec.*`, and prints
the `git mv` that renames it.

`javascript_test` runs `jest` by default, using `//:node_modules` and
`//:package_json` (set `node_modules` or `package_json` for another package).
Without `testMatch` or `testRegex`, Jest runs `*.test.*` files. `--test_filter` is a path regex.

A Jest test gets the `jest.config.js`, `.mjs` or `.cjs` of its folder, or else of
the nearest folder above it, up to its `package.json`. `<rootDir>` is the folder
of the test, so name other files in the config with `require.resolve`. With
`shard_count`, each shard runs a part of the files.

Set `runner = "vitest"` for Vitest, with `config` as the label of the library that
holds its config. For coverage, add `@vitest/coverage-v8` in the same version as
`vitest` and run `dx generate --apply`. Set `runner = "node"` and a `main` to run
a file with Node.

For Vitest browser mode, add `@vitest/browser-playwright` and `playwright` 1.66.1
to `package.json` and name the engines on the test:

```starlark
browsers = ["chromium", "firefox", "webkit"]
```

Each engine is a headless browser that Bazel downloads. A test downloads only the
engines it names. `dx generate` writes `browsers` from the `browser.instances` in a
Vitest config that imports `@vitest/browser-playwright`, and uses `chromium` when
the config names none.

`@vitest/coverage-v8` works only in Chromium. To collect coverage in Firefox or
WebKit, add `@vitest/coverage-istanbul` in the same version as `vitest`, set
`test.coverage.provider` to `"istanbul"` in the Vitest config and run
`dx generate --apply`.

| Engine     | Linux x86_64, arm64 | Windows x86_64 | Windows arm64 | macOS arm64 |
| ---------- | ------------------- | -------------- | ------------- | ----------- |
| `chromium` | yes                 | yes            | x64 browser   | yes         |
| `firefox`  | yes                 | yes            | x64 browser   | no          |
| `webkit`   | yes                 | yes            | x64 browser   | no          |

To keep another Playwright version, name your pnpm lock in `MODULE.bazel`, and
list the engines other than Chromium in `browsers`. `dx generate --apply` adds
these lines when the lock has Playwright:

```starlark
playwright = use_extension("@rules_dx//typescript:extensions.bzl", "playwright")
playwright.from_lock(
    browsers = ["firefox", "webkit"],
    lock = "//:pnpm-lock.yaml",
)
```

`dx generate` picks the runner from the imports (`node:test`, `vitest`,
`@jest/globals`), else from the nearest `package.json`. It also adds snapshots and
imported assets such as CSS to `data`.

### Build a React or plain Vite app

`javascript_vite_build` runs `vite build` on the files you give it and puts the
site in a directory named after the target. Put it in the package that holds
`index.html`:

```starlark
load("@rules_dx//javascript:defs.bzl", "javascript_vite_build")

javascript_vite_build(
    name = "site",
    srcs = [
        "index.html",
        ":bundle_sources",
    ],
    config = "vite.config.ts",
    node_modules = "//:node_modules",
    package_json = "package.json",
    deps = [
        "//:node_modules/@vitejs/plugin-react",
        "//:node_modules/react",
        "//:node_modules/react-dom",
    ],
)
```

`srcs` holds the files Vite reads and `deps` the npm packages they import. Vite
compiles the sources itself. When `srcs` names `:bundle_sources`, `dx generate`
writes that target next to the build, listing the files of every folder below.
Run it again after you add, move or delete a folder:

```sh
dx generate --apply
```

Then build:

```sh
dx build //:site
```

### Native addons

Build a Node-API addon from C or C++ with `javascript_extension`. This is
`demo/BUILD.bazel`, next to `demo/hello.cc`:

```starlark
load("@rules_dx//javascript:defs.bzl", "javascript_extension")

javascript_extension(
    name = "hello",
    srcs = ["hello.cc"],
    types = ["hello.node.d.ts"],
    visibility = ["//visibility:public"],
)
```

`hello.cc` includes `<node_api.h>` and defines the module with `NAPI_MODULE` or
`NAPI_MODULE_INIT`:

```cpp
#include <node_api.h>

static napi_value Init(napi_env env, napi_value exports) {
  napi_value answer;
  napi_create_int32(env, 42, &answer);
  napi_set_named_property(env, exports, "answer", answer);
  return exports;
}

NAPI_MODULE(NODE_GYP_MODULE_NAME, Init)
```

Put `hello` in the `data` or `deps` of a target and load it by its relative path,
as in `require("./hello.node")`. ES modules and TypeScript use `createRequire`:

```ts
import { createRequire } from "node:module";

const load = createRequire(import.meta.url);
const hello = load("./hello.node") as typeof import("./hello.node");
```

`types` gives TypeScript the declarations, here `export declare const answer: number;`
in `hello.node.d.ts`.

`dx generate --apply` writes the `javascript_extension` for a C or C++ file that
defines an addon, with a `cc_library` for the other sources it includes, and adds
the dependency to the files that import it.

To link libraries yourself, pass `library` a `cc_shared_library` instead of `srcs`.
Its `cc_library` needs `alwayslink = True` and depends on
`@rules_dx//javascript:node_api`.

It builds with the hermetic (Bazel-fetched) C++ toolchain. Only the Node-API C
functions are provided, not the `node-addon-api` C++ wrapper (`napi.h`).

| Attribute     | Default         | Use                                   |
| ------------- | --------------- | ------------------------------------- |
| `srcs`        | none            | The C and C++ files of the addon.     |
| `deps`        | none            | The `cc_library` targets it links.    |
| `library`     | none            | A `cc_shared_library` to use instead. |
| `module_name` | the target name | The name of the `.node` file.         |
| `types`       | none            | The `.node.d.ts` file of the addon.   |

### Build and run a SvelteKit app

`svelte_build` builds a plain Vite app. For SvelteKit (with
`@sveltejs/adapter-node`), run Vite's own command. Create `server.js` next to
`vite.config.ts`:

```js
await import(new URL("./build/index.js", import.meta.url).href);
```

Then add this to the root `BUILD.bazel`:

```starlark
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
        "//src/lib:types_srcs",
        "//src/lib/assets:types_srcs",
        "//src/routes:types_srcs",
        "//static:types_srcs",
    ],
    args = ["build"],
    out_dirs = ["build"],
    patch_node_fs = False,
)

javascript_binary(
    name = "serve",
    srcs = ["server.js"],
    data = [
        ":app",
        ":node_modules",
    ],
    main = "server.js",
)
```

`srcs` needs the `types_srcs` target of every folder under `src` and `static` (the
`data` of the generated `framework_types` target lists them). Without
`patch_node_fs = False`, the build stops with `Could not find file
"src/routes/..." in Vite manifest`.

```sh
dx generate --apply
dx run //:serve   # http://localhost:3000
```

### Build and run a Next.js app

`javascript_next_app` runs `next build` with `bazel build` and `next start`
with `dx run`. For an app from `create-next-app`:

1. Run `dx generate --apply`. It also adds the targets that run `next typegen`
   in the build, so `dx check` knows route types such as `PageProps<"/blog/[slug]">`.
2. Add the app to the root `BUILD.bazel`:

   ```starlark
   load("@rules_dx//javascript:defs.bzl", "javascript_next_app")

   javascript_next_app(
       name = "site",
       srcs = [
           "tsconfig.json",
           ":bundle_sources",
       ],
       public = glob(["public/**"]),
       tags = ["requires-network"],
   )
   ```

3. Run `dx generate --apply` again. It writes `bundle_sources`, which lists the
   files of every folder below. Run it after you add, move or delete a folder.

```sh
dx run //:site              # http://localhost:3000
dx run //:site -- -p 4000
```

| Attribute      | Default          | Use                           |
| -------------- | ---------------- | ----------------------------- |
| `config`       | `next.config.ts` | The Next.js config file.      |
| `node_modules` | `:node_modules`  | The packages of the app.      |
| `package_json` | `package.json`   | The manifest of the app.      |
| `public`       | none             | The files served as they are. |

The app from `create-next-app` downloads Google Fonts while it builds, and Bazel
blocks the network in a build. `tags = ["requires-network"]` allows it. Leave it
out when your app uses `next/font/local` or no fonts.

The build uses webpack, not Turbopack.

### Build and run a Vue app

For a TypeScript project with router from `npm create vue@latest`:

1. Run `dx generate --apply`. With `@vue/test-utils`, also
   [list the missing packages](#packages-that-use-a-package-they-do-not-list).
2. Replace `tsconfig.json` with `{ "extends": "./tsconfig.app.json" }` and run
   `dx generate --apply` again.
3. Add the leftover files to `src/BUILD.bazel`:

   ```starlark
   load("@rules_dx//javascript:defs.bzl", "javascript_types_sources")

   javascript_types_sources(
       name = "entry",
       data = ["main.ts"] + glob(["assets/**"]),
       visibility = ["//visibility:public"],
   )
   ```

4. Add the app to the root `BUILD.bazel`, listing every library `main.ts` imports:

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

5. Run `dx build //:site` and `dx run //:preview`.

### Build and run a Nuxt app

`vue_nuxt_app` runs `nuxt build` with `bazel build` and starts the Nitro server
with `dx run`. For an app from `npm create nuxt@latest`:

1. Run `dx generate --apply`.
2. Add the app to the root `BUILD.bazel`:

   ```starlark
   load("@rules_dx//vue:defs.bzl", "vue_nuxt_app")

   vue_nuxt_app(
       name = "site",
       srcs = [
           "tsconfig.json",
           ":bundle_sources",
       ],
       public = glob(["public/**"]),
   )
   ```

3. Run `dx generate --apply` again. It writes `bundle_sources`, which lists the
   files of every folder below. Run it after you add, move or delete a folder.

```sh
dx run //:site              # http://localhost:3000
PORT=4000 dx run //:site
```

| Attribute      | Default          | Use                           |
| -------------- | ---------------- | ----------------------------- |
| `config`       | `nuxt.config.ts` | The Nuxt config file.         |
| `node_modules` | `:node_modules`  | The packages of the app.      |
| `package_json` | `package.json`   | The manifest of the app.      |
| `public`       | none             | The files served as they are. |

A module that downloads files while it builds, such as `@nuxt/fonts`, needs
`tags = ["requires-network"]`.

## Deno

Put a `deno.json` or `deno.jsonc` in a folder that has no nearer `package.json`.
The sources below it run with Deno, not Node.

1. Write `deno.lock` with your own Deno, for example `deno install`.
2. Generate, test and check:

   ```sh
   dx generate --apply
   dx test //:all
   dx check
   ```

`dx init` and `dx generate --apply` declare each folder's `deno.lock` in
`MODULE.bazel`. The hub downloads the `jsr:`, `npm:` and `https:` modules by the
checksums in the lock. For a lock at the root, they write:

```starlark
deno = use_extension("@rules_dx//javascript:extensions.bzl", "deno")
deno.lock(
    name = "deno",
    lock = "//:deno.lock",
)
use_repo(deno, "deno")
```

`dx generate` writes a `deno_library` for the sources of each folder and a
`deno_test` for each `*_test.*` and `*.test.*` file. `deno_config` holds
`deno.json` and `deno.lock`, and the others get the import map from it.

The build runs `deno check` on every `deno_library` and `deno_test`, so a type
error fails it. Tests can't download modules. They get no Deno permissions, so
add the flags a test needs, such as `args = ["--allow-read"]`, to its
`deno_test`. `--test_filter` and `bazel coverage` work.

`npm:` packages come from `registry.npmjs.org`, or from the `tarball` URL the
lock holds. Private registries that need a login are not supported. npm
lifecycle scripts do not run.

## Quality

| Check     | Tools                                  |
| --------- | -------------------------------------- |
| Format    | `biome`                                |
| Lint      | `ast_grep`, `biome`, `eslint`, `typos` |
| Typecheck | `tsc`                                  |

`biome` reads `biome.json` and `eslint` reads `eslint.config.mjs`, both at the
root. `ast_grep` reports
[comments that turn off a check](https://github.com/devhusdk/rules_dx/blob/main/docs/ast-grep.md).

```sh
dx format --apply
dx lint
dx typecheck
```

`tsc` type-checks files starting with `// @ts-check`, or all of them if a
`tsconfig.json` in `srcs` sets `"checkJs": true`. Turn a tool off in
`MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "javascript", lint = ["-eslint"])
```

### Checks

`dx lint //hello:hello` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved (`<name>_bin.*` for
`javascript_fuzz_test`).

## Bench and fuzz

`javascript_bench` runs a tinybench `Bench` under
[`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md),
and `javascript_fuzz_test` a Jazzer.js target under
[`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md).
Add `tinybench` or `@jazzer.js/core` to the root `package.json`, or point
`node_modules` elsewhere.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
