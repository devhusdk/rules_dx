# TypeScript

Build, run and test TypeScript code with rules_dx.
The [TypeScript page](https://devhusdk.github.io/rules_dx/docs/languages/typescript.html) shows setup, every rule and the tools dx runs.

## Dependencies

Add the package to the root `package.json` and run `dx generate --apply`. An
import of it resolves to `//:node_modules/<package>`, and `paths` in the nearest
`tsconfig.json` resolve to local targets. dx writes `pnpm-lock.yaml` if it is
missing, which needs the pnpm version in `package.json`:

```json
"packageManager": "pnpm@10.18.0"
```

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

### A project that uses TypeScript 5

`dx init` sets up TypeScript 6 in `MODULE.bazel`, whatever version
`package.json` names. It keeps a version your `MODULE.bazel` already sets up for
`rules_ts`, which must be 5.7 or newer. These settings work in 5 and 6:

| Error                                    | Change in `tsconfig.json`                                                                  |
| ---------------------------------------- | ------------------------------------------------------------------------------------------ |
| `TS5101` for `baseUrl`                   | Remove `baseUrl` and start each `paths` entry with `./`, such as `"@/*": ["./src/*"]`.     |
| `TS5107` for `moduleResolution`          | Use `"module": "esnext"` with `"moduleResolution": "bundler"`, or `"nodenext"` for both.   |
| `TS5107` for `target`                    | Set `"target": "es2015"` or newer.                                                         |
| `TS2304` or `TS2593` for a global name   | Add the declaring packages to `types`, such as `["node", "vitest/globals"]`, and generate. |
| `TS2591` for a Node.js name or module    | `dx add --apply --group=dev npm:@types/node`, add `"node"` to `types`, and generate.       |
| `TS2882` for an import such as `./a.css` | Set `"noUncheckedSideEffectImports": false`.                                               |

"Generate" means `dx generate --apply`.

## Writing targets

`dx generate` handles most of this:

- Files in one folder that import each other share one `typescript_library`.
  Cycles across folders are reported.
- An imported JSON file gets a `javascript_library`.
- A `.ts` file gets no target if there is no `package.json` or `tsconfig.json`
  here or above, or its `package.json` lists a package no lock installs. dx tells
  you; add a root `tsconfig.json` or add the folder to your pnpm workspace.
- A type error in a test does not stop the test from running. Its type check
  fails separately, in `dx test` and `dx typecheck`.
- Declaration files (`.d.ts`) are not type-checked, so dependencies' types do not
  fail your build. Set `"skipLibCheck": false` in your tsconfig to check them.

`typescript_binary` runs the compiled `main`, or the source named after the target
or the only source. Don't set `entry_point`. To run a file a library in the same
package compiles, use `library` and `main`, and put compile settings on the
library:

```starlark
load("@rules_dx//typescript:defs.bzl", "typescript_binary", "typescript_library")

typescript_library(
    name = "serve",
    srcs = ["serve.ts"],
)

typescript_binary(
    name = "serve_bin",
    library = ":serve",
    main = "serve.ts",
)
```

### tsconfig

`tsconfig` defaults to `//:tsconfig`, which `dx generate` writes for a root
`tsconfig.json`. Yourself:

```starlark
load("@rules_dx//typescript:defs.bzl", "typescript_config")

typescript_config(
    name = "tsconfig",
    src = "tsconfig.json",
    visibility = ["//visibility:public"],
)
```

It also takes a file, a `typescript_config` target or a dictionary, which can have
`extends`. A `tsconfig.json` next to a target is used only when `tsconfig` says so
(`dx generate` sets it). dx compiles only the target's sources, whatever `include`
says.

```starlark
typescript_library(
    name = "geometry",
    srcs = ["geometry.ts"],
    extends = "//:tsconfig",
    transpiler = "tsc",
    tsconfig = {
        "compilerOptions": {
            "isolatedDeclarations": True,
            "strict": True,
        },
    },
)
```

The target's attributes decide the output, not the config: `noEmit`, `outDir`,
`sourceMap` and the like have no effect, so set `source_map`, `allow_js` or
`declaration` on the target. Every compiling rule writes `.d.ts` files. With
`"jsx": "preserve"`, a target with `.tsx` files needs `preserve_jsx = True`. A library
then keeps the JSX in `.jsx` files; a test or a binary compiles it, so Node can run it.
`import "./greet.ts"` becomes `./greet.js`.

`isolated_typecheck` is on by default and needs `isolatedDeclarations` in the
config; `dx generate` turns it off when that is missing. On Windows, a target with
it off can fail with `TS5033`.

If a type can't be named in a `.d.ts` (`TS4082`, `TS4023`, `TS2742`), the build
uses the source text as the declaration. Set `declaration = True` to get the error
instead.

`typescript_library` and `javascript_library` can depend on each other. With
`strict`, importing JavaScript gives `TS7016`: set `"allowJs": true`,
`"checkJs": true` or `"noImplicitAny": false`.

## Tests

Put each test next to the file it tests and name it `*.test.*`. `dx generate`
fails on a test with another name, such as `*_test.*` or `*.spec.*`, and prints
the `git mv` that renames it. Two projects keep `*.spec.ts`: see
[Angular](#angular) and [Vitest globals](#vitest-globals).

`typescript_test` runs `jest` by default, using `//:node_modules` and
`//:package_json` (set `node_modules` or `package_json` for another package).
Without `testMatch` or `testRegex`, Jest runs `*.test.*` files. `--test_filter` is a path regex. Coverage names the `.ts`
sources; another `transpiler` must write source maps for that.

If Jest fails with `Must use import to load ES Module`, either emit CommonJS with
`"module": "nodenext"` and no `"type": "module"`, or keep ES modules: set
`"type": "module"` and give the test `node_options = ["--experimental-vm-modules"]`.

Set `runner = "vitest"` for Vitest, with `config` as the label of the library that
holds its config. For coverage, add `@vitest/coverage-v8` in the same version as
`vitest` and run `dx generate --apply`. If a test says `Vitest cannot be imported
in a CommonJS module`, set `"type": "module"` in the root `package.json`. Set
`runner = "node"` and a `main` to run a file with Node.

For Vitest browser mode, add `@vitest/browser-playwright` and `playwright` 1.66.1
to `package.json` and name the engines on the test:

```starlark
browsers = ["chromium", "firefox", "webkit"]
```

Each engine is a headless browser that Bazel downloads. A test downloads only the
engines it names. `dx generate` writes `browsers` from the `browser.instances` in a
Vitest config that imports `@vitest/browser-playwright`, and uses `chromium` when
the config names none.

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
`@jest/globals`), else from the nearest `package.json`. It also adds snapshots,
imported assets and `tslib` (with `importHelpers`).

### Angular

A project made with `ng new` needs no edits for its tests. `dx generate` takes
`*.spec.ts` as a test when the project in `angular.json` tests with
`@angular/build:unit-test` and its runner is not `karma`. It writes
`angular = True` on the test, which:

- injects `describe`, `it` and `expect`
- compiles components with their `templateUrl` and `styleUrl` files
- sets up `TestBed`
- runs in `happy-dom` if installed, else `jsdom`

Only `.css` style files are applied. The test gets an empty style for `.scss`,
`.sass` and `.less` files.

### Vitest globals

To use `describe`, `it` and `expect` without imports, list `vitest/globals` in
`types` in the `tsconfig.json`, or in a config it references, such as
`tsconfig.spec.json`. `dx generate` then takes the `*.spec.ts` files that config
includes as tests and writes `globals = True` on them.

### Browser tests

`typescript_playwright_test` runs Playwright in a pinned headless Chromium that
Bazel downloads. Add `@playwright/test` 1.66.1 to the root `package.json`. To keep
another version (1.49 or newer), name your pnpm lock in `MODULE.bazel`, and Bazel
downloads the Chromium that version uses:

```starlark
playwright = use_extension("@rules_dx//typescript:extensions.bzl", "playwright")
playwright.from_lock(lock = "//:pnpm-lock.yaml")
```

The first build downloads that Chromium for every platform and writes its checksums
to `MODULE.bazel.lock`. Commit that file.

Only Chromium is there,
so remove the `firefox` and `webkit` projects that `npm init playwright` writes.
`dx generate` writes a library for `server.ts`, but not these targets:

```starlark
load("@rules_dx//typescript:defs.bzl", "typescript_binary", "typescript_playwright_test")

typescript_binary(
    name = "serve",
    library = ":server",
    main = "server.ts",
)

typescript_playwright_test(
    name = "app_e2e_test",
    srcs = ["app.test.ts"],
    app = ":serve",
    config = "playwright.config.ts",
)
```

`DX_PLAYWRIGHT_APP` is the `app` binary. Have it listen on port 0 and print its
URL, such as `listening on http://127.0.0.1:41234`:

```ts
export default defineConfig({
  use: {
    baseURL: process.env.DX_PLAYWRIGHT_URL,
    screenshot: "only-on-failure",
  },
  webServer: {
    command: process.env.DX_PLAYWRIGHT_APP ?? "",
    wait: { stdout: /listening on (?<dx_playwright_url>http:\/\/\S+)/ },
  },
});
```

Traces and screenshots of failures go to
`bazel-testlogs/<package>/<name>/test.outputs/playwright/`. It runs on Linux,
macOS arm64 and Windows (x64 browser on Windows arm64).

### Cypress

`dx check` formats, lints and type-checks Cypress specs. `dx test` does not run
them. Run them with `npx cypress run`.

## Protocol Buffers

`typescript_proto_library` generates modules and types for a `protobuf_library`
and the protos it imports. Add `@bufbuild/protobuf` to `package.json`:

```starlark
load("@rules_dx//protobuf:defs.bzl", "protobuf_library")
load("@rules_dx//typescript:defs.bzl", "typescript_binary")
load("@rules_dx//typescript:proto.bzl", "typescript_proto_library")

protobuf_library(
    name = "user_proto",
    srcs = ["user.proto"],
)

typescript_proto_library(
    name = "user_proto_ts",
    proto = ":user_proto",
    deps = ["//:node_modules/@bufbuild/protobuf"],
)

typescript_binary(
    name = "app",
    srcs = ["app.ts"],
    deps = [
        ":user_proto_ts",
        "//:node_modules/@bufbuild/protobuf",
    ],
)
```

```ts
import { create } from "@bufbuild/protobuf";
import { UserSchema } from "./user_pb.js";
```

`dx generate` writes the first two targets when the root `package.json` lists
`@bufbuild/protobuf`; without it, the import is `unresolved`.
With `strip_import_prefix` or `import_prefix`, the module is under
`_virtual_imports/<name>/`; for another Bazel module, under
`external/<canonical repo name>/`. `deps` needs `@bufbuild/protobuf` from a
`package.json` at or above each `.proto` (the root one for other modules).

Modules are ES modules. For CommonJS, put this in `.bazelrc`:

```text
common --@rules_dx//config:typescript_proto_import_style=legacy_commonjs
```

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

Turn a tool off in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "typescript", lint = ["-eslint"])
```

### Checks

`dx lint //hello:hello` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved (`<name>_bin.*` for
`typescript_fuzz_test`).

## Bench and fuzz

`typescript_bench` runs a tinybench `Bench` under
[`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md),
and `typescript_fuzz_test` a Jazzer.js target under
[`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md).
Add `tinybench` or `@jazzer.js/core` to the root `package.json`, or point
`node_modules` elsewhere.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
