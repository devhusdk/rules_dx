# Perl

This directory helps you build, run and test Perl code with rules_dx.
The [Perl page](https://devhusdk.github.io/rules_dx/docs/languages/perl.html) shows setup, every rule and the tools dx runs.

## Dependencies

### CPAN packages

List your dependencies in `cpanfile`, each on its own line, such as
`requires 'Moo', '2.005005';`. dx reads the file as a plain list and does not
run it, so an `if` or a variable is an error that names the line. A module that
ships with Perl, such as `Test::More`, needs nothing more. Then:

1. In `MODULE.bazel`, declare the lock that step 2 writes:

   ```starlark
   cpan = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
   cpan.lock(
       name = "cpan",
       lock = "//:cpan.lock.json",
   )
   use_repo(cpan, "cpan")
   ```

   `@cpan` is a hub: one Bazel repository that holds a target for every
   locked package.

2. Run `dx update --apply cpan`. If you have no `cpanfile.snapshot`, the
   pinned Carton writes it. Then dx writes `cpan.lock.json`, which pins each
   distribution of `cpanfile.snapshot` to a URL and a sha256.

3. Run `dx generate --apply`. It adds the distributions that your code loads to
   the `deps` of your targets.

By hand, depend on a distribution as `@cpan//Text-CSV`, or on a script under
its `bin/` or `script/` as `@cpan//Perl-Tidy:bin_perltidy`.

To add another package and refresh the lock:

```sh
dx add --apply cpan:Moo
```

A wrong digest fails the fetch.

### Modules with C code

`dx build` and `dx test` compile the C code (XS) of a CPAN module for you. You
need no C compiler or `make` on your machine for this. `dx` runs the
`Makefile.PL` of the module with GNU make and the C toolchain of your Bazel
build.

`dx` does not compile the code:

- on Windows
- when you build for another platform
- for a distribution that has no `Makefile.PL`
- with the `xs` flag off

A module that needs a C library of your system can fail to compile.

On Linux, a Perl that loads compiled code needs glibc. On a system without
glibc, such as Alpine, turn the flag off in `.bazelrc`. You then get a static
Perl that loads no compiled code:

```text
common --@rules_dx//perl:xs=False
```

If your program cannot start without code that was not compiled, `dx build`
fails and names the distribution:

```text
The CPAN distribution HTML-Parser has C code (XS), which dx did not compile for this build, and //:app does not start without it.
```

A module that also has a pure-Perl version of its C code builds and runs then.
For some modules you choose that version with a variable, such as
`env = {"PERL_PARAMS_UTIL_PP": "1"}`.

To find this out, the build compiles your program with `perl -c`, which runs its
`use` lines and `BEGIN` blocks. It does not find a module that your program loads
later with `require`. It does not check a program that sets `env_inherit`, one
you build for another platform, or a library that no program uses.

`dx update --apply cpan` writes the lock with Carton. Carton compiles modules
with C code on your machine, so you need a C compiler and `make` there.

## Start a Mojolicious app

1. Start the program in `script/`. Arguments after `--` go to it:

   ```sh
   dx run //script:my_app_bin -- daemon -l http://127.0.0.1:3000
   ```

2. Open `http://127.0.0.1:3000`.

## Generate

`dx generate` writes `perl_library` and `perl_test` rules.

- Each package takes its own `.pm` files plus every `.pm` under `lib/` that
  has no `BUILD` file of its own.
- `use Runfiles` adds `@rules_dx//perl:runfiles` to `deps`.
- The other files below `lib/`, `public/`, `templates/`, `views/` and
  `environments/` go in the `data` of the `perl_library`, so a module or web app
  can read them. So does the settings file beside `lib/`: `config.yml` when a
  module uses `Dancer2`, and `my_app.yml` or `my_app.conf` when `MyApp` loads the
  `NotYAMLConfig` or `Config` plugin of Mojolicious. Add a settings file with
  another name yourself. Entries you added to `data` stay. These files are left
  out:
  - hidden files, and files that git ignores or `# gazelle:exclude` names
  - files in a folder with its own `BUILD` file
  - sources of another language, such as `.py`
  - files that a `filegroup` or another `perl_library` in the package lists.
    Add that `filegroup` to `data` yourself.
- Each `.t` file under `t/` gets one `perl_test`, unless its folder has its own
  `BUILD` file. The name holds the folders below `t/`: `t/web/client.t` becomes
  `web_client_test`.
- The `.pm` helpers and the other files under `t/` go in one `perl_library`
  named `<package>_test_support`. Every generated test of the package depends
  on it. Its `includes` list `t/` or the `lib/` folders that hold the helpers.
  Files that another `perl_library` lists are left out.
- A module is named by its path under `lib/`, never by its `package`
  statement: `lib/Inventory/Item.pm` is `Inventory::Item`. This matches the
  default `includes` of rules_perl.
- Modules that ship with Perl need no dep.
- A CPAN module resolves to the distribution that lists it in
  `cpan.lock.json`.
- Each `.pl` file gets one `perl_binary` named `<file>_bin`. So does a file
  without an extension in `bin/` or `script/` whose first line names `perl`.
  When the file is gone, generate deletes the `perl_binary`. If you changed
  the target, for example with `args`, it stays, and generate prints a line
  that tells you to fix or delete it.
  `deps` you added do not keep the target. Generate then prints a line with
  the `deps` that no generated program in the package has, so you can add them
  to the new target.
- Loads inside `eval` are optional and are skipped. Loads in POD, heredocs,
  strings and after `__END__` are ignored.

## Quality

`perltidy` formats Perl, and `perlcritic` and `typos` lint it by default.

| Role      | Tool               | Settings                        |
| --------- | ------------------ | ------------------------------- |
| Formatter | perltidy 20260826  | default style, LF line endings  |
| Linter    | Perl::Critic 1.156 | the shipped profile, severity 1 |

To change the policies, put a `.perlcriticrc` in the workspace root. See
[configs you copy](../docs/cli/commands/config.md#configs-you-copy). perltidy
reads no profile, so `.perltidyrc`, `$PERLTIDY` and `$PERLCRITIC` are ignored. To use another binary, wrap it in a
`dx_quality_tool` and pass that to
`--@rules_dx//config:tool_perltidy` or `--@rules_dx//config:tool_perlcritic`.

Perl has no type checker in dx.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:report
```

Use `dx format` for the other check.

To turn one check off for a target, add the tag `no-format` or `no-lint`.

Each Perl target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Tests

A `perl_test` that loads `Test::More` or another Test2 framework fails when
it registers no test. This also happens when only a dependency loads the
framework, or when all tests run in another program that the script starts.
Register one test in the script to fix it. A `skip_all` plan passes. A failed
test in a forked child fails the target, also when the child exits with 0 or is
killed. The list below has the exceptions. A script that loads no framework is
one test: its exit code.

A script that calls `POSIX::_exit(0)` before its tests are done fails. On
Windows, `POSIX::_exit` in a forked child ends the whole script, so the target
fails there unless the script had already passed. End the child with `exit`
instead.

A script that ends in `exec` gets the result of the program it starts, but fails
when a test failed before the `exec`.

Load the framework with `use` in the script itself. In these cases the target
passes although a test failed:

- A test fails inside a subtest, and the script ends in `exec` before the
  subtest is done.
- A test fails inside a subtest in a forked child, and the child is killed or
  ends in `exec` before the subtest is done.
- A child loads the framework itself, and then is killed or ends in `exec`.
- The script loads the framework with `require` and ends in `exec`, or a child
  that it starts with `open '-|'` is killed or ends in `exec`.

## Coverage

`dx coverage` runs each `perl_test` with a statement collector that loads in
every Perl the test starts. It writes LCOV for the instrumented sources to
`$COVERAGE_DIR`. You do not need Devel::Cover.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms.

rules_perl has no toolchain for other platforms. The rules mark their
targets incompatible there, so a build fails instead of running the host
Perl. Unix launchers start through a bash script.
