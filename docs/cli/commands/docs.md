# `dx docs`

Use `dx docs` to build your documentation site or the API reference of your libraries, and to preview it in a browser.

`dx docs` only builds. It never changes your source files.

## Examples

Build every docs site and API docs target in the repository:

```sh
dx docs
```

Build one site, or everything under the current directory:

```sh
dx docs //lib:site
dx docs --here
```

Build and preview a site in your browser:

```sh
dx docs --serve --open
dx docs --serve --port 8080
dx docs --serve --host 0.0.0.0 --open //tools/docs/site:user_site
```

Stream JSON events, or pass options to Bazel after `--`:

```sh
dx docs --output=json
dx docs -- --config=ci
```

## Usage

```text
dx docs [--serve [--port <n>] [--host <addr>] [--open]] [--here] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag | What it does |
| --- | --- |
| `--serve` | Preview the built site locally. The scope must build exactly one site with an `index.html`. With no site in scope, it previews the API index. |
| `--port <n>` | Preview port, `1`-`65535`. Default `8000`. Needs `--serve`. |
| `--host <addr>` | Preview bind address. Default `127.0.0.1`. Needs `--serve`. |
| `--open` | Open the preview in your browser. Needs `--serve`. |
| `--here` | Build the current directory tree. Cannot be combined with explicit scopes. |
| `-o, --output text\|json` | Choose the output format. Default `text`. |
| `--workspace <dir>` | Run in this workspace. |
| `-q, --quiet` | Hide summaries. |
| `-v, --verbose` | Show more logs. |
| `--color auto\|always\|never` | Set color output. |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. |

Arguments after `--` go to Bazel unchanged.

## Scopes

A scope says what to build. It is one of:

- a Bazel label, such as `//lib:site`. A label names one target, the thing Bazel builds: the package directory `lib`, then the target name `site`.
- a pattern, such as `//lib/...` for every target under `lib/`.
- a workspace-relative file or directory.

With no scope, `dx docs` builds every docs target in the repository (`//...`). `--here` builds the current directory tree instead (`//<dir>/...`, or `//...` at the root).

A scope with no docs targets builds nothing and exits `0`.

When the scope has no docs site but has libraries, `dx docs` renders their API into `.cache/dx/docs/index` and prints `Docs index: <path>/index.html`.

Rustdoc lints from a crate's `lint_config` apply to its docs.

## Output

Text prints `Running docs build for <scope> (mdBook render)`, then Bazel's output. With `--serve` it then prints `Serving docs at <url> (<dir>)`, and `Opening <url>` with `--open`. The preview runs until you press Ctrl-C.

With `--output json`, dx streams `command_started`, two `operation` events and `command_finished`. A failure adds one `error`.

Reports: none.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | Operational or preview failure, such as more than one site in scope, a missing `index.html`, or a port in use. |
| `2` | Usage or scope error, such as `--here` with an explicit scope, or `--port` without `--serve`. |
| `36` | dx could not lock the [worktree slot](worktree.md) it runs in, or a disk has under 1 GiB free (`disk_full`). |
| Bazel's code | Bazel failed. |
| `128`+N | Signal N stopped the preview, such as `130` for Ctrl-C. |

## One library

Every library has a target named after it with `.docs` at the end. It builds the API reference data of that library, and you can list it in `docs_site`:

```sh
bazel build //lib:mylib.docs
```

A plain `bazel build //...` or `bazel test //...` does not build it. Set `docs_package` on the library to use another package name in its API reference. A `python_library` also takes `docs_style` (`google`, `numpy` or `sphinx`). Tag a library `no-docs` to leave it out.

## Docs rules

Declare a docs site when you want your own pages beside the API reference. Each language has one `<language>_docs` rule that reads the API of one library. List those targets in `docs_site`. Both go in a `BUILD.bazel` file, the file in each package directory that declares its targets:

```starlark
load("@rules_dx//core:defs.bzl", "docs_site")
load("@rules_dx//rust:defs.bzl", "rust_docs")

rust_docs(
    name = "mylib_docs",
    library = ":mylib",
)

docs_site(
    name = "site",
    book_toml = "book.toml",
    prose = ["guide.md"],
    libraries = [":mylib_docs"],
    source_url = "https://github.com/me/mylib/blob/main/",
)
```

Then build the site:

```sh
dx docs //lib:site
```

A site can mix languages.

| Language | Load | Rule | Attributes |
| --- | --- | --- | --- |
| Rust | `@rules_dx//rust:defs.bzl` | `rust_docs` | `library` |
| TypeScript | `@rules_dx//typescript:defs.bzl` | `typescript_docs` | `srcs`, `entry_points`, `package`, `tsconfig`, `options` |
| JavaScript | `@rules_dx//javascript:defs.bzl` | `javascript_docs` | `srcs`, `entry_points`, `package`, `tsconfig` (sets `allowJs`), `options` |
| Vue | `@rules_dx//vue:defs.bzl` | `vue_docs` | `srcs`, `entry_points`, `node_modules`, `package`, `tsconfig` |
| Svelte | `@rules_dx//svelte:defs.bzl` | `svelte_docs` | `srcs`, `entry_points`, `node_modules`, `package`, `tsconfig` |
| Astro | `@rules_dx//astro:defs.bzl` | `astro_docs` | `srcs`, `entry_points`, `node_modules`, `package`, `tsconfig` |
| MDX | `@rules_dx//mdx:defs.bzl` | `mdx_docs` | `srcs`, `entry_points`, `package`, `tsconfig` |
| Go | `@rules_dx//go:defs.bzl` | `go_docs` | `library`, `package`, `goos`, `goarch`, `build_tags` |
| Ruby | `@rules_dx//ruby:defs.bzl` | `ruby_docs` | `library`, `package`, `deps` |
| OCaml | `@rules_dx//ocaml:defs.bzl` | `ocaml_docs` | `library`, `package`, `config` |
| Perl | `@rules_dx//perl:defs.bzl` | `perl_docs` | `library`, `package` |
| Julia | `@rules_dx//julia:defs.bzl` | `julia_docs` | `library`, `module`, `package` |
| Fortran | `@rules_dx//fortran:defs.bzl` | `fortran_docs` | `library`, `package` |
| PHP | `@rules_dx//php:defs.bzl` | `php_docs` | `library`, `package` |
| Lua | `@rules_dx//lua:defs.bzl` | `lua_docs` | `library`, `package` |
| Elixir | `@rules_dx//elixir:defs.bzl` | `elixir_docs` | `library`, `package` |
| Erlang | `@rules_dx//erlang:defs.bzl` | `erlang_docs` | `library`, `package` |
| Python | `@rules_dx//python:defs.bzl` | `python_docs` | `library`, `package`, `docstyle` (`google`, `numpy` or `sphinx`) |
| C and C++ | `@rules_dx//cc:defs.bzl` | `cc_docs` | `library`, `package` |
| CUDA | `@rules_dx//cuda:defs.bzl` | `cuda_docs` | `library`, `package` |
| Java | `@rules_dx//java:defs.bzl` | `java_docs` | `library`, `package`, `deps` |
| Kotlin | `@rules_dx//kotlin:defs.bzl` | `kotlin_docs` | `library`, `package`, `deps` |
| Scala | `@rules_dx//scala:defs.bzl` | `scala_docs` | `library`, `package`, `deps` |
| D | `@rules_dx//d:defs.bzl` | `d_docs` | `library`, `package`, `config` |
| Haskell | `@rules_dx//haskell:defs.bzl` | `haskell_docs` | `library`, `package`, `config` |
| Swift | `@rules_dx//swift:defs.bzl` | `swift_docs` | `library`, `package`, `config` |
| Zig | `@rules_dx//zig:defs.bzl` | `zig_docs` | `library`, `package`, `config` |
| PowerShell | `@rules_dx//powershell:defs.bzl` | `powershell_docs` | `srcs`, `manifest`, `package`, `config` |
| Dart | `@rules_dx//dart:defs.bzl` | `dart_docs` | `library`, `package` |
| C# | `@rules_dx//csharp:defs.bzl` | `csharp_docs` | `library`, `package` |
| F# | `@rules_dx//fsharp:defs.bzl` | `fsharp_docs` | `library`, `package` |
| Protobuf | `@rules_dx//protobuf:defs.bzl` | `protobuf_docs` | `library`, `package` |
| Avro | `@rules_dx//avro:defs.bzl` | `avro_docs` | `library`, `package` |

### Libraries documented without a rule

`dx docs` documents these libraries in scope even when you declare no docs target:

- Rust, Go, Python, C, C++, CUDA, C#, Fortran, Java, Kotlin, Scala, D, Haskell, Swift, Zig, Dart, Perl and PHP libraries.
- F# libraries with `generate_documentation_file = True`. Others are skipped.
- A `javascript_library` of `.js`, `.mjs`, `.cjs` or `.jsx` files, when exactly one target in its direct `deps` gives a `tsconfig.json` with `allowJs` from the same package.
- A `vue_library`, `svelte_library`, `astro_library` or `mdx_library`, when exactly one target in its direct `deps` gives a `tsconfig.json` from the same package.
- An `elixir_app` or `erlang_app` that lists its sources in `srcs`.
- A `protobuf_library` or `proto_library`.
- An `avro_library`.

dx reads the languages in scope from the rules of your targets, also when your own macro makes them. A file that no target lists adds no language. A target of a rule you wrote yourself in Starlark has no language, so declare its docs target yourself. If Bazel cannot read the targets in scope, `dx docs` fails and names the reason.

### Language notes

- Elixir and Erlang: only `@doc` and `%% @doc` text is read. Elixir modules marked `@moduledoc false`, functions marked `@doc false`, and Erlang functions that are not exported are skipped. Windows execution platforms get no Elixir or Erlang API docs.
- C, C++ and CUDA: the docs cover the public `hdrs` of a `cc_library` or `cuda_library` with the pinned Doxygen. The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the hosts that get none, and why.
- Protobuf: a message becomes a class, a field a field, an enum and its values an enum and its variants, a service an interface, and an rpc a method. The comment above an item, or after it on the same line, is its doc text. A `map<K, V>` field shows as a map. Streaming rpcs say `stream`.
- Avro: the `doc` attribute of the schemas is the doc text. A record becomes a class, a field a field, an enum an enum and its symbols variants, a fixed type a type alias, and a protocol message a method. Ids start with the schema namespace. `.avdl` files work too. Enum symbols carry no doc, so they are marked incomplete.

A source error fails the build and writes no pages. dx exits with Bazel's code.
