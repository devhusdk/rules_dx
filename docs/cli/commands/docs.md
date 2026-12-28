# `dx docs`

Use `dx docs` to turn your own pages and the API reference of your libraries into one website, and preview it in your browser.

```sh
dx docs
dx docs lib
dx docs --here
dx docs --serve --open
dx docs --serve --host 0.0.0.0 --port 8080 lib
dx docs -- --config=ci
```

The site lands in `.cache/dx/docs/site`. Copy that folder to any web host. Your source files are never changed.

## Usage

```text
dx docs [--serve [--port <n>] [--host <addr>] [--open]] [--here] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                                                                                   | What it does                                                |
| -------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| `--serve`                                                                              | Preview the site locally until you press Ctrl-C.            |
| `--port <n>`                                                                           | Preview port. Default `8000`. Needs `--serve`.              |
| `--host <addr>`                                                                        | Preview bind address. Default `127.0.0.1`. Needs `--serve`. |
| `--open`                                                                               | Open the preview in your browser. Needs `--serve`.          |
| `--here`                                                                               | Build the current directory tree. Not with scopes.          |
| `-o`, `--output`                                                                       | [Shared flag](README.md#shared-flags).                      |
| `--workspace`, `-q`, `--quiet`, `-v`, `--verbose`, `--color`, `--bazel-startup-option` | [Global flags](README.md#global-flags).                     |

## Scopes

A scope is a label, a pattern, a file or a directory; none means `//...`. A scope with no libraries and no pages builds nothing and exits `0`.

## Output

Text prints `Running docs build for <scope> (mdBook render)`, Bazel's output and `Docs site: <path>/index.html`, then `Serving docs at <url> (<dir>)` with `--serve`. With `--output json` you get two `operation` events between `command_started` and `command_finished`, plus an `error` on failure. There are no reports.

## Exit codes

| Code         | Meaning                                                                                                      |
| ------------ | ------------------------------------------------------------------------------------------------------------ |
| `0`          | Success.                                                                                                     |
| `1`          | The site could not be written (such as a broken link in your pages), or the preview failed (port in use).    |
| `2`          | Usage or scope error, such as `--port` without `--serve`.                                                    |
| `36`         | dx could not lock the [worktree slot](worktree.md) it runs in, or a disk has under 1 GiB free (`disk_full`). |
| Bazel's code | Bazel failed.                                                                                                |
| `128`+N      | A signal stopped the preview.                                                                                |

## Your own pages

Write your pages as an [mdBook](https://rust-lang.github.io/mdBook/) and `dx docs` picks them up:

```text
docs/book.toml
docs/src/SUMMARY.md
docs/src/intro.md
```

```toml
[book]
title = "My library"

[output.html]
git-repository-url = "https://github.com/me/mylib"
```

```markdown
# Summary

- [Introduction](intro.md)
```

The API reference comes after your last page, and you can link to it as `api.md` (so don't use `api.md` or `api/` yourself).

- dx looks for `book.toml` at the repository root, then `docs/`. For `dx docs lib` it looks in `lib/`, then `lib/docs/`. With a label, a file or several scopes it adds no pages.
- A GitHub or GitLab `git-repository-url` makes the API reference link to sources.
- An mdBook warning or a broken link between your pages fails the build.

### Publish the site

For GitHub Pages, copy the [docs workflow](../../github-ci.md#docs-workflow). For Cloudflare Pages, declare a [`cloudflare_pages_deploy`](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#cloudflare_pages_deploy) without `site`, then:

```sh
dx docs
dx deploy //pkg:site_deploy -- .cache/dx/docs/site
```

## What gets documented

Every language with an API doc tool in the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html). Some need a little more:

- F# libraries need `generate_documentation_file = True`.
- A `javascript_library` of `.js`, `.mjs`, `.cjs` or `.jsx` files needs a `tsconfig.json` with `allowJs`, and `vue_library`, `svelte_library`, `astro_library` and `mdx_library` need a `tsconfig.json` too. Set `docs_tsconfig`, or have exactly one direct dep give one from the same package.
- `elixir_app` and `erlang_app` need their sources in `srcs`.
- A PowerShell library with several `.psd1` files needs `docs_manifest`.

A target of your own Starlark rule gets no API docs.

Each library also has a `<name>.docs` target with its API data:

```sh
bazel build //lib:mylib.docs
```

`//...` doesn't build it. Tag a library `no-docs` to leave it out.

## Options

Set API reference options on the library. All have defaults:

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

### Language notes

- Elixir and Erlang: only `@doc` and `%% @doc` text is read; hidden and unexported functions are skipped. No API docs on Windows execution platforms.
- C, C++, CUDA, Objective-C and Qt: the public `hdrs` are documented with Doxygen; Qt also covers `moc_hdrs` with properties, signals and slots. A `qt_rust_library` gets its Rust crate's docs. The support matrix lists hosts that get none.
- Protobuf: messages show as classes, services as interfaces, rpcs as methods. The comment above or beside an item is its doc.
- Avro (including `.avdl`): the `doc` attribute. Enum symbols have none and are marked incomplete.
- Thrift: the `/** ... */` comment. FlatBuffers: the `///` lines. Cap'n Proto: the `#` lines right after a declaration.
- OpenAPI and AsyncAPI (`api_spec_library`): one function per operation, channels as interfaces, schemas as types. A `$ref` dx can't resolve fails the build.
- Rustdoc lints from a crate's `lint_config` apply.

A source error fails the build and writes no pages.
