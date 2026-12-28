# Lua

Build, run and test Lua code with rules_dx.
The [Lua page](https://devhusdk.github.io/rules_dx/docs/languages/lua.html) shows setup, every rule and the tools dx runs.

## Test with busted

Name tests `*_spec.lua` and dx runs them with
[busted](https://lunarmodules.github.io/busted/). Add it to your `*.rockspec`:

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

```sh
dx update --apply
dx generate --apply
dx test //app:list_spec
dx test //app:list_spec -- --test_filter="is empty"
```

A spec file with no test case fails. A `.busted` or helper file reaches busted
only through `data`. Export it with `exports_files([".busted"])` in the root
`BUILD.bazel`, then:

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

## Dependencies

### Modules and data files

A module is named after its path from the repository root: `a/b.lua` is `a.b` and
`a/init.lua` is `a`. If a folder is not part of the name, set
`strip_import_prefix`, so `require("textkit.slug")` finds `src/textkit/slug.lua`:

```python
lua_library(
    name = "textkit",
    srcs = ["slug.lua"],
    strip_import_prefix = "/src",
)
```

`dx generate` writes it from `build.modules` in your rockspec, or for `src/` and
`lua/`. A leading `/` means the repository root.

`require` sees only your target and its `deps`; `LUA_PATH` and friends are
ignored and C modules never load. Two targets with the same module name fail the
build, but yours wins over a rock's.

Read `data` files through the built-in `runfiles` module (runfiles are the files
Bazel places beside a program when it runs):

```lua
local path = require("runfiles").rlocation("_main/app/units.tsv")
```

Passing the key with `env = {"UNITS": "$(rlocationpath units.tsv)"}` keeps it
right when another repository uses yours. `bazel build` checks syntax with `luac`.

### LuaRocks packages

Put a `*.rockspec` with your `dependencies` at the root. dx reads it as data and
doesn't run it. Run `dx generate --apply`: it writes `luarocks.lock.json` and adds
the `@rocks` hub (a Bazel repository with a target per locked package) to
`MODULE.bazel`. Depend on `@rocks//<rock>`, such as `@rocks//inspect`.
`dx update --apply` refreshes the lock.

Version bounds from your rockspec and each rock all count. Dependencies in a
`platforms` table are not locked (you get a warning). Only `builtin` rocks work;
C modules build with your C toolchain. A `git+` source must be a GitHub URL with
a `tag` or a release `branch`. `dx security` reports rocks as not checked, since
OSV has no LuaRocks data.

### The lock without dx

You can write `luarocks.lock.json` yourself, listing every rock including
dependencies:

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

`extra.lua_modules` maps module names to `.lua` files (from `build.modules`).
Without `strip_prefix`, one directory is stripped. Then add:

```python
luarocks = use_extension("@rules_dx//lua:extensions.bzl", "luarocks")
luarocks.lock(
    name = "rocks",
    lock = "//:luarocks.lock.json",
)
use_repo(luarocks, "rocks")
```

`dx security` rejects a hand-written lock without `inputs`. To pin a single pure
Lua package instead, use `http_archive` with a `build_file` that declares a
`lua_library`.

## Generate

`dx generate` writes one `lua_library` per package, and a `lua_test` for each
`*_test.lua` and `*_spec.lua`. Write `lua_binary` yourself (it runs
`<name>.lua` or its only source by default). Imports come from plain `require`
calls; `pcall(require, "x")` is optional, and dynamic names are skipped.

## Quality

`stylua` formats, `selene` and `typos` lint and `luals` typechecks. Turn a tool
off with [`dx.tools`](../docs/cli/commands/config.md#dxtools), and bind a config
with `dx_tool_config` from `@rules_dx//core:defs.bzl`. For your own settings, put
`stylua.toml`, `selene.toml` or `.luarc.json` at the root
([configs you copy](../docs/cli/commands/config.md#configs-you-copy), or
`dx config override luals`). StyLua ignores `.editorconfig` and subfolder configs;
selene uses `std = "lua53+lua54"` and has no autofix; luals assumes Lua 5.4.

### Run or turn off one check

`dx lint //app:hello` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Coverage

`dx coverage` and `bazel coverage` write LCOV through luacov. Tag a test
`no-coverage` to skip it.

## Bench and fuzz

`lua_bench` is a `lua_test` for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md). Its
`main` calls `require("dx_bench").run({{"name", fn}, ...})`. `lua_fuzz_test` is a
[luzer](https://github.com/ligurio/luzer) target for
[`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md), on Linux and macOS.

## API docs

`dx docs` documents every `lua_library` with LDoc. Use `@module` and LDoc tags.
For one:

```sh
bazel build :shapes.docs
```

`docs_package` sets the package name (default: the library name).

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
