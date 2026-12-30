# Zig

Build, run and test Zig code with rules_dx.
The [Zig page](https://devhusdk.github.io/rules_dx/docs/languages/zig.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Packages

List packages in the `.dependencies` of `build.zig.zon` and run
`dx generate --apply`. It writes `zig.lock.json` and adds the `@zig` hub (a Bazel
repository with a target per locked package) to `MODULE.bazel`. Put
`@zig//<name>` in `deps` and `@import("<name>")` it. If two versions share a name,
yours keeps it and the other is `@zig//<name>_<id>`.

Every package needs a `.url` and `.hash`: use `https` archives (`.tar.gz`,
`.tgz`, `.tar.xz`, `.tar.zst`, `.zip`) or `git+https` URLs ending in a commit
on GitHub, GitLab, Codeberg or sr.ht. `zig fetch --save <url>` writes both (dx has
no such command). A wrong `.hash` is reported with the right one.

dx does not run a package's `build.zig`. It reads the `b.addOptions()` constants
there, so those modules work. A package that generates other modules does not
compile. Path dependencies are
skipped: use the `zig_library` in that directory.

### Writing targets

`main` is the module root (`<name>.zig`, else the only file in `srcs`), and `srcs`
lists the other files. Import a `zig_library` by its target name, or set
`import_name`. A `cc_library` in `deps` is `@import("c")`, and `extra_srcs` holds
files you `@embedFile`. Other attributes pass to `rules_zig`.

`build_options` adds modules of constants, as `b.addOptions()` does in
`build.zig`. Each key is an import name:

```starlark
zig_library(
    name = "server",
    build_options = {"build": [
        "blocking: bool = false",
        "greeting: []const u8 = \"hello\"",
    ]},
)
```

Here `@import("build").blocking` is `false`.

Binaries and tests build in ReleaseSafe, also under `-c opt`. Choose another with
`--@rules_dx//zig:mode`; ReleaseFast (also via `zigopts` or an `@file`) needs
`allow_release_fast = True`. For panic traces with file and line numbers use
`-c dbg`, or `--strip=never` on macOS.

## Tests

A `zig_test` without a `test` block fails. Zig ignores `--test_filter`. To test a
library or binary without listing its sources again:

```starlark
zig_test(
    name = "greet_test",
    module = ":greet",
)
```

Zig only runs tests in other files if the main file refers to them:

```zig
test {
    _ = @import("util.zig");
}
```

`test_runner` uses your own runner.

## Generate

`dx generate` writes one `zig_library` per module, usually one per directory.
The root is `<directory>.zig`, `root.zig`, `lib.zig`, the only file or a
`main.zig` without `pub fn main`. Files with `pub fn main` become `zig_binary`
targets, and a library whose root gains one becomes a binary.

- `*_test.zig` files get their own `zig_test`. A test's data files are picked up
  when the path is written as one string; add computed paths to `data` yourself.
- A `.test_runner` that `build.zig` gives `addTest` becomes `test_runner` on the
  tests of that module. The runner sits next to `build.zig`.
- A main file with a `test` block gets `<target>_test` (tag `manual` gets none).
- `@import("name")` adds the matching library; `.zon` imports and `@embedFile`
  files go to `extra_srcs`.
- `b.addOptions()` attached to a module with `addOptions` becomes `build_options`
  on its target. Values written as literals, and the `orelse` default of
  `b.option`, are read. Declare any other value yourself.
- `.link_libc = true` on a module in `build.zig` sets `link_libc = True` on its
  target, which links libc into that target and what depends on it.
- A module can span directories: if `clap.zig` imports `clap/args.zig`, `clap/`
  joins the library and gets no BUILD file. A `# keep` on a `srcs` entry keeps it
  there.

Importing a file outside the module, or a missing one, is an error. See the
[generate command page](../docs/cli/commands/generate.md#generated-targets-by-language)
for binary names.

## Quality

| Check     | Default tools            |
| --------- | ------------------------ |
| Format    | `zig_fmt`                |
| Lint      | `zig_ast_check`, `typos` |
| Typecheck | `zig`                    |

```sh
dx format --apply
dx lint
dx typecheck
```

`zig_ast_check` also rejects `catch unreachable`, `catch {}`, `std.debug.print`
outside tests, `@panic("TODO...")` and pointer or int casts without a
`// SAFETY:` comment
([rule IDs](../docs/cli/commands/quality-tools.md#zig)).

Zig analyzes lazily, so `dx typecheck` only checks code reachable from a binary or
test. It lists the libraries it skipped; add a `zig_test` for any not used.

### Run or turn off one check

`dx lint //app:greet` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Coverage

`bazel coverage` and `dx coverage` write LCOV (through kcov on Linux, sancov on
macOS and Windows). The test's own sources count only with
`--instrument_test_targets`. Tag a test `no-coverage` to skip it.

## Bench and fuzz

`zig_bench` builds a benchmark for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md):

```python
load("@rules_dx//zig:defs.bzl", "zig_bench")

zig_bench(
    name = "parse_bench",
)
```

Time your loop with `std.Io.Timestamp` and print one line per benchmark:
`bench <name> <ns_per_op> <iterations>`. The binary `<name>_bin` is built with
ReleaseFast.

There is no `zig_fuzz_test`: Zig's fuzzer runs only under `zig build --fuzz`.

## API docs

`dx docs` turns the `///` and `//!` comments of every `zig_library` into an API
reference. Set `docs_package` to rename it.

```sh
bazel build :geometry.docs
```

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).

### WebAssembly

Set `platforms`:

```starlark
load("@rules_dx//zig:defs.bzl", "zig_binary", "zig_test")

zig_binary(
    name = "tool",
    platforms = ["wasip1_wasm32"],
)

zig_test(
    name = "tool_test",
    data = ["input.txt"],
    env = {"INPUT": "$(rlocationpath input.txt)"},
    platforms = ["wasip1_wasm32"],
)

zig_binary(
    name = "page",
    platforms = ["web_wasm32"],
    zigopts = [
        "-fno-entry",
        "-rdynamic",
    ],
)
```

`tool` is a WASI module. `tool_test` runs under Wasmtime and sees only the `env`,
`env_inherit` and `data` you declare; open data files with `std.Io.Dir.cwd()` and
their `$(rlocationpath)`, without a leading `/`. Write separate tests for WASI and
other platforms (WASI tests measure no coverage). `page` is a browser module: it
has no `main`, and no `zig_test` runs there.
