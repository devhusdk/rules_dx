# Elixir

Build, run and test Elixir code with rules_dx.
The [Elixir page](https://devhusdk.github.io/rules_dx/docs/languages/elixir.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Hex packages from a lock

List packages in the `deps` of your `mix.exs`, then:

1. Run `dx generate --apply`. It writes `hex.lock.json` from `mix.lock`, creating
   or updating `mix.lock` with Mix when needed. With `mix.exs` at the workspace
   root it also adds the `@hex` hub (a Bazel repository with one target per
   locked package) to `MODULE.bazel`:

   ```starlark
   hex = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
   hex.lock(
       name = "hex",
       lock = "//:hex.lock.json",
   )
   use_repo(hex, "hex")
   ```

   In another directory, add these lines yourself first, with that label.

2. Depend on a package as `@hex//jason`.

To add one and refresh the lock:

```sh
dx add --apply hex:jason
```

Packages are built with whichever of their optional packages you locked.

### Packages from git

GitHub packages work like Hex ones:

```elixir
{:cowlib, github: "ninenines/cowlib", tag: "2.16.0"}
```

`subdir`, `submodules`, other git hosts, `:path` packages and private Hex
repositories fail with a message naming the package.

A file-only package, such as the icons of a new Phoenix app, has `app: false`
and `compile: false`. `sparse` names the one folder it holds:

```elixir
{:heroicons,
 github: "tailwindlabs/heroicons",
 tag: "v2.2.0",
 sparse: "optimized",
 app: false,
 compile: false,
 depth: 1}
```

`@hex//heroicons` is then a `filegroup` of those files.

### Your own BUILD file for a package

When a package needs more than dx writes, such as extra compiler options:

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

`third_party` needs a `BUILD.bazel` too, which may be empty. Name the target like
the package, and refer to other hub packages as `//<name>`. The version and
download still come from the lock. Annotations in your root module apply to every
hub.

### Packages with C code

`exqlite` builds with its C code out of the box. Other C code is not built: dx
warns about each such package when it locks, and calls into it fail at run time.
To build it, write
[your own BUILD file](#your-own-build-file-for-a-package) with an `erlang_nif`:

```starlark
load("@rules_dx//elixir:defs.bzl", "elixir_app")
load("@rules_dx//erlang:defs.bzl", "erlang_nif")

erlang_nif(
    name = "bcrypt_nif",
    srcs = glob(["c_src/*.c", "c_src/*.h"]),
    # Third-party code.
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

Name the `erlang_nif` like the library the package loads from `priv/`, copy the
`-D` options of its `Makefile` to `local_defines`, and use `-w` to silence C
warnings (errors by default).

### Adopt a Mix project

Run `dx generate --apply`, then `dx test`. Each directory with a `mix.exs` gets:

- one `elixir_app` from `lib/**/*.ex`, plus Erlang modules in `src/` and headers
  in `src/` and `include/`;
- one `elixir_test` from `test/**/*_test.exs` and `test/test_helper.exs`.

An umbrella root gets neither. Module references resolve to your own apps or to
the Hex package in the lock (`Plug.Cowboy` is `@hex//plug_cowboy`). Other `.ex`
and `.exs` files, such as `mix.exs` and `config/*.exs`, go to an
[`elixir_library` named `elixir_files`](https://devhusdk.github.io/rules_dx/docs/cli/commands/generate.html#files-that-are-only-checked)
for format and lint only.

Good to know:

- `app:`, `version:`, `mod:`, `env:` and `extra_applications:` in `mix.exs` fill
  the matching attributes when the rule has none.
- `deps:` go to the app even when no code names them, because Mix starts them.
  `:test` packages go to the test. `:dev` packages and `app: false` or
  `runtime: false` are left out.
- A test support folder in `elixirc_paths` becomes a test-only
  `<name>_test_support` app.
- Files the code reads while compiling, such as templates, go to `data`. So do
  other files under `test/`. Add a file with a computed name yourself. `priv/`
  needs nothing.
- A directory with a `rebar.config` or `src/<name>.app.src` keeps its Erlang
  sources for the Erlang rules.
- A custom `deps_path` or `build_path` needs `# gazelle:exclude <dir>`.

### Application settings

Hex packages take their `application/0` entries from their `mix.exs`. To let your
own code read `Mix.Project.config()` while compiling, set `mix_exs = "mix.exs"`
on its `elixir_app`.

### Calls to optional modules

A call to a module that is not a dependency warns, which fails the build. List
optional modules in `no_warn_undefined`. `dx generate` fills it from your
`mix.exs`:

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

`mix_config` holds `config/config.exs` and what it imports. It loads before the
app compiles and before tests start:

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

Tests use `test`, `-c opt` uses `prod` and other builds use `dev`. Set `mix_env`
to pick one for all of them. The configuration of an umbrella root or of Hex
packages is not read.

## Test Mix tasks

Tests can call Mix tasks. `Mix.env()` is `:test`. When a task reads your project
(such as `Mix.Project.get!/0`), add `mix.exs`, and anything it reads, to `data`:

```starlark
elixir_test(
    name = "shop_test",
    srcs = glob(["test/**/*.exs"]),
    data = ["mix.exs"],
    deps = [":shop"],
)
```

As in `mix test`, `compile`, `loadpaths` and `app.start` do nothing. Mix does not
read your `~/.mix` or `~/.hex`.

## Run a program

An `elixir_app` is a library, so `dx run` needs one of these.

### Start an application

`elixir_binary` starts an app with its dependencies and runs until it stops or
you press Ctrl+C twice, like `mix run --no-halt`. `dx generate` writes `server`
(or `<app>_server` if the name is taken) when `mix.exs` has `mod:`:

```starlark
load("@rules_dx//elixir:defs.bzl", "elixir_binary")

elixir_binary(
    name = "server",
    app = ":shop",
    env = {"PHX_SERVER": "true"},
    runtime_config = "config/runtime.exs",
)
```

```sh
dx run //:server
```

- A Phoenix app serves pages when `PHX_SERVER` is set, so dx sets it for you.
- The app needs `app_module`, the module that `mod:` names.
- `mix_config` and then `runtime_config` load at each start, in the environment
  the app was built with.
- It runs in the `BUILD.bazel` directory, so database files stay in your project.
- Arguments after `--` are in `System.argv()`. Use `env` or `env_inherit` for
  variables.
- There is no code reloader, and `assets/` is not built, so a new Phoenix app has
  no styles.

### Build an escript

`dx generate` writes one when `mix.exs` has `escript: [main_module: ...]`. It is
named `<app>_cli`:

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

## Quality

| Check     | Default tools                |
| --------- | ---------------------------- |
| Format    | `mix_format`                 |
| Lint      | `ast_grep`, `credo`, `typos` |
| Typecheck | `dialyzer`, `elixirc`        |

Turn one off in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "elixir", lint = ["-credo"])
```

Compiler warnings fail the build. Allow calls to a module that is missing at build
time with `no_warn_undefined`, such as `no_warn_undefined = ["Missing"]`. Elixir
can't turn off other warnings one by one. For Erlang sources, turn off one with
`erlc_opts`, such as `erlc_opts = ["+nowarn_unused_vars"]`.
`warnings_as_errors = False` lets a target build until you have fixed them.

### Formatting

```sh
dx format
dx format --apply
```

`--@rules_dx//config:tool_mix_format` takes your own `dx_quality_tool`.

### Linting

`dx lint` runs Credo. Findings are warnings named `credo/<Category.Check>`, and a
file it cannot parse is a `credo/syntax` error. To change the checks, put a
`.credo.exs` at the root ([configs you copy](../docs/cli/commands/config.md#configs-you-copy));
`requires` and `plugins` are not supported. `--@rules_dx//config:tool_credo`
takes your own tool.

### Type checking

`dx typecheck` reports compiler warnings (`elixirc`) and runs `dialyzer` on each
`elixir_app`, with findings named `dialyzer/<rule>`. Test sources and
`elixir_library` are not checked. Silence a finding with
`@dialyzer {:nowarn_function, name: arity}` and a comment above saying why.
`--@rules_dx//config:tool_dialyzer` takes your own tool.

### Run or turn off one check

`dx lint //app:shop` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Coverage

`dx coverage` writes LCOV for the apps in the test's `deps` that live in your
workspace. Tag a test `no-coverage` to skip it.

## Bench and fuzz

`elixir_bench` is an `elixir_test` that `dx bench` runs, with Benchee included:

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

Call `DxBench.run/2` once with a map of names to funs. It writes `dx-bench.json`,
in ns per job. Under `dx test` each job just runs once.

`elixir_fuzz_test` fuzzes a harness with [ExFuzz](https://github.com/Snehil-Shah/ex_fuzz)
under `dx fuzz` (Linux only):

```python
load("@rules_dx//elixir:defs.bzl", "elixir_fuzz_test")

elixir_fuzz_test(
    name = "parse_fuzz",
    srcs = ["parse_fuzz.exs"],
    deps = [":parser"],
)
```

`parse_fuzz.exs` calls `DxFuzz.fuzz(fn data -> ... end)`. The fuzzer learns from
the apps in `deps` that are in your repository. A raised error, exit or throw is
a crash.

## API docs

`dx docs` documents every `elixir_app`, leaving out `@moduledoc false` and
`@doc false`. It does not run on Windows execution platforms.

```sh
bazel build :geometry.docs
```

`docs_package` sets the package name (default: the app name).

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
On other platforms, Elixir targets are skipped.
