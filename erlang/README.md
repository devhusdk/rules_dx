# Erlang

This directory helps you build, run and test Erlang code with rules_dx.
The [Erlang page](https://devhusdk.github.io/rules_dx/docs/languages/erlang.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Locked Hex packages

List the packages in the `deps` of a `mix.exs`, also when your code is all
Erlang. dx runs the pinned mix, so you install nothing:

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

1. Run `dx generate --apply`. It writes `mix.lock` and `hex.lock.json`. When
   `mix.exs` is at the workspace root, it also adds this to `MODULE.bazel`:

   ```starlark
   hex = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
   hex.lock(
       name = "hex",
       lock = "//:hex.lock.json",
   )
   use_repo(hex, "hex")
   ```

   `@hex` is a hub: one Bazel repository that holds a target for every
   locked package. In another directory, add it yourself before you run the
   command, with the label of that directory.

2. Depend on a package as `@hex//<name>`, for example `@hex//cowboy`. The
   packages that it needs come with it.
3. To build a package with your own BUILD file, add
   `hex.annotation(package = "cowboy", build_file = "//third_party:cowboy.BUILD.bazel")`.
   Name its target like the package.

The lock is also a `hex` dependency set for `dx security`, `dx license` and
`dx update`.

To add another package and refresh the lock:

```sh
dx add --apply hex:jsx
```

### Import a rebar3 project

`dx init --apply` moves the packages of every `rebar.config` into one
`mix.exs` at the root, and the versions of a `rebar.lock` into `mix.lock`.

- The packages of a profile get `only:` with the name of that profile.
- When two files ask for different versions of one package, the newest wins.
  dx names the others.
- Versions stay as they are locked when there is one `rebar.lock`. With more
  than one, mix picks new versions.
- Packages from GitHub move with their tag, branch or commit.
- dx names what it can't move: packages from other git hosts, `git_subdir`,
  rebar3 plugins, and settings such as `relx`.
- A package from another git host never moves to Hex by itself. Anyone can publish a package
  with that name on Hex, so check that the one there is the same code. Then add
  it to `mix.exs`, for example `{:ranch, "1.8.0"}`. When dx wrote no `mix.exs`,
  write `{ranch, "1.8.0"}` in `rebar.config` and run `dx init --apply` again.
- rebar3 lets the version you list win over what another package asks for. mix
  stops with an error that names both. Add `override: true` to the package in
  `mix.exs` to keep your version.
- Keep `rebar.config` when it has `erl_opts` or `escript_` settings:
  `dx generate` reads them.
- A project that lists its packages in an `erlang.mk` Makefile is not imported.
  Write the `mix.exs` yourself.

## Generate

`dx generate` writes an `erlang_app` for each directory that holds a
`src/*.app.src` or a `rebar.config`.

- `srcs` lists `src/**/*.erl` and `src/**/*.hrl`, and `hdrs` lists
  `include/**/*.hrl`. The build compiles exactly those files, with the same
  erlc options as an `erlang_app` that lists no sources.
- The rule is named after the application in the `.app.src`. When an
  `erlang_nif` has that name, the rule is `<app>_app` with `app_name = "<app>"`.
- `vsn`, `description` and `mod` come from the `.app.src`.
  The build writes `ebin/<app>.app` from the `.app.src`, keeps all of its
  keys and fills in `modules` and `applications`.
- Remote calls, `-behaviour`, `-import` and `-parse_transform` resolve to
  other `erlang_app` rules, then to the package that lists the module in
  `hex.lock.json`: `cow_http` gives `@hex//cowlib`.
- `-include_lib("kv/include/kv.hrl")` adds the `erlang_app` of `kv`, or the
  `kv` package in `hex.lock.json`, to `deps`. For any other application, add a
  line such as `# gazelle:resolve erlang app:kv //third_party/kv`. Without one,
  generation fails. To leave an application out of `deps`, add
  `# gazelle:dx_ignore_import erlang app:kv`.
  A path to a header of the package itself, such as
  `-include_lib("include/kv.hrl")`, adds nothing.
- Code that an `-ifdef` or `-ifndef` turns off adds nothing. A macro is on when
  the file or a header of the package defines it, or when `erl_opts` in
  `rebar.config` or `erlc_opts` of the `erlang_app` do. Both branches count
  when `dx generate` cannot tell: for `-if` and `-elif`, after an include of a
  header from another application, for a macro that only a rebar3 profile or
  platform defines, and next to a `rebar.config.script`.
- `TEST` is on in test files. A module that `src` calls only under `TEST` goes
  to `deps` when a target or package provides it, and is no error otherwise.
- OTP applications other than kernel and stdlib go to `extra_apps`.
- An application with `escript_main_app` or `escript_name` in `rebar.config`
  also gets an `erlang_escript_archive`, named after `escript_name`. When the
  application has the same name, the `erlang_app` is `<app>_app` with
  `app_name = "<app>"`. See [Program](#program).
- Sources under `c_src` become one `erlang_nif` in the same package, wired
  through `nifs`.

`dx generate` writes one `erlang_test` from `test/*_tests.erl` and the headers
under `test/` that they include, directly or through another header. When one
of these files has an `-include_lib` of an application that `app` does not
include, that application goes to the `deps` of the test, with the same rules.
Labels that you add to `deps` stay. A header that nothing includes any more
leaves `srcs`, and the applications that only it included leave `deps`, unless a
test calls one of their modules. They all stay when a test calls a module that
`dx generate` cannot find, or that more than one target defines. They also stay
when you delete the header file, or remove only its `-include_lib` line: remove
those labels from `deps` yourself. Mark an entry with `# keep` when
`dx generate` cannot see its use, such as an `-include` with a macro in its
path. Write other test rules by hand.

## Program

### Start an application

`erlang_binary` starts an app, such as a Cowboy server, with all its
dependencies. It runs until the app stops or you press Ctrl+C twice.
`dx generate` writes one named `server` when the `.app.src` has `mod` and
`rebar.config` has no escript settings for the app:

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

- The app needs a module that starts it: `mod` in the `.app.src`, or
  `app_module` on the `erlang_app`.
- `sys_config` is the file that `{shell, [{config, ...}]}` in `rebar.config`
  names. `dx generate` sets it when that file is in the same package as the
  app. In an umbrella project, where `rebar.config` is in a parent folder, set
  it yourself.
- If the package already uses the name `server`, the target is `<app>_server`.
- If you wrote an `erlang_binary` for the app under another name, `dx generate`
  adds none.
- `dx run` starts the app in the directory of its `BUILD.bazel`.
- Arguments after `--` are in `init:get_plain_arguments()`.
- Set variables with `env`, or pass on your own with `env_inherit`.
- Restart it after a code change.

### Build an escript

To build a command-line program, wrap the application in an escript:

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

- It runs `main/1` of the module that is named like the target.
- To run another module, set
  `headers = ["shebang", "{emu_args, \"-escript main <module>\"}"]`.
- `dx run src/<module>.erl` starts the escript that packs the application of
  that file.

`dx generate` writes this rule from `rebar.config`:

| Setting            | What it gives                                                                    |
| ------------------ | -------------------------------------------------------------------------------- |
| `escript_main_app` | The application to pack. The escript runs `main/1` of the module with that name. |
| `escript_name`     | The name of the target.                                                          |
| `escript_emu_args` | The `emu_args` in `headers`.                                                     |

- When a target that you wrote already has the name, the escript is named
  `<name>_escript`.
- An application with a NIF gets no escript, because an escript cannot load
  native code.
- `escript_incl_apps` is not read, because the escript always holds the
  application and all of its `deps`.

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

- `erlang_test` runs EUnit on the modules of `app` and of `srcs`.
- `erlang_ct_test` runs one Common Test suite. `srcs` holds one
  `<name>_SUITE.erl` and the modules it uses.
- Tests run against `app` compiled with `TEST` defined. `app` names an
  `erlang_app` itself, not an `alias` or an `elixir_app`.
- Applications the tests use, but `app` does not, go in `deps`.
- A target without a test function fails. So does a test or suite that stops the
  runtime, and a suite that lists no test case, raises in `all/0` or names an
  unknown group.
  A skipped suite or a group filter that matches nothing does not.

## Move from rules_erlang

[Rule names](https://devhusdk.github.io/rules_dx/docs/supported-surface.html#rule-names)
lists the dx rule for each rules_erlang rule. These rules_erlang attributes have
no dx attribute of the same name:

| Upstream rule     | Attribute         | Use instead                                                                                          |
| ----------------- | ----------------- | ---------------------------------------------------------------------------------------------------- |
| `escript_archive` | `flat`            | `beam`, which puts modules at the top of the archive. `app` packs an application under `<app>/ebin`. |
| `escript_archive` | `drop_hrl`        | Leave `hdrs` empty. The escript holds only those headers and the public headers of `app`.            |
| `escript_archive` | `out`             | The target name. The escript file is named after the target.                                         |
| `ct_suite`        | `ez_deps`         | The application's `erlang_app`, or its `@hex` target, in `deps`.                                     |
| `ct_suite`        | `additional_beam` | `srcs`, which holds the suite and the modules compiled with it, or an `erlang_app` in `deps`.        |
| `eunit`           | `ez_deps`         | The application's `erlang_app`, or its `@hex` target, in `deps`.                                     |

## Quality

`dx check` runs these tools on Erlang:

| Check     | Default tools                |
| --------- | ---------------------------- |
| Format    | `erlfmt`                     |
| Lint      | `ast_grep`, `elvis`, `typos` |
| Typecheck | `dialyzer`, `erlc`           |

To turn one off, remove it in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "erlang", lint = ["-elvis"])
```

`dx typecheck` checks the modules of each `erlang_app`. For the sources of an
`erlang_bytecode`, `erlang_test` or `erlang_ct_test`, dx prints a note that names
the files it did not check. To check a module, put it in an `erlang_app`.

Compiler warnings fail the build. Set `warnings_as_errors = False` on an
`erlang_app`, `erlang_bytecode`, `erlang_test` or `erlang_ct_test` to allow them.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:kv
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Erlang target that takes `srcs`, except `erlang_nif`, also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Bench and fuzz

`erlang_bench` is an `erlang_ct_test` that `dx bench` runs. rules_dx brings
erlperf 2.3.0.

```python
load("@rules_dx//erlang:defs.bzl", "erlang_bench")

erlang_bench(
    name = "sum_bench_SUITE",
    srcs = ["test/sum_bench_SUITE.erl"],
    app = ":sum",
)
```

In a test case, call `dx_bench:run/1,2` with a map of names to funs. It
measures each fun with erlperf and writes `dx-bench.json`, one row per job
in ops/s. Pass erlperf run options as the second argument. The target is
tagged `dx-bench`. Under `dx test`, each fun runs once, nothing is written and
`dx_bench:run` returns `[]`.

There is no `erlang_fuzz_test`: the BEAM has no coverage-guided fuzzer.

## API docs

`dx docs` documents every `erlang_app`. It runs `edoc` from the pinned
OTP over the app's `srcs`.

- Functions that are not exported are left out.
- It does not run on Windows execution platforms.

Build the API reference of one library:

```sh
bazel build :geometry.docs
```

Set this option on the `erlang_app` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  app name.

## Toolchain

### Runtime

Where the pinned OTP comes from, and what the host needs:

| Platform | OTP build                             | Host needs                     |
| -------- | ------------------------------------- | ------------------------------ |
| Linux    | `builds.hex.pm`, Ubuntu 22.04         | glibc 2.35 or newer            |
| macOS    | `erlef/otp_builds`, OpenSSL linked in | nothing extra                  |
| Windows  | upstream `otp_win64` zip              | the MSVC runtime (`vc_redist`) |

On Linux, the shared libraries OTP loads (`libtinfo`, `zlib`, `libgcc_s`,
`libstdc++`, `libcrypto`) come from pinned Ubuntu packages. Their license
texts ship in the OTP runtime tree under `dx_closure/licenses`.

No platform ships the `wx` application.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms.

- `windows_x86_64`: tools and escripts run through a native launcher.
- `windows_arm64`: the x64 OTP runs under emulation, and NIFs are built for
  x64 Windows.

On other platforms, Erlang and Elixir targets are skipped.
