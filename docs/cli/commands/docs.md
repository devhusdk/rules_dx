# `dx docs`

Use `dx docs` to turn your own pages and the API reference of your libraries into one website, and to preview it in a browser.

The finished site is in `.cache/dx/docs/site`. Copy that folder to any web host. `dx docs` never changes your source files.

## Examples

Build the site of the whole repository:

```sh
dx docs
```

Build the site of one directory, or of the current one:

```sh
dx docs lib
dx docs --here
```

Build and preview the site in your browser:

```sh
dx docs --serve --open
dx docs --serve --port 8080
dx docs --serve --host 0.0.0.0 --open lib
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

| Flag                             | What it does                                                               |
| -------------------------------- | -------------------------------------------------------------------------- |
| `--serve`                        | Preview the built site locally.                                            |
| `--port <n>`                     | Preview port, `1`-`65535`. Default `8000`. Needs `--serve`.                |
| `--host <addr>`                  | Preview bind address. Default `127.0.0.1`. Needs `--serve`.                |
| `--open`                         | Open the preview in your browser. Needs `--serve`.                         |
| `--here`                         | Build the current directory tree. Cannot be combined with explicit scopes. |
| `-o, --output text\|json`        | Choose the output format. Default `text`.                                  |
| `--workspace <dir>`              | Run in this workspace.                                                     |
| `-q, --quiet`                    | Hide summaries.                                                            |
| `-v, --verbose`                  | Show more logs.                                                            |
| `--color auto\|always\|never`    | Set color output.                                                          |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                 |

Arguments after `--` go to Bazel unchanged.

## Scopes

A scope says what to build. It is one of:

- a Bazel label, such as `//lib:mylib`. A label names one target, the thing Bazel builds: the package directory `lib`, then the target name `mylib`.
- a pattern, such as `//lib/...` for every target under `lib/`.
- a workspace-relative file or directory.

With no scope, `dx docs` covers the whole repository (`//...`). `--here` builds the current directory tree instead (`//<dir>/...`, or `//...` at the root).

A scope with no libraries and no pages of your own builds nothing and exits `0`.

Rustdoc lints from a crate's `lint_config` apply to its docs.

## Output

Text prints `Running docs build for <scope> (mdBook render)`, then Bazel's output, then `Docs site: <path>/index.html`. With `--serve` it then prints `Serving docs at <url> (<dir>)`, and `Opening <url>` with `--open`. The preview runs until you press Ctrl-C.

With `--output json`, dx streams `command_started`, two `operation` events and `command_finished`. A failure adds one `error`.

Reports: none.

## Exit codes

| Code         | Meaning                                                                                                           |
| ------------ | ----------------------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                                          |
| `1`          | The site could not be written, such as a broken link in your pages, or the preview failed, such as a port in use. |
| `2`          | Usage or scope error, such as `--here` with an explicit scope, or `--port` without `--serve`.                     |
| `36`         | dx could not lock the [worktree slot](worktree.md) it runs in, or a disk has under 1 GiB free (`disk_full`).      |
| Bazel's code | Bazel failed.                                                                                                     |
| `128`+N      | Signal N stopped the preview, such as `130` for Ctrl-C.                                                           |

## One library

Every library has a target named after it with `.docs` at the end. It builds the API reference data of that library:

```sh
bazel build //lib:mylib.docs
```

A plain `bazel build //...` or `bazel test //...` does not build it. Tag a library `no-docs` to leave it out.

## Options

You set the options of the API reference on the library itself. Every one has a default, so most libraries need none:

```starlark
load("@rules_dx//python:defs.bzl", "python_library")

python_library(
    name = "mylib",
    srcs = ["mylib.py"],
    docs_style = "numpy",
)
```

| Attribute                  | Languages                                       | What it does                                                                                            |
| -------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `docs_package`             | All but Protobuf and `cc_objc_library`          | The package name in the ids of the API reference. Defaults to the name of the library.                  |
| `docs_build_tags`          | Go                                              | Build tags that choose the files to document.                                                           |
| `docs_config`              | D, Haskell, OCaml, PowerShell, Swift, Zig       | A configuration name recorded on every symbol.                                                          |
| `docs_data`                | Astro, JavaScript, MDX, Svelte, TypeScript, Vue | More files the docs tool reads, such as `README.md`, `package.json`, or a file `docs_tsconfig` extends. |
| `docs_deps`                | Java, Kotlin, Ruby, Scala                       | Libraries to link to. For a library in another JVM language, name its `.docs` target.                   |
| `docs_entry_points`        | Astro, JavaScript, MDX, Svelte, TypeScript, Vue | The files whose exports are documented. Defaults to every source that is no test.                       |
| `docs_goos`, `docs_goarch` | Go                                              | The platform the docs are for. Default `linux` and `amd64`.                                             |
| `docs_manifest`            | PowerShell                                      | The module manifest. Defaults to the one `.psd1` file in `srcs`.                                        |
| `docs_module`              | Julia                                           | The root module. Defaults to the name of the library.                                                   |
| `docs_options`             | JavaScript, TypeScript                          | More TypeDoc options, such as `--includeVersion`.                                                       |
| `docs_style`               | Python                                          | The docstring style: `google`, `numpy` or `sphinx`. Default `google`.                                   |
| `docs_tsconfig`            | Astro, JavaScript, MDX, Svelte, TypeScript, Vue | The `tsconfig.json` the docs tool reads. Defaults to the one the library uses.                          |

## Your own pages

Write your pages in Markdown as an [mdBook](https://rust-lang.github.io/mdBook/), and `dx docs` adds them to the site by itself. You need two files and your pages:

```text
docs/book.toml
docs/src/SUMMARY.md
docs/src/intro.md
```

`book.toml` holds the settings of the book:

```toml
[book]
title = "My library"

[output.html]
git-repository-url = "https://github.com/me/mylib"
```

`SUMMARY.md` lists your pages in the order of the sidebar:

```markdown
# Summary

- [Introduction](intro.md)
```

The API reference comes after your last listed page. Your pages can link to it as `api.md`. Keep `api.md` and the folder `api/` free in your own pages.

- `dx docs` looks for `book.toml` at the top of the repository, then in `docs/`. For a directory scope such as `dx docs lib`, it looks in `lib/`, then in `lib/docs/`. With a label, a file or several scopes it adds no pages.
- Other settings in `book.toml`, such as a theme or more CSS files, work as in mdBook.
- With a GitHub or GitLab address in `git-repository-url`, the API reference links to the source of each item.
- An mdBook warning, or a broken link between your pages, fails the command and names the page.

### Publish the site

- To GitHub Pages: copy the [docs workflow](../../github-ci.md#docs-workflow).
- To Cloudflare Pages: declare a [`cloudflare_pages_deploy`](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#cloudflare_pages_deploy) without `site`, then name the folder when you deploy:

```sh
dx docs
dx deploy //pkg:site_deploy -- .cache/dx/docs/site
```

## What gets documented

The libraries of every language with an API doc tool in the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) are documented. Some need a little more:

- F# libraries need `generate_documentation_file = True`.
- A `javascript_library` of `.js`, `.mjs`, `.cjs` or `.jsx` files needs a `tsconfig.json` with `allowJs`. Set `docs_tsconfig`, or have exactly one target in its direct `deps` that gives one from the same package.
- A `vue_library`, `svelte_library`, `astro_library` or `mdx_library` needs a `tsconfig.json` in the same way.
- An `elixir_app` or `erlang_app` needs its sources listed in `srcs`.
- A PowerShell library with several `.psd1` files needs `docs_manifest`.

dx reads the languages in scope from the rules of your targets, also when your own macro makes them. A file that no target lists adds no language. A target of a rule you wrote yourself in Starlark has no language and gets no API docs. If Bazel cannot read the targets in scope, `dx docs` fails and names the reason.

### Language notes

- Elixir and Erlang: only `@doc` and `%% @doc` text is read. Elixir modules marked `@moduledoc false`, functions marked `@doc false`, and Erlang functions that are not exported are skipped. Windows execution platforms get no Elixir or Erlang API docs.
- C, C++, CUDA, Objective-C and Qt: the docs cover the public `hdrs` of a `cc_library`, `cuda_library`, `cc_objc_library`, `qt_cc_library` or `qt_qml_module` with the pinned Doxygen. For Qt they also cover `moc_hdrs`, with the properties, signals and slots of each class. A `qt_rust_library` gets the docs of its Rust crate. The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the hosts that get none, and why.
- Protobuf: a message becomes a class, a field a field, an enum and its values an enum and its variants, a service an interface, and an rpc a method. The comment above an item, or after it on the same line, is its doc text. A `map<K, V>` field shows as a map. Streaming rpcs say `stream`.
- Avro: the `doc` attribute of the schemas is the doc text. A record becomes a class, a field a field, an enum an enum and its symbols variants, a fixed type a type alias, and a protocol message a method. Ids start with the schema namespace. `.avdl` files work too. Enum symbols carry no doc, so they are marked incomplete.
- Thrift: the `/** ... */` comment above an item is its doc text. A struct, union or exception becomes a class, and a service an interface with its functions as methods. Ids start with the path of the file in the package, such as `v1/shop.Order`.
- FlatBuffers: the `///` lines above an item are its doc text. A table or struct becomes a class, a union an enum, and an `rpc_service` an interface. Ids start with the `namespace`.
- Cap'n Proto: the `#` lines right after a declaration are its doc text, as in the Cap'n Proto style guide. A struct becomes a class, an interface keeps its methods, and an annotation becomes a macro. Ids start with the path of the file in the package.
- OpenAPI and AsyncAPI: an `api_spec_library` gets one function per operation, named by its method and path, with its parameters, responses, `summary` and `description`. A channel becomes an interface, and a schema a class, an enum or a type alias. A `$ref` to another file of the library is followed. One that dx cannot resolve fails the build.

A source error fails the build and writes no pages. dx exits with Bazel's code.
