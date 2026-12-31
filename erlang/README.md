# Erlang

Build, run and test Erlang code with rules_dx.
The [Erlang page](https://devhusdk.github.io/rules_dx/docs/languages/erlang.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Locked Hex packages

List packages in a `mix.exs`, even if your code is all Erlang. dx brings mix:

```elixir
defmodule Kv.MixProject do
  use Mix.Project

  def project do
    [
      app: :kv,
      version: "1.0.0",
      deps: deps()
    ]
  end

  defp deps do
    [
      {:cowboy, "2.12.0"},
      {:meck, "0.9.2", only: :test}
    ]
  end
end
```

1. Run `dx generate --apply`. It writes `mix.lock` and `hex.lock.json`. With
   `mix.exs` at the workspace root it also adds the `@hex` hub (a Bazel
   repository with one target per locked package) to `MODULE.bazel`:

   ```starlark
   hex = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
   hex.lock(
       name = "hex",
       lock = "//:hex.lock.json",
   )
   use_repo(hex, "hex")
   ```

   In another directory, add these lines yourself first, with that label.

2. Depend on a package as `@hex//cowboy`. Its own dependencies come with it.
3. To build a package with your own BUILD file, add
   `hex.annotation(package = "cowboy", build_file = "//third_party:cowboy.BUILD.bazel")`
   and name its target like the package.

The lock is also used by `dx security`, `dx license` and `dx update`. To add a
package:

```sh
dx add --apply hex:jsx
```

### Import a rebar3 project

`dx init --apply` moves the packages of every `rebar.config` into a root
`mix.exs`, and `rebar.lock` versions into `mix.lock`.

- Profile packages get `only:` that profile.
- When files disagree on a version, the newest wins and dx tells you. With
  several `rebar.lock` files, mix picks new versions.
- GitHub packages move. dx names what it can't move: other git hosts,
  `git_subdir`, rebar3 plugins and settings such as `relx`.
- To move a package from another git host to Hex, first check that the Hex one is
  the same code (anyone can publish that name), then add it to `mix.exs`. If dx
  wrote no `mix.exs`, write `{ranch, "1.8.0"}` in `rebar.config` and run
  `dx init --apply` again.
- Where rebar3 lets your version win, mix stops with an error. Add
  `override: true` in `mix.exs`.
- Keep `rebar.config` if it has `erl_opts` or `escript_` settings. `erlang.mk`
  projects are not imported; write the `mix.exs` yourself.

## Generate

`dx generate` writes an `erlang_app` for each directory with a `src/*.app.src`,
a `rebar.config`, or a `Makefile` that includes `erlang.mk`.

- It lists `src/**/*.erl` and `.hrl` in `srcs` and `include/**/*.hrl` in `hdrs`,
  and reads `vsn`, `description` and `mod` from the `.app.src`, or else from
  the `PROJECT` variables of an `erlang.mk` `Makefile`.
- Remote calls, behaviours, imports, parse transforms and `-include_lib` resolve
  to your other apps or to packages in `hex.lock.json`. OTP apps go to
  `extra_apps`.
- For another application, add
  `# gazelle:resolve erlang app:kv //third_party/kv`, or
  `# gazelle:dx_ignore_import erlang app:kv` to leave it out.
- `c_src` becomes one `erlang_nif`, wired through `nifs`.
- `escript_` settings in `rebar.config` add an `erlang_escript_archive` (see
  [Program](#program)).

It also writes one `erlang_test` from `test/*_tests.erl` and their headers, and
adds any extra applications they use to the test's `deps`. It keeps labels you
added. If you delete a header or its `-include_lib` line, remove the labels it
needed yourself. Mark an entry `# keep` when dx cannot see its use, such as an
`-include` with a macro in the path. Write other test rules by hand.

## Program

### Start an application

`erlang_binary` starts an app with its dependencies and runs until it stops or
you press Ctrl+C twice. `dx generate` writes `server` (or `<app>_server`) when
the `.app.src` has `mod` and there are no escript settings:

```starlark
load("@rules_dx//erlang:defs.bzl", "erlang_binary")

erlang_binary(
    name = "server",
    app = ":kv",
    sys_config = "config/sys.config",
)
```

```sh
dx run //:server
```

- The app needs `mod` in the `.app.src`, or `app_module` on the `erlang_app`.
- `dx generate` sets `sys_config` from `rebar.config` when the file is in the
  app's package. In an umbrella project, set it yourself.
- It runs in the `BUILD.bazel` directory. Arguments after `--` are in
  `init:get_plain_arguments()`. Use `env` or `env_inherit` for variables.

### Build an escript

```starlark
load("@rules_dx//erlang:defs.bzl", "erlang_app", "erlang_escript_archive")

erlang_app(
    name = "kvctl_app",
    app_name = "kvctl",
    app_version = "1.0.0",
)

erlang_escript_archive(
    name = "kvctl",
    app = ":kvctl_app",
)
```

```sh
dx run //:kvctl
```

`srcs` compile into the archive with warnings as errors, so a small program
needs no `erlang_app`. It runs `main/1` of the module named like the target. To run another one, set
`headers = ["shebang", "{emu_args, \"-escript main <module>\"}"]`.

`dx generate` writes this rule from `rebar.config`: `escript_main_app` picks the
app, `escript_name` the target name and `escript_emu_args` the `emu_args`.
An app with a NIF gets no escript, and `escript_incl_apps` is not needed because
all `deps` are included.

## Test

```python
load("@rules_dx//erlang:defs.bzl", "erlang_app", "erlang_ct_test", "erlang_test")

erlang_app(
    name = "kv",
    app_version = "1.0.0",
)

erlang_test(
    name = "kv_test",
    srcs = ["test/kv_tests.erl"],
    app = ":kv",
)

erlang_ct_test(
    name = "kv_SUITE",
    srcs = ["test/kv_SUITE.erl"],
    app = ":kv",
)
```

`erlang_test` runs EUnit, and `erlang_ct_test` runs one Common Test suite, with
`app` compiled with `TEST` defined. Extra applications go in `deps`. A target
with no tests, a suite with no cases, or a test that stops the runtime fails.

## Move from rules_erlang

[Rule names](https://devhusdk.github.io/rules_dx/docs/supported-surface.html#rule-names)
lists the dx rule for each rules_erlang rule. These attributes have no
same-named one:

| Upstream rule     | Attribute         | Use instead                                               |
| ----------------- | ----------------- | --------------------------------------------------------- |
| `escript_archive` | `flat`            | `beam` (top of the archive) or `app` (under `<app>/ebin`) |
| `escript_archive` | `drop_hrl`        | Leave `hdrs` empty                                        |
| `escript_archive` | `out`             | The target name                                           |
| `ct_suite`        | `ez_deps`         | The app's `erlang_app` or `@hex` target in `deps`         |
| `ct_suite`        | `additional_beam` | `srcs`, or an `erlang_app` in `deps`                      |
| `eunit`           | `ez_deps`         | The app's `erlang_app` or `@hex` target in `deps`         |

## Quality

| Check     | Default tools                |
| --------- | ---------------------------- |
| Format    | `erlfmt`                     |
| Lint      | `ast_grep`, `elvis`, `typos` |
| Typecheck | `dialyzer`, `erlc`           |

Turn one off in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "erlang", lint = ["-elvis"])
```

`dx typecheck` checks each `erlang_app`. Put a module in one to have it checked.
Compiler warnings fail the build. Turn off one on a target with `erlc_opts`, such
as `erlc_opts = ["+nowarn_missing_spec"]`. Set `warnings_as_errors = False` to
only print them.

Leave out debug info with `erlc_opts = ["+{debug_info,false}"]`. `dialyzer` needs
it, so tag the target `no-typecheck` too.

### Run or turn off one check

`dx lint //app:kv` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Bench and fuzz

`erlang_bench` is an `erlang_ct_test` that `dx bench` runs, with erlperf
included:

```python
load("@rules_dx//erlang:defs.bzl", "erlang_bench")

erlang_bench(
    name = "sum_bench_SUITE",
    srcs = ["test/sum_bench_SUITE.erl"],
    app = ":sum",
)
```

Call `dx_bench:run/1,2` with a map of names to funs (erlperf run options as the
second argument). It writes `dx-bench.json`, in ops/s. Under `dx test` each fun
just runs once.

`erlang_fuzz_test` fuzzes with ExFuzz under `dx fuzz` (Linux only):

```python
load("@rules_dx//erlang:defs.bzl", "erlang_fuzz_test")

erlang_fuzz_test(
    name = "parse_fuzz",
    srcs = ["parse_fuzz.erl"],
    deps = [":parser"],
)
```

The module in `parse_fuzz.erl` exports `fuzz_one_input/1`. It uses the Elixir
toolchain.

## API docs

`dx docs` runs `edoc` on every `erlang_app`, for exported functions. It does not
run on Windows execution platforms.

```sh
bazel build :geometry.docs
```

`docs_package` sets the package name (default: the app name).

## Toolchain

### Runtime

| Platform | OTP build                             | Host needs                     |
| -------- | ------------------------------------- | ------------------------------ |
| Linux    | `builds.hex.pm`, Ubuntu 22.04         | glibc 2.35 or newer            |
| macOS    | `erlef/otp_builds`, OpenSSL linked in | nothing extra                  |
| Windows  | upstream `otp_win64` zip              | the MSVC runtime (`vc_redist`) |

Licenses of the bundled Linux libraries are in `dx_closure/licenses` in the OTP
tree. No platform ships `wx`.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
On Windows arm64 the x64 OTP runs under emulation and NIFs are built for x64. On
platforms not listed, Erlang and Elixir targets are skipped.
