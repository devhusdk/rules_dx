# TypeScript

This directory helps you build, run and test TypeScript code with rules_dx.
The [TypeScript page](https://devhusdk.github.io/rules_dx/docs/languages/typescript.html) shows setup, every rule and the tools dx runs.

## Dependencies

Add the package to the root `package.json`, then run `dx generate --apply`.
dx writes `pnpm-lock.yaml` if it is missing. For that first lock,
`package.json` must name the pnpm version:

```json
"packageManager": "pnpm@10.18.0"
```

An import of a package listed in
the root `package.json` resolves to `//:node_modules/<package>`. Imports that
match `paths` in the nearest `tsconfig.json` resolve to local targets.

To add another package and refresh the lock:

```sh
dx add --apply npm:zod
```

### Type errors in tests

A type error in a test file does not stop `dx test` from running the test.
The type check of that test fails on its own, in `dx test` and `dx typecheck`.

### Files that import each other

Files in one folder that import each other, directly or through other files,
share one `typescript_library`. It takes the name of the first file.
`dx generate` only reports a cycle that crosses folders.

### JSON files

When a file imports a JSON file by a relative path, `dx generate` writes a
`javascript_library` for the JSON file in its folder and adds it to the `deps`
of the importer:

```starlark
load("@rules_dx//javascript:defs.bzl", "javascript_library")

javascript_library(
    name = "prices_json",
    srcs = ["prices.json"],
    visibility = ["//visibility:public"],
)
```

It writes none for a `package.json`, or for a file that another target lists.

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

### A project that uses TypeScript 5

dx compiles with TypeScript 6, also when `package.json` names an older version.
Some defaults and options changed. These settings work in both versions:

| Error                                    | Change in `tsconfig.json`                                                                                           |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `TS5101` for `baseUrl`                   | Remove `baseUrl`, and start each path in `paths` with `./`, such as `"@/*": ["./src/*"]`.                           |
| `TS5107` for `moduleResolution`          | Set `"module": "esnext"` and `"moduleResolution": "bundler"`, or set both to `"nodenext"`.                          |
| `TS5107` for `target`                    | Set `"target": "es2015"` or newer.                                                                                  |
| `TS2304` or `TS2593` for a global name   | List the packages that declare it in `types`, such as `["node", "vitest/globals"]`. Then run `dx generate --apply`. |
| `TS2591` for a Node.js name or module    | Run `dx add --apply --group=dev npm:@types/node` and add `"node"` to `types`. Then run `dx generate --apply`.       |
| `TS2882` for an import such as `./a.css` | Set `"noUncheckedSideEffectImports": false`.                                                                        |

### Writing targets

`typescript_binary` compiles `srcs` and runs the compiled `main`, which must be
a `.ts`, `.mts` or `.cts` file in `srcs`. Without `main`, it runs the source
named after the target, such as `<name>.ts`, or its only source. The binary
also takes `deps`, `data`, `args`, `env`, `tsconfig`, `extends`, `transpiler`
and `declaration`. Do not set `entry_point`: it comes from `main`, and setting
it fails.

To run a file that a `typescript_library` in the same package already compiles,
set `library` and `main` instead of `srcs`. `dx generate` writes this for a
program that other code can import:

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

Set `deps`, `tsconfig` and the other compile settings on the library.

A `.ts` file with no `package.json` or `tsconfig.json` here or above gets no
target, and `dx generate` names it in a notice. Add a `tsconfig.json` at the
workspace root to build it.

A `.ts` file also gets no target, only a notice, when the `package.json` of its
folder lists a package that no lock installs. Add the folder to your pnpm
workspace, then run `dx generate --apply`.

`tsconfig` is `//:tsconfig` unless you set it. `dx generate` writes that target
when the workspace root has a `tsconfig.json`. To write it yourself, for example
for a file with another name, add this to the root `BUILD.bazel`:

```starlark
load("@rules_dx//typescript:defs.bzl", "typescript_config")

typescript_config(
    name = "tsconfig",
    src = "tsconfig.json",
    visibility = ["//visibility:public"],
)
```

`dx check` formats and lints `src`, so it needs no `json_library`.

`types` replaces `compilerOptions.types` of `src` for every target that uses the
config. `dx generate` writes it for an Astro project, and removes other entries
unless you mark them with `# keep`.

For another config, set `tsconfig` to a `tsconfig.json` file, a
`typescript_config` target or a dictionary with the content of a
`tsconfig.json`. A `tsconfig.json` next to the target is not used on its own;
`dx generate` sets `tsconfig` for it. dx compiles only the sources
of the target, also when the file has an `include`. A dictionary can add
`extends`, a file or `typescript_config` it inherits from. `extends` without
`tsconfig` uses that config as it is:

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

`isolated_typecheck` is on by default, which needs `isolatedDeclarations` in
the `tsconfig.json` or in one it extends. Set `isolated_typecheck = False` to
do without it; `dx generate` does so when the config does not set
`isolatedDeclarations`. On Windows, a target with `False` can fail with
`TS5033` when it imports a file of another target. Every rule that compiles also writes `.d.ts` files, unless you set `declaration = False`.

Some exports have a type that a `.d.ts` file cannot name, for example one that
its module does not export. `tsc` reports `TS4082`, `TS4023` or `TS2742` for
them. The build then uses the source text as the `.d.ts` file, so the targets
that import it still check against the real types. To get the error instead, set
`"declaration": true` in the `tsconfig.json` or `declaration = True` on the
target.

The attributes of the target decide what it writes, not the `tsconfig.json`.
So a config made for a bundler, such as the one of Astro or Vite, works
unchanged: `noEmit`, `composite`, `sourceMap`, `outDir` and similar
options in it have no effect. Set `source_map = True`, `allow_js = True` and so
on for the target instead. An import such as `./greet.ts` becomes `./greet.js`
in the output. When the config sets `"jsx": "preserve"`, a library with `.tsx`
files needs `preserve_jsx = True`, and then writes `.jsx` files.

A `typescript_library` can list a `javascript_library` in `deps`, and the other
way round. When `strict` is on, `tsc` reports `TS7016` for the import of a
JavaScript file. To allow the import, set one of these in the `tsconfig.json`:

- `"allowJs": true` or `"checkJs": true` gives the import the types in the
  JavaScript source. This has no effect on a target that sets `declaration`.
- `"noImplicitAny": false` gives the import the type `any`.

`typescript_test` runs `jest` by default, with the packages of
`//:node_modules` and the manifest `//:package_json`. Set `node_modules` or
`package_json` to use those of another package. On Windows, Jest coverage uses
the v8 provider. Coverage reports name the `.ts` sources, not the compiled
`.js` files; a `transpiler` other than `tsc` must write source maps for that.

Without `testMatch` or `testRegex` in its `config`, Jest runs the files in
`srcs` named `*.test.*`, `*.spec.*` or `*_test.*`, and those in `__tests__`.
With `--test_filter`, Jest runs the files whose path matches that regular
expression, and ignores `testMatch` and `testRegex`. With `shard_count`, each
shard runs a part of the files, and a shard without files passes.

Set `runner = "vitest"` to run the test with Vitest. `config` is then the label
of the library that holds the Vitest or Vite configuration file. For coverage,
add `@vitest/coverage-v8` to `package.json` in the same version as `vitest`, and run
`dx generate --apply` to add it to `deps`.
Vitest runs the files in `srcs` with a test name, such as `greet.test.ts`, and
the other files in `srcs` that call `test`, `it`, `describe` or `suite`.
If a test fails with `Vitest cannot be imported in a CommonJS module`, set
`"type": "module"` in the root `package.json` and run `dx generate --apply`.
`dx generate` adds the snapshot file of the test to `data`, such as
`__snapshots__/greet.test.ts.snap`. It also adds the files that are not modules
and that a source imports, such as CSS and SVG files, to the `data` of its target.
With `importHelpers` in `tsconfig.json`, it adds `tslib` to `deps` when
`package.json` lists it.

Set `runner = "node"` and a `main` to run the file with Node.

`dx generate` picks the runner. A file that imports `node:test`, `vitest` or
`@jest/globals` gets that one. Any other test file gets the runner that the
nearest `package.json` lists. When it lists both Jest and Vitest, the nearest
`jest.config` or `vitest.config` file decides, and without one the test runs
with Jest.

### Protocol Buffers

`typescript_proto_library` generates a module with type declarations for each
`.proto` file of a `protobuf_library`, and for the protos it imports. The
`protobuf_library` can be in any package, or in another Bazel module. Add
`@bufbuild/protobuf` to `package.json`, then:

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

`dx generate` writes the first two targets for you when `MODULE.bazel` has this
line. Without it, `dx generate` fails on the import of a generated module with
`unresolved import`:

```starlark
bazel_dep(name = "aspect_rules_ts")
```

Import the module from the directory of the `.proto` file:

```ts
import { create } from "@bufbuild/protobuf";
import { UserSchema } from "./user_pb.js";
```

- With `strip_import_prefix` or `import_prefix`, the module is in
  `_virtual_imports/<protobuf_library name>/`, under its new import path.
- For a proto of another Bazel module, the module is in
  `external/<canonical repo name>/` at the workspace root.
- `deps` needs `@bufbuild/protobuf` from a `package.json` in the package of
  each `.proto` file or above it. For a proto of another Bazel module, that is
  the root `package.json`. A link anywhere else fails at analysis, the step
  where Bazel reads BUILD files before it runs anything.

The modules are ES modules. If your packages are CommonJS, make every
generated module CommonJS in your `.bazelrc`:

```text
common --@rules_dx//config:typescript_proto_import_style=legacy_commonjs
```

One build generates one style. It cannot mix the two.

## Quality

### Format, lint and typecheck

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

To turn a tool off, remove it in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "typescript", lint = ["-eslint"])
```

### Checks

To run one check of one target, name both:

```sh
dx lint //hello:hello
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each TypeScript target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. For `typescript_fuzz_test`, they start with `<name>_bin`
instead of `<name>`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

### Browser tests

`typescript_playwright_test` runs Playwright tests in a pinned headless
Chromium. Bazel downloads the browser and the Linux libraries it loads, so
you install nothing. Add `@playwright/test` 1.66.0 to the root
`package.json`. With another version, the test fails and names the version to
install.

```python
load("@rules_dx//typescript:defs.bzl", "typescript_playwright_test")

typescript_playwright_test(
    name = "app_e2e_test",
    srcs = ["app.spec.ts"],
    app = ":server",
    config = "playwright.config.ts",
)
```

The test sets `DX_PLAYWRIGHT_APP` to the `app` binary. Have the app listen on
port 0 and print its URL, such as `listening on http://127.0.0.1:41234`. The
config starts the app, waits for that line and uses the URL:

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

`dx test` reads the JUnit `test.xml`. Traces and screenshots of failed tests
go to `playwright/` in the undeclared outputs. `dx test --output=json` lists
the outputs zip as `outputs_path` on each failed `test_outcome`.

The test runs on Linux x86_64, Linux arm64, macOS arm64, Windows x86_64 and
Windows arm64. Other platforms skip it. On Windows arm64 the browser is the x64
build, which Windows runs emulated.

## Bench and fuzz

`typescript_bench` runs a tinybench `Bench` for `dx bench`. `dx test` runs each
benchmark once and measures nothing.
`typescript_fuzz_test` runs a Jazzer.js target for `dx fuzz`. List
`tinybench` or `@jazzer.js/core` in the root `package.json`, or set
`node_modules` to the packages of another one. See [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md)
and [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md).

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
