# Perl

Build, run and test Perl code with rules_dx.
The [Perl page](https://devhusdk.github.io/rules_dx/docs/languages/perl.html) shows setup, every rule and the tools dx runs.

## Dependencies

### CPAN packages

List dependencies in `cpanfile`, one per line, such as
`requires 'Moo', '2.005005';`. dx doesn't run the file, so an `if` or a variable is
an error. Then run:

```sh
dx generate --apply       # declares the lock, resolves new cpanfile lines, adds deps to your targets
dx add --apply cpan:Moo   # add a package
dx update --apply cpan    # newest versions cpanfile allows
```

`@cpan` is a hub: a Bazel repository with a target per locked package. By hand,
depend on `@cpan//Text-CSV`, or on a script as `@cpan//Perl-Tidy:bin_perltidy`.

### Modules with C code

`dx build` and `dx test` compile the C code (XS) of CPAN modules with GNU make and
the C toolchain of your build, so you need no `make` or C compiler. They don't
compile it on Windows, for another platform, for a distribution without a
`Makefile.PL`, or with the `xs` flag off. A module that needs a C library of your
system can fail to compile.

On Linux, compiled code needs glibc. On a system without it, such as Alpine, add
this to `.bazelrc`:

```text
common --@rules_dx//perl:xs=False
```

A program that can't start without code that was not compiled fails to build:

```text
The CPAN distribution HTML-Parser has C code (XS), which dx did not compile for this build, and //:app does not start without it.
```

Some modules then have a pure Perl fallback you pick with a variable, such as
`env = {"PERL_PARAMS_UTIL_PP": "1"}`.

The check runs `perl -c`, so a module loaded later with `require` is not found.
`dx update` compiles modules with C code with Carton, so there you need a C
compiler and `make`.

## Start a Mojolicious app

```sh
dx run //script:my_app_bin -- daemon -l http://127.0.0.1:3000
```

## Generate

`dx generate` writes:

- A `perl_library` per package from its `.pm` files and the `lib/` ones below it.
  Module names come from the path under `lib/`, not the `package` line. Files under
  `lib/`, `public/`, `templates/`, `views/` and `environments/` become `data`, as
  does a Dancer2 or Mojolicious settings file next to `lib/`. Add other settings
  files yourself.
- A `perl_test` per `.t` file under `t/` (`t/web/client.t` is `web_client_test`),
  with helpers in `<package>_test_support`.
- A `perl_binary` named `<file>_bin` per `.pl` file, and per `perl` script in
  `bin/` or `script/`.

Loads inside `eval`, POD, strings or after `__END__` are not dependencies.
`use Runfiles` adds `@rules_dx//perl:runfiles`.

## Quality

`perltidy` 20260826 formats, and Perl::Critic 1.156 (`perlcritic`, severity 1) and
`typos` lint. [`perl -c` is the type check](#type-check). For your own policies, put a
`.perlcriticrc` at the root
([configs you copy](../docs/cli/commands/config.md#configs-you-copy)); perltidy
reads no profile. To use another binary, pass a `dx_quality_tool` to
`--@rules_dx//config:tool_perltidy` or `--@rules_dx//config:tool_perlcritic`.

### Type check

```sh
dx typecheck //app:report
```

It compiles each `.pm`, `.pl` and `.t` file in `srcs`, and the `main` script, with
`perl -c`. It finds syntax errors, undeclared variables under `use strict`,
missing modules and compile-time warnings.

**`perl -c` runs code.** `BEGIN` blocks and `use` statements execute. The check
runs on a copy of the sources. Where Bazel has a sandbox, it has no network.
Windows has no Bazel sandbox, so there the code can reach the network and other
files, as your tests can.

Turn it off for a target that cannot compile on the build machine, such as one that
loads a module that exists only on another platform, and write the reason:

```starlark
perl_library(
    name = "registry",
    srcs = ["lib/Registry.pm"],
    # Why: Win32::Registry loads only on Windows.
    tags = ["no-typecheck"],
)
```

A target built for a platform that the build machine cannot run is skipped.

### Run or turn off one check

`dx lint //app:report` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`, `<name>.lint` and
`<name>.typecheck` are reserved.

## Tests

Put `.t` files in `t/`, or in `xt/` for author tests. `dx generate` fails on a
`.t` file elsewhere and names the `git mv` to run. It writes no `perl_test` for
`xt/` files.

A test that loads `Test::More` or another Test2 framework fails if it registers no
test (`skip_all` passes). Failures in forked children count, and a script without
a framework passes or fails by exit code. `POSIX::_exit(0)` before the tests are
done fails; on Windows also in a forked child, so use `exit` there.

Load the framework with `use` in the script. A failure can be lost if a subtest or
forked child ends with `exec` or is killed first, or if the framework is loaded
with `require` or only in a child.

## Coverage

`dx coverage` writes LCOV without Devel::Cover.

## Bench

`perl_bench` is a `perl_test` for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md). Its
script calls `DxBench::run_benchmarks([name => sub { ... }, ...])`.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
On platforms rules_perl has no toolchain for, the build fails rather than use
your host Perl. Unix launchers need bash.
