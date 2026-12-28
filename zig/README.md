# Zig

This directory helps you build, run and test Zig code with rules_dx.
The [Zig page](https://devhusdk.github.io/rules_dx/docs/languages/zig.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Packages

List your packages in the `.dependencies` of `build.zig.zon`. Then:

1. Run `dx generate --apply`. It writes `zig.lock.json` beside `build.zig.zon`
   and adds the hub to `MODULE.bazel`. `@zig` is a hub: one Bazel repository
   that holds a target for every locked package.
2. Put `@zig//<name>` in `deps` and import it as `@import("<name>")`.

The root module of a package is the first of these files that exists:
`src/<name>.zig`, `src/root.zig`, `src/lib.zig`, `<name>.zig`, `src/main.zig`,
`root.zig`, `lib.zig`, `main.zig`, and last `src/<name>.zig` and `<name>.zig`
with `-` for each `_` in the name. The packages in its own `build.zig.zon` are
locked too and become its deps. One of those that has no root module, such as a
C library, is left out.

When two packages need the same name with another `.hash`, both versions are
locked and each package gets the one it asked for, as with `zig build`.
`@zig//<name>` is the one in your own `build.zig.zon`. If it is not there, it is
the first one that the lock finds. The other is `@zig//<name>_<id>`, where `<id>`
comes from its `.hash`.

Every package needs a `.hash`. `zig fetch --save <url>` writes the `.url` and the
`.hash` for you. dx does not bring that command, so install Zig for it, or copy
both from the page of the package.

You can use these URLs:

- `https` archives: `.tar.gz`, `.tgz`, `.tar.xz`, `.tar.zst` and `.zip`.
- `git+https` URLs that end in a commit (`#<commit>`), as `zig fetch --save`
  writes them, on `github.com`, `gitlab.com`, `codeberg.org` and `git.sr.ht`.

`dx generate --apply` checks each `.hash` against the archive, as `zig build`
does. If it is wrong or missing, the error prints the right one: copy it into
`build.zig.zon`. For a `git+https` URL the archive can differ from the Git
checkout that Zig hashes. If only the content differs, you get a warning: run
`zig fetch` to check the hash.

dx does not run the `build.zig` of a package. A package that needs a module or
an options module that its `build.zig` makes is locked, but does not compile:
Zig prints `no module named '<module>' available within module`.

Path dependencies are skipped: use the `zig_library` in that directory.

### Writing targets

- `main` is the module root: `<name>.zig`, else the only file in `srcs`. `srcs` lists the other `.zig` files.
- Other code imports a `zig_library` by its target name. Set `import_name` to
  change it.
- A `cc_library` in `deps` is imported as `@import("c")`.
- `extra_srcs` holds files read with `@embedFile`.
- Other attributes pass through to `rules_zig`.

`zig_binary` and `zig_test` build in ReleaseSafe, also under `-c opt`.
Coverage runs build tests in Debug.

What a panic trace shows depends on the build:

| Build                                                                | Panic trace                                                      |
| -------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `-c opt` on macOS                                                    | function names, no files or lines; add `--strip=never` for those |
| `-c opt` on Linux, `-c dbg`                                          | function names, files and lines                                  |
| `fastbuild` (the default) without `--strip=never`                    | none                                                             |
| `--strip=always`, `strip_debug_symbols = True`, mode `release_small` | none                                                             |

On macOS, `-c opt` also drops the file and line information of linked C and C++
objects that a debugger reads; `--strip=never` keeps it.

On macOS, a binary or test built with `--strip=never` or `-c dbg` holds the path
and time of its object file, so two builds of the same sources differ.

`--@rules_dx//zig:mode` picks another mode. ReleaseFast, from that
flag or from the `zigopts` of the target or of a `zig_library` it depends on,
fails unless the binary or test sets `allow_release_fast = True`. An
`@file` in `zigopts` does the same.

## Tests

A `zig_test` without a `test` block fails. A skipped test does not. The target
runs every `test` block: Zig ignores `--test_filter`.

Set `module` to run the `test` blocks of a `zig_library` or `zig_binary` without
listing its sources again:

```starlark
zig_test(
    name = "greet_test",
    module = ":greet",
)
```

Zig runs the `test` blocks of the main file. It runs those of another file only
when a `test` block of the main file refers to that file:

```zig
test {
    _ = @import("util.zig");
}
```

Set `test_runner` to use your own runner. It then decides what fails.

## Generate

`dx generate` writes one `zig_library` per module. Most directories are a module
of their own:

- The root is `<directory>.zig`, `root.zig`, `lib.zig` or the only `.zig`
  file, else the `main` of the `zig_library` you wrote for the directory, else a
  `main.zig` without `pub fn main`. The other `.zig` files go to `srcs`.
- `*_test.zig` files are not part of the library or program. Each gets its
  own `zig_test`. The files it imports by path go to the `srcs` of the test, and
  the libraries they import to its `deps`.
- A file that a test names by its path from the repo root, such as
  `"src/testdata/hello.txt"`, goes to the `data` of the test. The name must
  stand in the source as one string. Add a file whose path the test
  computes to `data` yourself; generate keeps it. For a file of another package,
  generate prints a line that names it.
- `build.zig` gets a `zig_library` named `build_script`. `dx format` and
  `dx lint` check it. Nothing compiles it.
- A library or program whose main file has a `test` block gets a `zig_test`
  named `<target>_test`, or `<target>_unit_test` when that name is taken. A
  `zig_test` you wrote for that file or target replaces it. A target with the
  tag `manual` gets none.
- The root package is named after `.name` in `build.zig.zon`, else the repo
  name, else `lib`.
- A library in another directory is named after that directory. In the layout of
  `zig init`, a library with its root in `src/root.zig` or `src/main.zig` also
  gets `import_name = "<package>"` from `build.zig.zon`, so other files can
  import it by the package name.
- `@import("name")` adds the library whose import name is `name`. `@import` of
  `std`, `builtin`, `root`, `bazel_builtin` and `c` adds nothing.
- `.zon` imports and `@embedFile` files in a directory of the module go to
  `extra_srcs`.

A module can span directories. When `clap.zig` imports `clap/args.zig`, all
`.zig` files in `clap/` go to the `srcs` of the library beside `clap.zig`, and
`clap/` gets no BUILD file. Files there can import `../clap.zig`. The
directories between a module and an imported file join too. A directory
cannot join when it has a BUILD file, or a `*_test.zig` file or a file with
`pub fn main` that no rule lists. Import its library by name instead, or move
those files.

When the module stops importing a directory, or you delete its root file, the
same run gives the directory rules of its own. A `# keep` comment on an entry
in `srcs` keeps its directory in the module. A library you wrote under another
name keeps the `srcs` you gave it, and no directory joins it.

When the root file of the library gains `pub fn main`, a `zig_binary` replaces
the library. A library you edited stays, and generate prints a line that names
it.

Generation fails when a file import or `@embedFile` points outside the module,
is missing, or names a `*_test.zig` or `build.zig` file.
A test may import another `*_test.zig` file. For a file a test cannot reach,
generate prints a line that names it, and goes on.

Each file with `pub fn main` gets its own `zig_binary`. The
[generate command page](../docs/cli/commands/generate.md#generated-targets-by-language)
covers its name and sources.

## Quality

| Check     | Default tools            |
| --------- | ------------------------ |
| Format    | `zig_fmt`                |
| Lint      | `zig_ast_check`, `typos` |
| Typecheck | `zig`                    |

The tools need no setup. Bazel fetches the Zig SDK only for Zig targets.

```sh
dx format --apply
dx lint
dx typecheck
```

`zig_fmt` runs `zig fmt`. `zig_ast_check` runs `zig ast-check` once per file
and reports syntax and AST errors. It also fails on
`catch unreachable`, `catch {}`, `std.debug.print` outside tests,
`@panic("TODO...")`, and `@ptrCast`, `@alignCast` or `@intCast` without a
`// SAFETY:` comment. [Quality tools](../docs/cli/commands/quality-tools.md#zig)
lists the rule IDs.

`dx typecheck` replays the compile action of each `zig_binary` and
`zig_test` with `-fno-emit-bin`. Zig analyzes lazily, so it checks only code
reachable from the root module, and never checks a `zig_library` on its own.
dx prints a note that names the `zig_library` files in scope, except those that
are the `main` of a `zig_binary` or `zig_test` in the same run. You can ignore
the note for files that a `zig_binary` or `zig_test` uses. For the others, add a
`zig_test` that uses them.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:greet
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Zig target that takes sources also declares its checks as targets: `<name>.format`,
`<name>.lint` and `<name>.typecheck`. These names are reserved. If your `BUILD`
file already has a target with one of them, Bazel stops with an error that the
name is already used. Rename your target, or turn that check off with its tag.

## Coverage

`bazel coverage` and `dx coverage` run each Zig test under kcov v44, which
rules_dx builds from source, and turn its Cobertura report into LCOV. Under
coverage, the test builds with LLVM and keeps its debug info so kcov can read
it. Coverage counts the sources of libraries in `deps`. The test's own sources
count only with `--instrument_test_targets`. Tag a test `no-coverage` to skip
it.

On macOS and Windows the test writes sancov counters instead. It builds with
`-ffuzz` on macOS and `-fsanitize-coverage-trace-pc-guard` on Windows. Zig cannot
emit `-fprofile-instr-generate`, so LLVM source-based coverage is not available.

## Bench and fuzz

`zig_bench` builds a benchmark for `dx bench`:

```python
load("@rules_dx//zig:defs.bzl", "zig_bench")

zig_bench(
    name = "parse_bench",
)
```

The program times its own loop with `std.Io.Timestamp` and prints one line per
benchmark: `bench <name> <ns_per_op> <iterations>`. The test turns those lines
into `dx-bench.json`.

`<name>` is the `dx-bench` test that `dx bench` runs, and `<name>_bin` is the
binary, built with `mode = "release_fast"`. `size`, `timeout`, `args`, `data`,
`env`, `flaky`, `shard_count`, `local`, `target_compatible_with` and
`visibility` go to the test. `tags` goes to both. The other attributes go to the
binary.

There is no `zig_fuzz_test`. Zig's fuzzer runs only under `zig build --fuzz`,
and a Bazel-built test binary cannot run it with a time limit and crash
output.

## API docs

`dx docs` documents every `zig_library` in scope. It reads each source with
`std.zig.Ast` from the pinned Zig and turns the `///` and `//!` comments of
the public declarations into the API reference. Files that the main file
re-exports with `pub const x = @import("x.zig")` become modules. You install
nothing.

Build the API reference of one library:

```sh
bazel build :geometry.docs
```

Set these options on the `zig_library` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  library name.
- `docs_config` is an extra configuration name recorded on every symbol.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).

### WebAssembly

To build a module, set `platforms`:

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

`tool` is a WASI module. `tool_test` runs under the pinned Wasmtime. It sees
only the `env` entries, `env_inherit` variables and `data` files you declare.
Open a data file with `std.Io.Dir.cwd()` and its `$(rlocationpath)`, without a
`/` in front.

A test is for WASI or for other platforms, not both: write one `zig_test` for
each. It measures no coverage.

`page` is a module for the browser. It has no `main`: `-fno-entry` allows that,
and `-rdynamic` exports each `export fn`. No `zig_test` runs there.
