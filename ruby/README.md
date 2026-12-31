# Ruby

Build, run and test Ruby code with rules_dx.
The [Ruby page](https://devhusdk.github.io/rules_dx/docs/languages/ruby.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Gems

List your gems in `Gemfile`, one per line, such as `gem "rack", "3.1.8"`. dx
doesn't run the file, so an `if`, a variable, `eval_gemfile`, `gemspec`, `path:`
or `git:` is an error. `dx init --apply` turns such a `Gemfile` into a plain one
and keeps yours as `Gemfile.old`. Then run `dx generate --apply`. It writes `ruby.lock.json` and `Gemfile.lock` and adds
the `@gems` hub (a Bazel repository with a target per locked gem) to
`MODULE.bazel`. Depend on `@gems` for the whole bundle or `@gems//<name>` for one
gem; dx adds the gem a `require` names. A gem that ships only platform builds,
such as `sorbet-static`, is locked for each platform it has, and a machine with
no build gets an error that names the gem.

```sh
dx add --apply gems:rack
dx update --apply                            # newest versions the Gemfile allows
dx update <set>:<gem> --apply                # one gem
dx update <set>:<gem> <version> --apply      # set the Gemfile line, then upgrade
```

`dx update` without `--apply` checks the lock. For a `Gemfile` in another folder,
declare the lock first:

```starlark
ruby = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")
ruby.lock(
    name = "tools_gems",
    lock = "//tools:ruby.lock.json",
)
use_repo(ruby, "tools_gems")
```

### Native gems

Native gems compile with your build's C++ toolchain on Linux (Xcode on macOS, the
Ruby's own compiler on Windows). A gem that builds with `CMakeLists.txt` uses a
`cmake` that dx downloads. A gem that builds with `Cargo.toml` uses your build's
Rust toolchain and must ship its `Cargo.lock`. On Linux, native gems don't see
the machine's libraries, so name what they need with `native_gem`:

```python
ruby.native_gem(
    gem = "pg",
    hub = "gems",
    libs = {"pq": "//third_party/pq"},
)
```

`hub` is the lock name, `libs` maps each linked name (`pq` for `-lpq`) to a
`cc_library` or `cmake_library` with a static archive, and `options` passes extra
`extconf.rb` flags.

On Linux you can also build native gems for another CPU:

```sh
dx build --platform linux_arm64
```

Gems that build with `extconf.rb`, `Rakefile`, `mkrf_conf`, `CMakeLists.txt` or
`Cargo.toml` cross-compile, `rb-sys` gems included. A gem that runs a program it
just compiled does not.

### Prebuilt platform gems

Gems such as `nokogiri`, `sqlite3` and `grpc` ship builds for each platform, so
you don't have to compile them. When dx writes your first `Gemfile.lock`, it
lists every platform rules_dx runs on. In a `Gemfile.lock` you already have,
list your platforms under `PLATFORMS`:

```text
PLATFORMS
  aarch64-linux
  ruby
  x86_64-linux
```

Then run `dx generate --apply`. dx installs the build for the machine or target
platform, as Bundler does, including `dx build --platform linux_arm64`. A
platform you don't list compiles the gem from source, and so does a gem you name
in `native_gem`.

## Tests

A `ruby_test` or `ruby_binary` runs `main`, which you can leave out when the file
is `<name>.rb` or the only one. For RSpec, set `main` to the bin and pass the spec
in `args`:

```python
load("@rules_dx//ruby:defs.bzl", "ruby_test")

ruby_test(
    name = "greeter_spec",
    srcs = ["spec/greeter_spec.rb"],
    args = ["$(rootpath spec/greeter_spec.rb)"],
    main = "@gems//bin:rspec",
    deps = [
        ":spec_helper",
        "@gems",
    ],
)
```

An RSpec or Minitest test with no examples fails. Tests also turn on Ruby's
`deprecated`, `experimental` and `performance` warnings, and a warning from your
own files fails the test (setting `RUBYOPT` in `env` turns that off).

## Rails

With `rails` in your `Gemfile`:

```sh
dx generate
dx test
dx run //:server -- db:prepare
dx run //:server
```

A folder with `config/application.rb` and `bin/rails` gets `rails_app` (the app),
`server` (runs `bin/rails server` in your source tree) and `rails_test` (runs
`test` except `test/system` on a copy, after loading your schema). Arguments after
`--` go to `bin/rails`, as in `dx run //:server -- -p 4000`. `.env`,
`config/**/*.key` and SQLite files are left out of the targets.

The `sqlite3` gem needs SQLite from the build:

```starlark
bazel_dep(name = "sqlite3", version = "3.55.0")

ruby.native_gem(
    gem = "sqlite3",
    hub = "gems",
    libs = {"sqlite3": "@sqlite3"},
    options = ["--enable-system-libraries"],
)
```

## Generate

`dx generate` writes `ruby_library`, `ruby_binary` and `ruby_test` from your
`.rb` files. `*_test.rb` and `*_spec.rb` are tests, as are `test_*.rb` and
`spec_*.rb` in `test` or `spec` (not helpers like `test_helper.rb`). A file with
`if __FILE__ == $PROGRAM_NAME` gets a `ruby_binary`. So does a script without an
extension in `bin`, `exe`, `script` or `scripts` that starts with
`#!/usr/bin/env ruby`; its binary is named after it with `_bin` added. Bundler
binstubs are left out.

Put `*_spec.rb` and `spec_*.rb` under a `spec` folder, and `*_test.rb` and
`test_*.rb` under a `test` folder. `dx generate` and `dx check` fail on a test
elsewhere and print the `git mv` to run.

`require` finds a file by its path below the last `lib`, `spec` or `test` folder,
from your `srcs` and `deps`: `require "geometry/rectangle"` loads
`lib/geometry/rectangle.rb`. Load anything else with `require_relative`.

A test under a `test` or `spec` folder that also holds other files, such as
fixtures and templates, gets them as `data` through a `test_data` `filegroup`.
Rails apps get theirs from `rails_test`.

A spec also loads what the `--require` lines of the nearest `.rspec` name. A
target also depends on the `.rb` files its sources name from `__dir__` or
`__FILE__`, such as `File.join(__dir__, "support/app.rb")`, or a `Dir` glob in a
file that calls `require` on a variable. Any other file named that way, such as
`File.join(__dir__, "data/books.yml")`, becomes `data`.

## Quality

### Formatting and linting

`rubocop` formats and lints, `typos` checks spelling and `sorbet` typechecks, all
by default. `Lint/ScriptPermission` stays off, because dx does not see file
permissions. `dx check --apply` rewrites `Style/ArgumentsForwarding` only with
`--unsafe`, because the rewrite can break `ruby2_keywords`.

```sh
dx format //app/...
dx lint //app/...
```

To use your own `rubocop`, add it to your `Gemfile` with `rubocop-performance`,
`rubocop-rspec`, `rubocop-minitest` and `rubocop-sorbet`, then in `.bazelrc`:

```text
common --@rules_dx//config:tool_rubocop=@gems//bin:rubocop
```

### Run or turn off one check

`dx lint //app:server` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

### Type checking with Sorbet

Sorbet is opt-in: it runs on a target when one of its `srcs` has a `# typed:`
sigil. There, a file without one is `typed: false` (`dx lint` rejects writing
`false` or `ignore`). It ignores
`sorbet/config`, reads gems in your `deps` and their tapioca RBIs (rerun tapioca
when the gem version changes), and does not run on Windows. Point
`--@rules_dx//config:tool_sorbet` at another Sorbet if you like.

`srcs` rejects `.rbi` files, so put them in a `filegroup` with a `.rb` file (an
empty `rbi.rb` works) and depend on it:

```starlark
filegroup(
    name = "rbi_files",
    srcs = ["rbi.rb"] + glob(["sorbet/rbi/**/*.rbi"]),
)

ruby_library(
    name = "rbi",
    srcs = [":rbi_files"],
)
```

## Coverage

`bazel coverage` and `dx coverage` write LCOV with SimpleCov, which you don't need
in your `Gemfile`. Tag a test `no-coverage` to skip it.

## Bench and fuzz

`ruby_bench` calls `DxBench.run { |x| x.report("name") { ... } }` for
[`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md). `ruby_fuzz_test` calls `Ruzzy.fuzz`
for [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md); it runs on Linux only and
`--jobs` does nothing.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html)
and the [quality tools page](../docs/cli/commands/quality-tools.md).
