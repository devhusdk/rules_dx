# Lua

This directory helps you build, run and test Lua code with rules_dx.
The [Lua page](https://devhusdk.github.io/rules_dx/docs/languages/lua.html) shows setup, every rule and the tools dx runs.

## Test with busted

Write your tests as `*_spec.lua` files and dx runs them with
[busted](https://lunarmodules.github.io/busted/). Add busted to your
`*.rockspec`:

```lua
rockspec_format = "3.0"
test_dependencies = {
  "busted >= 2.3",
}
```

Write a spec, such as `app/list_spec.lua`:

```lua
local list = require("app.list")

describe("list", function()
  it("is empty", function()
    assert.are.equal(0, #list)
  end)
end)
```

Then lock the new rock, write the test targets and run them:

```sh
dx update --apply
dx generate --apply
dx test //app:list_spec
```

- Each `it` is one test case in the report.
- `--test_filter` picks cases by name:
  `dx test //app:list_spec -- --test_filter="is empty"`.
- A spec file with no test case fails.
- A `.busted` file or a `helper` file reaches busted only through `data`. Export
  the file in the root `BUILD.bazel` with `exports_files([".busted"])`, then
  name both in the test:

  ```python
  lua_test(
      name = "list_spec",
      srcs = ["list_spec.lua"],
      data = [
          "helper.lua",
          "//:.busted",
      ],
      deps = ["@rocks//busted"],
  )
  ```

  Without them the specs run with the defaults of busted. `dx generate` prints
  a note when a root `.busted` is not in `data`.

## Dependencies

### Modules and data files

A module is named after its path from the repository root, after
`strip_import_prefix` and `import_prefix`: `a/b.lua` is `a.b`, and
`a/init.lua` is `a`.

When your modules are in a folder that is not part of their name, the library
needs `strip_import_prefix`. For example, `require("textkit.slug")` finds
`src/textkit/slug.lua` with this line in `src/textkit/BUILD.bazel`:

```python
lua_library(
    name = "textkit",
    srcs = ["slug.lua"],
    strip_import_prefix = "/src",
)
```

`dx generate` writes the line for you from `build.modules` in your
`*.rockspec`. Without that table, it writes it for files under `src/` or
`lua/`. Add it yourself for any other folder.

A path that starts with `/` starts at the repository root, and any other path at
the folder of the `BUILD` file. `dx generate` keeps a line you wrote.

`require` looks only at `package.preload` and at the modules of the target
and its `deps`:

- A module that is not in `deps` fails with
  `no module '<name>' in the deps of this target`.
- Two targets that provide the same module name fail the build of every
  `lua_binary` and `lua_test` that reaches both, and the error names both.
- When a rock has a module with the same name as one of yours, yours is used.
  A library that busted itself depends on, such as Penlight, can so test its own
  code with busted.
- `package.path` and `package.cpath` are empty. `LUA_PATH`, `LUA_CPATH` and
  `LUA_INIT` are ignored, and C modules never load.

Runfiles are the files Bazel places beside a program when it runs, such as
its `data`. Read them through the built-in `runfiles` module:

```lua
local path = require("runfiles").rlocation("_main/app/units.tsv")
```

Pass the key with `env = {"UNITS": "$(rlocationpath units.tsv)"}` so it stays
right when another repository uses yours as a dependency.

Errors and syntax:

- An uncaught error prints a traceback and exits with code 1. `os.exit(n)`
  exits with `n`.
- `bazel build` checks the syntax of every source with `luac`, so a syntax
  error fails the build.

### LuaRocks packages

Put a `*.rockspec` with your `dependencies` at the root. dx reads the file as
plain data and does not run it. It reads variables, tables and local functions
that only set locals and return. Anything else is an error. Then:

1. Run `dx generate --apply`. It writes `luarocks.lock.json` beside the
   rockspec if there is none, and adds the `luarocks.lock` stanza for the
   `@rocks` hub to `MODULE.bazel`. A hub is one Bazel repository that holds
   a target for every locked package.
2. Depend on a rock as `@rocks//<rock>`, for example `@rocks//inspect`.
3. Run `dx update --apply` to refresh the lock. It resolves the rockspec
   `dependencies` from `https://luarocks.org/manifest-5.5.json` and records
   each rock's modules and archive sha256. Rocks that did not change are
   kept.

Every version bound counts, those of your rockspec and those of each rock. When
the newest release of a rock breaks a bound, dx takes an older release that fits
them all. When none does, the error names the bounds that clash and who sets
them. dx does not lock a dependency from a `platforms` table. It prints a warning
with the rock and the platform. If you need that rock, add it to `dependencies`
outside `platforms`.

The hub has one `lua_library` per rock. What the lock accepts:

- Only `build.type = "builtin"` rocks. C modules build from source with your C
  toolchain and link into each program that depends on the rock.
- A `git+` source must be a GitHub URL with a `tag`, or a `branch` named
  after the release.
- A module can be any `.lua` file of the source.

`dx security` and `dx license` read `luarocks.lock.json`. OSV has no
LuaRocks ecosystem, so `dx security` reports the set as not checked.
It fails when the lock has no `inputs`, as in a lock you wrote by hand. Run
`dx generate --apply` to write a complete lock.

### The lock without dx

LuaRocks has no lockfile of its own, so the `luarocks` extension reads
`luarocks.lock.json`. You can write it by hand when you use the rules
without dx. List every rock you need, including the rocks they depend on:

```json
{
  "schema": 1,
  "ecosystem": "luarocks",
  "packages": [
    {
      "name": "inspect",
      "version": "3.1.3-0",
      "deps": [],
      "archives": [
        {
          "urls": [
            "https://github.com/kikito/inspect.lua/archive/v3.1.3.tar.gz"
          ],
          "sha256": "43386a613f9916186af4919f36392d8b8dad8c4428a5f8c85ebac80acba71eeb",
          "strip_prefix": "inspect.lua-3.1.3"
        }
      ],
      "extra": { "lua_modules": { "inspect": "inspect.lua" } }
    }
  ]
}
```

Each package needs:

| Field               | What to write                                                                                                                                    |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `name`              | The rock name. It becomes the target `@rocks//<name>`.                                                                                           |
| `version`           | The rock version, such as `3.1.3-0`.                                                                                                             |
| `deps`              | The names of the rocks it needs. Each must be a package in the same lock.                                                                        |
| `archives`          | The source archive: `https` `urls`, its `sha256` and the `strip_prefix` of its top directory. Without `strip_prefix`, one directory is stripped. |
| `extra.lua_deps`    | Optional. Each rock in `deps` and its version bounds, such as `{"say": ">= 1.4"}`. dx writes it.                                                 |
| `extra.lua_modules` | Each module name and its `.lua` file inside the archive, from the `build.modules` table of the rockspec.                                         |

Get the `sha256` with `curl -L <url> | sha256sum`. Then add the hub to
`MODULE.bazel`:

```python
luarocks = use_extension("@rules_dx//lua:extensions.bzl", "luarocks")
luarocks.lock(
    name = "rocks",
    lock = "//:luarocks.lock.json",
)
use_repo(luarocks, "rocks")
```

`bazel build` fails with the reason when a field is missing or a module
file does not end in `.lua`.

### A package by hand

You can also pin a pure-Lua package with `http_archive` and a `build_file`
that declares a `lua_library`:

```python
http_archive(
    name = "inspect_lua",
    build_file = "//third_party/lua:inspect.BUILD.bazel",
    sha256 = "<sha256>",
    strip_prefix = "inspect.lua-3.1.3",
    urls = ["https://github.com/kikito/inspect.lua/archive/refs/tags/v3.1.3.tar.gz"],
)
```

```python
load("@rules_dx//lua:defs.bzl", "lua_library")

lua_library(
    name = "inspect",
    srcs = ["inspect.lua"],
    visibility = ["//visibility:public"],
)
```

## Generate

`dx generate` writes `lua_library` and `lua_test` rules. Each package gets
one `lua_library` over its `.lua` files and one `lua_test` per
`*_test.lua`, with `main` set to that file, and per `*_spec.lua`, which runs
through [busted](#test-with-busted). Imports are the string literals
of plain `require` calls, found with a Lua parser.

- A module is named by its path, as `lua_library` names it:
  `catalog/init.lua` is `catalog`. A file with a dot in its stem has no
  module and is left out.
- `lua_binary` targets stay hand-written. Sources that a hand-written
  `lua_binary` lists in `main` or `srcs` are left out of the generated
  library. Without `main`, the binary runs `<name>.lua`, or its only src.
- Standard library modules and `runfiles` need no dep.
- A third-party module resolves through the lock. You need no directive.
- A `require` inside `pcall` or `xpcall`, the module in
  `pcall(require, "x")`, and a `require` that runs only when that call failed
  are optional. `dx generate` adds the dep when a target or locked rock has the
  module, and says nothing when none does.
- Dynamic names, an aliased `require` (`local r = require`) and text in
  comments or strings are skipped.
- `import_prefix` is never generated. A hand-written library that sets it or
  `strip_import_prefix` is indexed under the names they give.

## Quality

`stylua` formats Lua, `selene` and `typos` lint it and `luals` typechecks it by
default. The [config reference](../docs/cli/commands/config.md#dxtools) covers
`dx.tools`, which turns a tool off. Bind a tool's config with `dx_tool_config`
from `@rules_dx//core:defs.bzl`.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:hello
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Lua target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

### Format with StyLua

To set indent width or quote style, put a `stylua.toml` in the workspace root.
See [configs you copy](../docs/cli/commands/config.md#configs-you-copy). StyLua
never reads an `.editorconfig`, or a `stylua.toml` in a subfolder.

### Lint with selene

selene parses Lua 5.2 to 5.5. The default config uses `std = "lua53+lua54"`.
To change lints or the standard library, put a `selene.toml` in the workspace
root. See [configs you copy](../docs/cli/commands/config.md#configs-you-copy).
selene has no autofix.

### Type check with LuaLS

`luals` runs `lua-language-server --check`.

- Modules of `deps` are staged as a library and never reported. Only the
  target's own sources are.
- `luals` uses the `.luarc.json` or `.luarc.jsonc` at the workspace root instead
  of the config rules_dx ships. Set the Lua version, globals and diagnostics
  there. To start from a copy of the shipped rules, run
  `dx config override luals`. See
  [configs you copy](../docs/cli/commands/config.md#configs-you-copy).
- Without `runtime.version` in your file, luals checks for Lua 5.4.
- `--@rules_dx//config:tool_luals` takes a `dx_quality_tool` of another
  `lua-language-server`.

## Coverage

Lua tests write LCOV under `bazel coverage` and `dx coverage` through
luacov, which rules_dx brings. Each record names a file by its path from the
repository root.

Tag a test `no-coverage` to skip it.

## API docs

`dx docs` documents every `lua_library`. It runs LDoc over the library's own
sources. Nothing needs to be installed.

Document modules with `@module` and functions with LDoc tags. A file without `@module` is listed under its require name. Local
functions are left out.

Build the API reference of one library:

```sh
bazel build :shapes.docs
```

Set this option on the `lua_library` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  library name.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms.
