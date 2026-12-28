# Ruby

This directory helps you build, run and test Ruby code with rules_dx.
The [Ruby page](https://devhusdk.github.io/rules_dx/docs/languages/ruby.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Gems

List your gems in `Gemfile`, each on its own line, such as
`gem "rack", "3.1.8"`. dx reads the file as a plain list and does not run it, so
an `if`, a variable or `eval_gemfile` is an error that names the line. Then:

1. Run `dx generate --apply`. It resolves exact versions from the
   rubygems.org API and writes `ruby.lock.json` and `Gemfile.lock` beside
   `Gemfile`. For a `Gemfile` at the root it also adds the `@gems` hub to
   `MODULE.bazel`. A hub is one Bazel repository that holds a target for every
   locked package. If `Gemfile.lock` already exists, dx keeps its platforms and
   the builds locked for them, and adds the `ruby` platform.
2. Depend on the whole bundle as `@gems`, or on one gem as `@gems//<name>`.
   `dx generate` adds the gem that a `require` names.

Some gems, such as `sorbet-static`, ship only platform builds and no source.
The lock records one build for each platform that has one, and the hub installs
the one for your machine. A machine with no build gets an error that names the
gem.

To add another package and refresh the lock:

```sh
dx add --apply gems:rack
```

For a `Gemfile` in another folder, declare the lock in `MODULE.bazel` first:

```starlark
ruby = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")
ruby.lock(
    name = "tools_gems",
    lock = "//tools:ruby.lock.json",
)
use_repo(ruby, "tools_gems")
```

The hub downloads each gem by the sha256 in `ruby.lock.json` and installs the
bundle as one tree with the pinned Bundler. Binaries and tests run the bundle
with `BUNDLE_FROZEN=true`, so Bundler never rewrites the lock.

On Linux, native gems compile with the C++ toolchain of the build, not with a
compiler on the machine. A `configure` script inside a gem uses that toolchain
too, also when it runs `cc` by name. A gem that builds its own library can read it
with `pkg-config`, which finds no library of the machine. On macOS native gems compile with Xcode, and on Windows with the compiler
that comes with the pinned Ruby.

On Linux the `@gems` hub fetches that toolchain only when a gem has a native
extension.

On Linux native gems do not see the headers, libraries and `pg_config` of the
machine. A gem that links to a library, such as `pg` to
`libpq`, needs that library from the build. Name it in `MODULE.bazel` with a
`native_gem` tag next to the `lock` tag:

```python
ruby.native_gem(
    gem = "pg",
    hub = "gems",
    libs = {"pq": "//third_party/pq"},
)
```

| Attribute | What it is                                                                                                                                         |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `hub`     | the `name` of the `lock` tag                                                                                                                       |
| `gem`     | the gem that has a native extension                                                                                                                |
| `libs`    | the `cc_library` or `cmake_library` per name the gem links with: `pq` for `-lpq`. The gem also gets the headers, and the libraries these depend on |
| `options` | more options for the `extconf.rb` of the gem, such as `--with-cppflags=-DNAME`. The gem's own documentation names them                             |

Set `libs`, `options` or both. A library must have a static archive.

Native gems compile for the platform of the Ruby that installs them. A build
for another platform fails and names those gems, so build on that platform.

Update commands:

| Command                                   | What it does                                                    |
| ----------------------------------------- | --------------------------------------------------------------- |
| `dx update`                               | checks the lock                                                 |
| `dx update --apply`                       | moves every gem to the newest version the `Gemfile` allows      |
| `dx update <set>:<gem> --apply`           | upgrades one gem                                                |
| `dx update <set>:<gem> <version> --apply` | sets the gem's `Gemfile` line to that version, then upgrades it |

### RSpec

A `ruby_test` or `ruby_binary` runs `main`. Leave it out when the file is
`<name>.rb` or the only one in `srcs`.

RSpec files need the RSpec bin, so a `ruby_test` that would run a `*_spec.rb`
because `main` is unset is an error. Set `main` to the bin and pass the spec
path in `args`:

```python
load("@rules_dx//ruby:defs.bzl", "ruby_test")

ruby_test(
    name = "greeter_spec",
    srcs = ["greeter_spec.rb"],
    args = ["$(rootpath greeter_spec.rb)"],
    main = "@gems//bin:rspec",
    deps = [
        ":spec_helper",
        "@gems",
    ],
)
```

### Empty tests

A `ruby_test` that loads RSpec or Minitest and has no example or test method
fails. A filter that matches nothing, or a skipped test, does not. A script that
loads neither passes when it exits with 0.

### Warnings

`ruby_test` turns on Ruby's `deprecated`, `experimental` and `performance`
warnings. A warning that names a `.rb` file of your repository raises, so the
test fails at that line. Warnings from gems and from Ruby itself are only
printed. Child Rubies follow the same rule.

A test that sets `RUBYOPT` in `env` replaces this setup.

## Rails

Run `dx generate` to test and start a Rails app. Your `Gemfile` needs the
`rails` gem.

```sh
dx generate
dx test
dx run //:server -- db:prepare
dx run //:server
```

A folder with `config/application.rb` and `bin/rails` is a Rails app. It gets
three targets:

| Target       | What it does                                                                                                             |
| ------------ | ------------------------------------------------------------------------------------------------------------------------ |
| `rails_app`  | A `ruby_library` with the whole app.                                                                                     |
| `server`     | Starts `bin/rails server` in your source tree.                                                                           |
| `rails_test` | Runs the tests in `test`, except `test/system`, on a copy of the app. It loads your schema into the test database first. |

Arguments after `--` go to `bin/rails`. Options alone go to the server:

```sh
dx run //:server -- -p 4000
dx run //:server -- db:migrate
```

`.env` files, `config/**/*.key` files and SQLite databases are left out of the
targets, so your secret keys never reach a remote cache.

The `sqlite3` gem needs SQLite from the build. Add this to `MODULE.bazel`, below
the `ruby.lock` tag:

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

`dx generate` writes `ruby_library`, `ruby_binary` and `ruby_test` targets from
your `.rb` files and `require` lines. These files are tests:

- `*_test.rb` and `*_spec.rb`.
- `test_*.rb` and `spec_*.rb` in a `test` or `spec` folder, except helpers such
  as `test_helper.rb`.

A `*_spec.rb` file gets the RSpec bin of
your gem lock as `main`, unless it requires `minitest/autorun`,
`rspec/autorun` or `test/unit`.

A generated spec also loads what the `--require` lines of the nearest `.rspec`
name, with the `spec` and `lib` folders beside that file on the load path. Other
`.rspec` options are not read.

A generated target also depends on the Ruby files its sources name by path, such
as a script that a test runs:

```ruby
app = File.join(__dir__, "integration", "app.rb")
Dir[File.expand_path("support/**/*.rb", __dir__)].each { |f| require f }
```

The path must start at `__dir__` or `__FILE__` and end in `.rb`. A `Dir` glob
counts when the same file calls `require` on a variable.

A file gets a `ruby_binary` when it checks that it is the program that runs:

```ruby
require "geometry"

if __FILE__ == $PROGRAM_NAME
  puts Geometry::Rectangle.new(2, 5).area
end
```

Run it with `dx run` and its label, such as `dx run //exe:area`.

A program or test can also `require` a file by its path below the last `lib`
folder: `require "geometry"` loads `lib/geometry.rb`, and
`require "geometry/rectangle"` loads `lib/geometry/rectangle.rb`. A file in a
`spec` or `test` folder loads the same way, so `require "spec_helper"` loads
`spec/spec_helper.rb`. This works for its own `srcs`, for its `deps` and for
what those depend on. Load any other file with `require_relative`.

When two of these folders have a file with the same path, Ruby takes the first one
in this order: a `RUBYLIB` in `env`, the target's own `srcs`, then `deps` in the
order you list them.

The [generate command page](../docs/cli/commands/generate.md) covers the flags.
The `ruby/tests/fixtures/adopt_ruby` tree shows a full run.

## Quality

### Formatting and linting

`rubocop` formats and lints Ruby, `typos` reports spelling mistakes in it, and
`sorbet` typechecks it. All of them run by default, with nothing to add to your
`Gemfile`. The first Ruby check builds the native gems of `rubocop` with your C
toolchain.

dx does not see file permissions, so `Lint/ScriptPermission` stays off even when
your `.rubocop.yml` turns it on.

`dx check --apply` reports `Style/ArgumentsForwarding` but does not rewrite it,
because the rewrite can break a method that `ruby2_keywords` marks. Add
`--unsafe` to apply it.

To use the `rubocop` of your own lock, add it to your `Gemfile` with
`rubocop-performance`, `rubocop-rspec`, `rubocop-minitest` and `rubocop-sorbet`,
which the shipped config loads. Then point dx at it in `.bazelrc`:

```text
common --@rules_dx//config:tool_rubocop=@gems//bin:rubocop
```

Run the checks:

```sh
dx format //app/...
dx lint //app/...
```

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:server
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Ruby target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

### Type checking with Sorbet

`dx typecheck` runs the pinned Sorbet 0.6.13650 over `ruby_library`,
`ruby_binary` and `ruby_test` sources. It comes from the `sorbet-static` gem,
so it needs no Ruby.

- Sorbet is opt-in. It runs on a target when at least one of the target's
  `srcs` has a `# typed:` sigil.
- On such a target, a file without a sigil is `typed: false`, which still
  reports syntax errors and unresolved constants. `dx lint` rejects a written `# typed: false` or `# typed: ignore`.
- It never reads `sorbet/config` in your source tree (`--no-config`) and uses
  no cache directory.
- The sources and `.rbi` files of `deps` are passed along, so their
  constants resolve. Findings in them are never reported.
- Sorbet reads the gems of the bundle a target depends on: the `.rb` files
  under `lib` and the `.rbi` files under `rbi`. A constant from a gem resolves
  when `@gems` or one of its gems is in the `deps` of the target or of a dep.
- RBIs that tapioca generated keep working. When a dep holds
  `<gem>@<version>.rbi` for the locked version, Sorbet reads that file and not
  the gem itself, so nothing is defined twice. For another version the check
  fails, names both versions and asks you to run tapioca again.
- `srcs` rejects a direct `.rbi` file. Put the `.rbi` files in a `filegroup`
  that also holds a `.rb` file:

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

  `rbi.rb` can be an empty file. Add `:rbi` to the `deps` of your targets.

- Sorbet has no Windows build, so the check does not run on Windows.
- `--@rules_dx//config:tool_sorbet` takes a `dx_quality_tool` of another Sorbet.

## Coverage

Ruby tests write LCOV under `bazel coverage` and `dx coverage` through
SimpleCov. rules_dx brings SimpleCov 1.3.2 and simplecov-lcov 0.9.0 and puts
them on the load path only under coverage. Your `Gemfile` needs neither, and
`bazel test` never fetches them.

- A bundle with its own `simplecov` wins. Its SimpleCov then runs with the
  pinned simplecov-lcov.
- Each record names a file by its workspace path, as `SF:<path>`.
- Tag a test `no-coverage` to skip it.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. The
[quality tools page](../docs/cli/commands/quality-tools.md) lists where each
quality tool runs.
