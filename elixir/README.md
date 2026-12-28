# Elixir

This directory helps you build, run and test Elixir code with rules_dx.
The [Elixir page](https://devhusdk.github.io/rules_dx/docs/languages/elixir.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Hex packages from a lock

This is the usual way to get Hex packages. List them in the `deps` of a
`mix.exs`. Then:

1. Run `dx generate --apply`. It writes `hex.lock.json` from `mix.lock`, and
   makes the `mix.lock` when there is none. When `mix.lock` no longer meets
   `mix.exs`, or holds a package that nothing needs, it runs Mix to lock the
   packages again. When `mix.exs` is at the workspace root, it also adds this to
   `MODULE.bazel`:

   ```starlark
   hex = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
   hex.lock(
       name = "hex",
       lock = "//:hex.lock.json",
   )
   use_repo(hex, "hex")
   ```

   `@hex` is a hub: one Bazel repository that holds a target for every
   locked package.
   In another directory, add it yourself before you run the command, with the
   label of that directory.

2. Depend on a package as `@hex//jason`.

To add another package and refresh the lock:

```sh
dx add --apply hex:jason
```

The hub holds one `elixir_app` per locked package. A package is also built with
its optional packages that you locked: with `plug` in your `mix.exs`, `swoosh`
has its `Plug` modules.

### Packages from git

A package from GitHub works like one from Hex:

```elixir
{:cowlib, github: "ninenines/cowlib", tag: "2.16.0"}
```

The lock pins its commit and a checksum. A package that follows a branch keeps
the commit in `mix.lock`. `subdir`, `submodules`, other git hosts, `:path`
packages and private Hex repositories fail with a message that names the
package.

A package with `app: false` and `compile: false` holds only files, such as the
icons of a new Phoenix app:

```elixir
{:heroicons,
 github: "tailwindlabs/heroicons",
 tag: "v2.2.0",
 sparse: "optimized",
 app: false,
 compile: false,
 depth: 1}
```

`@hex//heroicons` is then a `filegroup` of these files, and `sparse` names the
one folder it holds. The files keep their path: `optimized/24/solid/star.svg`.
`sparse` on a package with code fails.

### Your own BUILD file for a package

When a package needs more than the target dx writes for it, such as extra
compiler options, write the BUILD file yourself and name it in `MODULE.bazel`:

```starlark
hex.annotation(
    build_file = "//third_party:jason.BUILD.bazel",
    package = "jason",
)
```

```starlark
load("@rules_dx//elixir:defs.bzl", "elixir_app")

elixir_app(
    name = "jason",
    app_version = "1.4.4",
    visibility = ["//visibility:public"],
    warnings_as_errors = False,
)
```

- The version and the download still come from `hex.lock.json`.
- The folder `third_party` needs a `BUILD.bazel` too. It may be empty.
- Name the target like the package, so that `@hex//jason` finds it.
- Another package of the hub is `//<name>`, for example `//decimal`.
- The annotations of the root module apply to every hub. Those of a dependency
  apply only to the hubs it declares.
- An annotation for a package that no lock holds is an error.

### Packages with C code

`exqlite`, the SQLite driver, builds with its C code and needs nothing from
you. dx doesn't build the C code of any other package. The package still
builds, but calls into that code fail when the program runs. When dx writes
`hex.lock.json`, it prints a warning that names each such package.

To build the C code, write
[your own BUILD file](#your-own-build-file-for-a-package) with an `erlang_nif`:

```starlark
load("@rules_dx//elixir:defs.bzl", "elixir_app")
load("@rules_dx//erlang:defs.bzl", "erlang_nif")

erlang_nif(
    name = "bcrypt_nif",
    srcs = glob(["c_src/*.c", "c_src/*.h"]),
    copts = ["-w"],
)

elixir_app(
    name = "bcrypt_elixir",
    app_version = "3.3.2",
    mix_exs = "mix.exs",
    nifs = [":bcrypt_nif"],
    visibility = ["//visibility:public"],
    warnings_as_errors = False,
    deps = ["//comeonin"],
)
```

- Name the `erlang_nif` like the library that the package loads from `priv/`.
- `-w` turns off the C warnings, which are errors by default.
- Copy the `-D` options of its `Makefile` to `local_defines`.

### Adopt a Mix project

Run `dx generate --apply`, then `dx test`.

Each directory with a `mix.exs` gets:

- one `elixir_app` from `lib/**/*.ex`, and from the Erlang modules in `src/`
  and the headers in `src/` and `include/`;
- one `elixir_test` from `test/**/*_test.exs` and `test/test_helper.exs`.

An umbrella root gets neither. A module used in code resolves to the
`elixir_app` that defines it, or to the Hex package that lists it in
`hex.lock.json`: `Plug.Cowboy` gives `@hex//plug_cowboy`. Modules that
ship with Elixir need no dependency.

The other Elixir files, such as `mix.exs`, `.formatter.exs` and `config/*.exs`,
go in an `elixir_library` named `elixir_files`, also in an umbrella root. It
compiles nothing: it lists the files for `dx format` and `dx lint`. See
[Files that are only checked](https://devhusdk.github.io/rules_dx/docs/cli/commands/generate.html#files-that-are-only-checked).

What `dx generate` reads and skips:

- From `mix.exs` it reads `app:`, `version:`, `mod:`, `env:` and
  `extra_applications:`. They fill `app_version`, `app_module`, `app_env` and
  `extra_apps` when the rule has none, and `app_name` when the application is
  not named like the rule.
- The packages in `deps:` of `mix.exs` go in the `deps` of the `elixir_app`,
  also when no code names them, because Mix starts them with your application.
  Packages only for `:test` go in the `elixir_test`. It leaves out packages
  only for `:dev`, and those with `app: false` or `runtime: false`.
- It also reads the [optional modules](#calls-to-optional-modules) and the
  [escript](#run-a-program) from `mix.exs`.
- When the directory has `config/config.exs`, it lists the `.exs` files of
  `config/` in `mix_config`. See [Mix configuration](#mix-configuration).
- When `elixirc_paths` in `mix.exs` names a folder below `test/`, such as
  `test/support`, its `.ex` files get a test-only `elixir_app` named
  `<name>_test_support`. The test depends on it.
- A directory that also has a `rebar.config` or a `src/<name>.app.src` keeps its
  Erlang sources for the Erlang rules.
- It lists in `data` the files the code reads while it compiles, such as
  templates: every other file below `lib/`, and each file of the project that
  a string in the code names. Add a file with a computed name yourself.
  Files in `priv/` need no entry.
- It lists in `data` of the `elixir_test` every other file below `test/`, such
  as fixtures. It leaves out hidden files and files Git ignores.
- `elixir_test` runs in a copy of the directory. It holds the sources of the
  application and `_build/test/lib/<app>`, where Mix puts them.
- The code compiles in the project directory, as with Mix, so a path such as
  `lib/page.html.eex` works.
- An existing `elixir_app` of the same application keeps its name and other
  attributes. It must have a `name`.
- A call to an Erlang module, such as `:jsx.encode`, resolves like a call to an
  Elixir one. It does not read the calls inside `.erl` files.
- In a directory without a `mix.exs` it leaves your `elixir_app` and
  `elixir_test` as you wrote them.
- `deps/` and `_build/` next to a `mix.exs` get no Elixir rules, and no rules
  of any language when Git ignores them, so a checkout after `mix deps.get`
  generates cleanly. It does not read a custom
  `deps_path` or `build_path`. Add `# gazelle:exclude <dir>` for it.

### Application settings

A Hex package takes its `application/0` entries, such as `mod:`, from its
`mix.exs`, so it starts as it does under Mix. Its code can also read
`Mix.Project.config()` while it compiles. To do the same for your own
target, set `mix_exs = "mix.exs"` on its `elixir_app`.

### Calls to optional modules

A call to a module that is not a dependency is a warning, so the build fails.
List the modules that are optional in `no_warn_undefined`. `dx generate` fills
it from `elixirc_options: [no_warn_undefined: ...]` and
`xref: [exclude: ...]` in your `mix.exs`.

```starlark
elixir_app(
    name = "shop",
    srcs = glob(["lib/**/*.ex"]),
    no_warn_undefined = [
        ":ssl",
        "Plug.Cowboy",
    ],
)
```

### Mix configuration

`mix_config` on an `elixir_app` holds `config/config.exs` and the files it
imports. The build loads them before it compiles the app, and `elixir_test`
loads them before it starts the app.

- Tests use the `test` environment.
- `-c opt` builds use `prod`.
- Other builds use `dev`.

```starlark
elixir_app(
    name = "shop",
    srcs = glob(["lib/**/*.ex"]),
    mix_config = glob(
        ["config/*.exs"],
        exclude = ["config/runtime.exs"],
    ),
)
```

Set `mix_env` to `dev`, `prod` or `test` to use one environment for builds and
tests. `dx generate` leaves out `config/runtime.exs`, and it does not read the
configuration of an umbrella root or of Hex packages.

## Test Mix tasks

`elixir_test` starts Mix before your test files load, so a test can call a Mix
task. `Mix.env()` is `:test`, unless `mix_env` on an app in `deps` names another
environment.

When the task reads your project, for example with `Mix.Project.get!/0`, add
`mix.exs` to `data`. It must be in the same package as the test:

```starlark
elixir_test(
    name = "shop_test",
    srcs = glob(["test/**/*.exs"]),
    data = ["mix.exs"],
    deps = [":shop"],
)
```

- Also add the files that `mix.exs` reads, such as a `VERSION` file.
- The test uses the apps in `deps`. When a task runs `compile`, `loadpaths` or
  `app.start` with `Mix.Task.run`, nothing happens, as in `mix test`. There is
  no `_build` or `deps` directory.
- Mix does not read your `~/.mix` or `~/.hex`.

## Run a program

An `elixir_app` is a library, so `dx run` can't start it. Add one of these rules
for it.

### Start an application

`elixir_binary` starts an app with all its dependencies and runs until the app
stops or you press Ctrl+C twice, like `mix run --no-halt`. `dx generate` writes
one named `server` when `mix.exs` has `mod:` in `application/0`:

```starlark
load("@rules_dx//elixir:defs.bzl", "elixir_binary")

elixir_binary(
    name = "server",
    app = ":shop",
    env = {"PHX_SERVER": "true"},
    runtime_config = "config/runtime.exs",
)
```

Start it with `dx run //:server`. A Phoenix app serves pages when `PHX_SERVER`
is set, so `dx generate` sets it for an app with a `Phoenix.Endpoint`.

- `runtime_config` is there when the app has a `config/runtime.exs`.
- If the package already uses the name `server`, the target is `<app>_server`.
- If you wrote an `elixir_binary` for the app under another name, `dx generate`
  adds none.
- The app needs `app_module`, the module that `mod:` in `mix.exs` names.
- It reads the `mix_config` of the app and of its dependencies at each start,
  then `runtime_config`. The environment is the one the app was built with.
- `dx run` starts it in the directory of its `BUILD.bazel` and reads the
  configuration from your project, so a database file named there stays in
  your project.
- Arguments after `--` are in `System.argv()`.
- Set variables with `env`, or pass on your own with `env_inherit`.
- Restart it after a code change. Phoenix's code reloader does not run.
- It does not build the files in `assets/`, so a new Phoenix app shows its pages
  without styles.

### Build an escript

An escript is one file that calls `main/1` of `main_module`. `dx generate` writes one when
`mix.exs` has `escript: [main_module: ...]`:

```starlark
load("@rules_dx//elixir:defs.bzl", "elixir_escript_archive")

elixir_escript_archive(
    name = "tally_cli",
    app = ":tally",
    main_module = "Tally.CLI",
)
```

```sh
dx run //:tally_cli -- one two one
```

The name is the name of the `elixir_app` and `_cli`. When `BUILD.bazel` has an
`elixir_escript_archive` with another name, `dx generate` keeps it and adds
none. Without the `escript:` option, write the rule yourself.

## Quality

`dx check` runs these tools on Elixir:

| Check     | Default tools                |
| --------- | ---------------------------- |
| Format    | `mix_format`                 |
| Lint      | `ast_grep`, `credo`, `typos` |
| Typecheck | `dialyzer`, `elixirc`        |

To turn one off, remove it in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "elixir", lint = ["-credo"])
```

Compiler warnings in an `elixir_app` fail the build. Set
`warnings_as_errors = False` on the `elixir_app` to allow them.

### Formatting

`dx format` checks Elixir sources with `mix format` from the pinned Elixir.

```sh
dx format
dx format --apply
```

To use another `mix format` binary, wrap it in a `dx_quality_tool` and pass that to
`--@rules_dx//config:tool_mix_format`.

### Linting

`dx lint` runs Credo on the pinned Elixir.

- Each finding is a warning named `credo/<Category.Check>`.
- A file Credo cannot parse is an error named `credo/syntax`.
- rules_dx ships its own list of checks. To change them, put a `.credo.exs` in the
  workspace root. See
  [configs you copy](../docs/cli/commands/config.md#configs-you-copy). `requires`
  and `plugins` are not supported.
- The compiler still checks types and warnings.

To use another Credo binary, wrap it in a `dx_quality_tool` and pass that to
`--@rules_dx//config:tool_credo`.

### Type checking

`dx typecheck` reports the warnings of the Elixir compiler as `elixirc`. It also
runs the pinned OTP dialyzer on the compiled `.beam` files of each `elixir_app`.
Dialyzer checks code against its `@spec` contracts, which the compiler does not.

- Bazel builds the Elixir PLT from the pinned `elixir` and `logger`
  applications.
- Each dialyzer finding is a warning named `dialyzer/<rule>`.
- The sources of an `elixir_test` are not checked. dx prints a note that names
  them.
- `dx typecheck` checks nothing in an `elixir_library`, because it compiles nothing.
- Silence one with `@dialyzer {:nowarn_function, name: arity}`, and write why in
  a comment on the line above.

To use another dialyzer, wrap it in a `dx_quality_tool` and pass that to
`--@rules_dx//config:tool_dialyzer`. Erlang uses the same flag.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:shop
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Elixir target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Coverage

Under `dx coverage`, `elixir_test` writes LCOV. The apps in the test's
`deps` that live in your workspace are cover-compiled, and their line hits
are written when the VM exits. Apps from other repositories are not counted.
Tag a test `no-coverage` to skip it.

## Bench and fuzz

`elixir_bench` is an `elixir_test` that `dx bench` runs. rules_dx brings
Benchee 1.5.1.

```python
load("@rules_dx//elixir:defs.bzl", "elixir_bench")

elixir_bench(
    name = "sum_bench",
    srcs = [
        "sum_bench.exs",
        "test_helper.exs",
    ],
)
```

In the test, call `DxBench.run/2` once with a map of names to funs. It runs
Benchee without formatters and writes `dx-bench.json`, one row per job in
ns. The target is tagged `dx-bench`. Under `dx test`, each job runs once and
nothing is written.

There is no `elixir_fuzz_test`: the BEAM has no coverage-guided fuzzer.

## API docs

`dx docs` documents every `elixir_app`. It reads each module's docs
with `Code.fetch_docs/1` on the pinned Elixir.

- Modules marked `@moduledoc false` and functions marked `@doc false` are
  left out.
- It does not run on Windows execution platforms.

Build the API reference of one library:

```sh
bazel build :geometry.docs
```

Set this option on the `elixir_app` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  app name.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. On other
platforms, Elixir targets are skipped.
