# `dx generate`

Use `dx generate` to keep your `BUILD` files in step with your source code.

A `BUILD` file sits in each package directory and declares its targets: the libraries, binaries and tests Bazel builds. `dx generate` runs Gazelle, a tool that reads your source files and their imports and writes those declarations for you. Without `--apply` it only checks.

## Examples

Check the whole repository. Stale `BUILD` files fail the run:

```sh
dx generate
```

Write the updated `BUILD` files under `pkg/`:

```sh
dx generate --apply //pkg/...
```

Update only the directories of files you changed:

```sh
dx generate --apply svc/
```

Add a `BUILD` file for a new source file:

```sh
dx generate --apply svc/new.py
```

Check the current directory tree and print the edits as a patch:

```sh
dx generate --here --diff
```

Stream JSON events, or pass options to Bazel after `--`:

```sh
dx generate --output json //pkg/...
dx generate --apply -- --jobs=4
```

## Usage

```text
dx generate [--apply] [--here] [--diff] [scope ...] [-- bazel-options ...]
```

## Flags

| Flag                             | What it does                                                                                                             |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `--apply`                        | Write the updated `BUILD` files. Without it, stale files fail the run.                                                   |
| `--diff`                         | Print one unified patch per stale file, or per file `--apply` wrote or refused. Cannot be combined with `--output json`. |
| `--here`                         | Use the current directory tree.                                                                                          |
| `-o, --output text\|json`        | Choose the output format. Default `text`.                                                                                |
| `--workspace <dir>`              | Run in this workspace.                                                                                                   |
| `-q, --quiet`                    | Hide summaries.                                                                                                          |
| `-v, --verbose`                  | Show more logs.                                                                                                          |
| `--color auto\|always\|never`    | Set color output.                                                                                                        |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                                               |

Arguments after `--` go to Bazel unchanged, also in the Bazel runs of the lock steps.

`--apply` runs generation again until nothing changes, so one command is enough. If the files still change after several runs, it fails with `not_converged` and names them.

A check that found nothing to change does not run again until a workspace file, a Bazel or dx setting, an environment variable or the `bazel` or `dx` binary changes. It also runs again when a host file or directory changes that Bazel recorded for a repository rule or a module extension. When `DX_DOWNLOADER_CONFIG`, `SSL_CERT_FILE` or `NETRC` holds a relative path, every check runs.

## Scopes

A scope says which directories to generate. It is one of:

- a label in your own repository, such as `//pkg:lib`. A label names one target: the package directory `pkg`, then the target name `lib`. It generates that package alone. Labels of other repositories, such as `@dep//pkg:lib`, are usage errors.
- a pattern, such as `//pkg/...` for everything under `pkg/`.
- a workspace-relative file or directory. A file maps to its own directory alone, a directory to the tree under it. A new file or a directory with no `BUILD` file works.

With no scope, `dx generate` covers the whole repository (`//...`). `--here` uses the current directory tree instead (`//<dir>/...`, or `//...` at the root).

## Output

Text starts with `Running generate for <scope>`. `--quiet` hides it. Then it prints `Created <path>` or `Modified <path>` per file, sorted by path. Without `--apply`, these are the stale files. Files dx did not write go to stderr as `Not applied: <path> (<reason>)`.

Each ignored import prints `Ignored import '<import>' in <path> [<language>]: ...`.

Each binary, and each Lua, Perl or PHP test, that gets no target because its name is taken prints one line: `<source> gets no <kind> "<name>": ...`. The line names the other target and says what to rename. `and is in no other target` means that nothing builds the source until you do.

A JavaScript file beside a TypeScript file that compiles to the same file name, such as `a.js` beside `a.ts`, and a `.tsx` file beside a `.ts` file, such as `a.tsx` beside `a.ts`, get no target and dx prints `<path> gets no <kind>: <TypeScript file> compiles to that file; rename or delete one of them`. If dx wrote a target for that file before, dx deletes it.

Each binary that generate keeps although its main file is gone prints one line: `<kind> "<name>" in <path> is broken: main file <file> does not exist; fix or delete the target`. When all of several `srcs` are gone, the line lists them. For a `julia_binary` whose `srcs` list a deleted file that the program still includes, the line says `<source> includes <file>, which does not exist`. The target does not build until you point it at a file that exists or delete it. A `zig_library` you edited whose main file is now a program prints `zig_library "<name>" in <path> stays: main file <file> is now a program, and dx did not write the target as it is; delete the target if nothing needs it`.

Each binary that generate deletes prints one line when its `deps` would be lost, or its `data` for a `javascript_binary`: `<kind> "<name>" is deleted from <path>, and no program generated there has its deps <deps>; add them to the new target if it needs them`. It lists only the `deps` that no generated program in the package has, itself or through a target in the package. A library that generate adds to every program of the package, and the `deps` of that library, do not count as lost.

Each target with your own name that has a dependency problem prints one line, and so does each dependency that dx leaves out because it closes a cycle. See [Targets you name yourself](#targets-you-name-yourself).

Each file that dx knows but puts in no target prints one line with the reason, such as `<file> is in no target: ...` for a Dart helper that no test imports.

dx creates no `BUILD` file in a directory whose files a target in a parent package lists, and none at or below the `source_dir` of a target. One line gives the count: `No BUILD file created in <count> directories: ...`. Use `--output json` to see each directory.

dx creates no target for a file that only a rule of another project lists, such as `go_library` from `@rules_go`. One line gives the count: `Not checked: <count> files in rules of other projects. To check a file, ...`. Use `--output json` to see each file and its target. To let dx check the file, list it in a target loaded from `@rules_dx`. Or delete the other project's target and run `dx generate --apply`.

When several of your targets build the same file, dx keeps them all. If a new target must use one of them, dx takes the one with the name it would write itself. When none has that name, it stops and prints `<file> is in <kind> targets <names>, and none is named <name>`. Keep the file in one target, or give one that name.

When dx cannot read which sources a dx target builds, such as `srcs = my_function()`, it prints `<path of the BUILD file>: dx cannot read which sources <kind> "<name>" builds; write them as ...`, and `dx generate` and `dx check` exit `1`. Write the sources as a list, a constant, a `glob` or a `select`. If only code can name them, such as generated files, put that code in the `srcs` of a `filegroup` and list the `filegroup`. `dx generate --apply` prints the line but does not fail for it. dx does not judge a target in a package with `# gazelle:ignore`.

When a macro or rule that dx cannot read names a file, dx prints `<file>: dx cannot read which sources <kind> "<name>" builds. Write them as ...`, and creates no target for the file. This does not change the exit code. To let dx read the target, write the sources as above, or call the rule of the macro directly.

When a file names a JSON Schema that dx cannot list in the package of the schema, dx puts the file in no target and prints `<path> names the schema <label>, but dx cannot list that schema in its package; ...`. Run `dx generate` on the package of the schema too. If Git, Bazel or dx ignores the schema, list the file in a target with that label in `schemas`.

A `# gazelle:resolve` or `resolve_regexp` line that no longer does anything prints ``<path>:<line>: `<line text>` does nothing; delete the line``. An `exclude` or `ignore` line prints ``<path>:<line>: `<line text>` does nothing in this checkout``. See [Unused directives](#unused-directives).

With `--output json`:

- `command_started` has `mode` `check`, or `default` with `--apply`.
- One `change` per file has `path`, `kind` (`create` or `modify`), `edit_count`, and `effect` (`proposed`, `applied` or `refused`). A refused change has a `reason`.
- Each ignored import emits an `info` notice `ignored_import` with `path`, `language` and `import`.
- Each directory without a `BUILD` file because a parent package lists its files emits an `info` notice `ancestor_owned` with `path`. `message` names the target.
- Each binary, and each shell, Lua, Perl or PHP test, that gets no target because its name is taken, and each JavaScript or `.tsx` file whose output a TypeScript file beside it also writes, emits an `info` notice `name_taken` with `path` and `language`. `message` holds the same text.
- Each binary that generate keeps although its main file, or a file that its Julia program includes, is gone, and each `zig_library` that stays although its main file is now a program, emits an `info` notice `missing_main` with the `path` of the `BUILD` file. `message` holds the same text.
- Each deleted binary whose `deps` no generated program has emits an `info` notice `lost_deps` with the `path` of the `BUILD` file. `message` holds the same text.
- Each unneeded dependency, and each import dx cannot place, in a [target you name yourself](#targets-you-name-yourself), and each dependency dx leaves out because it closes a cycle, emits an `info` notice `dep_notice` with the `path` of the `BUILD` file. `message` holds the same text. An import dx cannot place also has `fix`, and an unresolved one `language` and `import`, as in the `generation_failed` error below. `dx init --apply` reports every import dx cannot place this way.
- Each file that dx knows but puts in no target emits an `info` notice `skipped_file` with the `path` of the file. `message` holds the same text.
- Each file that only a rule of another project lists emits an `info` notice `third_party_file` with the `path` of the file. `message` names the target and says how to get the file checked.
- Each dx target that dx cannot read the sources of emits a `warning` notice `unreadable_sources` with the `path` of the `BUILD` file. Each file that a macro or rule dx cannot read names emits it with severity `info` and the `path` of the file. `message` holds the same text.
- Each file that names a JSON Schema that dx cannot list in its package emits an `info` notice `foreign_schema` with the `path` of the file. `message` holds the same text.
- Each [unused directive](#unused-directives) emits a notice `unused_directive` with `path`. The severity is `warning` when the line fails the run, else `info`. `message` holds the line number and the text of the line.
- A Bazel failure emits `bazel_failed`.
- A language extension failure emits one `generation_failed` error per entry, with `language`. An unresolved or ambiguous import also has `kind` (`unresolved_import` or `ambiguous_import`), `import`, and `fix` with the `path` of the `BUILD` file and the `directive` to add. `message` holds the same text.
- `command_finished` has `results_complete`, `exit_code` and `changes` counts.

Reports: none.

## Unused directives

A run over the whole repository names each `# gazelle:resolve`, `resolve_regexp`, `exclude` or `ignore` line that no longer does anything. dx does not delete the line. With `--apply`, the line number is the one from before dx wrote the file.

| Line                        | Named when                                                                                                                                                                           |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `resolve`, `resolve_regexp` | No import uses it: none matches, or another line wins for each that does. A Rust line is also named when its import matches, but `Cargo.toml` or a local module already provides it. |
| `exclude`                   | It matches no file, directory or declared output, or an earlier `exclude` matches them all.                                                                                          |
| `ignore`                    | The directory, with its subdirectories that have no `BUILD` file, holds only `BUILD` and `.bzl` files, and the `BUILD` file has no rule that dx manages and no declared output.      |

An unused `resolve` or `resolve_regexp` line fails `dx generate` and `dx check` with exit `1` when its package, or one below it, has a dx target of a language that the line names. Delete the line. `dx generate --apply` names the line but does not fail for it. Other unused lines do not change the exit code.

`exclude` and `ignore` lines act on files. Before you delete one, check that nobody has those files in another checkout.

dx does not name:

- any line, when you give a scope smaller than `//...` or a language extension fails.
- `resolve` and `resolve_regexp` lines of a language dx does not generate.
- a Rust `resolve` or `resolve_regexp` line that no import uses, but that changes which crate another import gets.
- lines in the `BUILD` files at or above a directory that your configuration leaves out of the default scope.
- `exclude` lines in or above a directory with `# gazelle:generation_mode update_only`.
- `exclude` lines with a wildcard or braces, such as `*.js`.
- `exclude` and `ignore` lines for a path that Git ignores, or when Git fails. A fresh clone without `.venv` does not name `# gazelle:exclude .venv`.
- lines that come from a `# gazelle:directive_file`.

## Exit codes

| Code         | Meaning                                                                                                                                                                                                                                                                                                                                                               |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                                                                                                                                                                                                                                                                                              |
| `1`          | Stale files, an [unused `resolve` line](#unused-directives), a dx target whose sources dx cannot read, or a `MODULE.bazel` or lock file that needs wiring (check). A wiring or lock step, or one of the `generate_targets`, that failed. A file `--apply` did not write (`--apply`). Also incomplete results, `invalid_result`, a generation error, or `diff_failed`. |
| `2`          | Usage or scope error.                                                                                                                                                                                                                                                                                                                                                 |
| `36`         | dx could not create its temporary or profile directory.                                                                                                                                                                                                                                                                                                               |
| Bazel's code | Bazel failed.                                                                                                                                                                                                                                                                                                                                                         |

## Add a dependency

Add the package to your manifest, such as `Cargo.toml`, `pyproject.toml` or `package.json`, then run:

```sh
dx generate --apply
```

That also updates the locks, and writes the `<set>.license`, `<set>.security` and `<set>.update` targets of each [dependency set](dependency-sets.md):

- Each `<ecosystem>.lock.json`, `pubspec.lock` and `maven_install.json` that dx writes is brought in step with its manifest. A lock that already matches needs no download.
- When a file that a `<ecosystem>.lock.json` is made from has merge conflict markers, the lock step fails and names the file and the line. Resolve the conflict, then run it again.
- A `<ecosystem>.lock.json` that has conflict markers or cannot be read as a lock fails the same way, so the locked versions are not lost. Restore it, or delete it to resolve every package again.
- A `pubspec.lock` or `maven_install.json` that another tool wrote, such as `dart pub get`, counts as stale until one `dx generate --apply`. A `maven_install.json` that rules_jvm_external pins, with `__INPUT_ARTIFACTS_HASH`, is skipped.
- A lock step that cannot run on your platform is skipped with a `not written` note. Run it on a platform it supports.

For every scope, dx also checks `MODULE.bazel.lock`:

- A stale `MODULE.bazel.lock` prints `dx: MODULE.bazel.lock is stale: bazel mod tidy --diff --lockfile_mode=error exited <code>; run dx generate --apply` and exits `1`.
- At the workspace root, a `MODULE.bazel` that `bazel mod tidy` would rewrite also exits `1`.
- `--apply` refreshes the lock, and at the workspace root also tidies `MODULE.bazel`. Without it, both files are left as they were.
- `--apply` stops before it runs Bazel when a `--registry` is not the repository's own. See [Registries](update.md#registries).
- The `bazel mod` runs get the `--config`, repository, remote cache, remote downloader and credential options you pass after `--`.

For a manifest at the workspace root, `dx generate --apply` can also write the first lock and add the hub to `MODULE.bazel`. A hub is one Bazel repository that holds a target for every locked package. What it does depends on the manifest:

| Manifest at the root          | Lock                                 | Hub                       |
| ----------------------------- | ------------------------------------ | ------------------------- |
| `Cargo.toml`                  | `Cargo.lock`                         | `@crates`                 |
| `pyproject.toml`              | `uv.lock`                            | `@pypi`                   |
| `package.json`                | `pnpm-lock.yaml`                     | `@npm`                    |
| `gradle/libs.versions.toml`   | `maven_install.json`                 | `@maven`                  |
| `composer.json`               | `composer.lock.json`                 | `@composer`               |
| `dub.json`                    | `dub.lock.json`                      | `@dub`                    |
| `mix.exs`                     | `hex.lock.json`                      | `@hex`                    |
| `*.rockspec`                  | `luarocks.lock.json`                 | `@rocks`                  |
| `pubspec.yaml`                | `pubspec.lock`                       | `@pub_deps`               |
| `build.zig.zon`               | `zig.lock.json`                      | `@zig`                    |
| `fpm.toml`                    | `fpm.lock.json`                      | `@fpm`                    |
| `PSGallery.requirements.psd1` | `powershell.lock.json`               | `@psgallery`              |
| `cabal.project`               | `cabal.lock.json`                    | `@hackage`                |
| `*.opam`                      | `opam.lock.json`                     | `@opam`                   |
| `Gemfile`                     | `ruby.lock.json`                     | `@gems`                   |
| `Package.swift`               | `swiftpm.lock.json`                  | `@swiftpkg`               |
| `Directory.Packages.props`    | `nuget.lock.json`                    | `@nuget`                  |
| `Project.toml`                | `Manifest.bazel.json`                | `@julia`                  |
| `*.tf`                        | `terraform.lock.json`                | `@dx_terraform_providers` |
| `go.mod`                      | `go.sum`, which `go mod tidy` writes | one repository per module |

- `package.json` gets a lock only when it declares a dependency and `packageManager` is `pnpm@<version>`, or when `pnpm-workspace.yaml` exists. A lock of npm, Yarn or Bun beside it stops that; [`dx init --apply`](init.md#npm-yarn-and-bun-locks) imports those. When a `package.json` with dependencies gets no lock, dx prints a note that names it and the step to take.
- A `pyproject.toml` that uses Poetry or PDM gets no lock. [`dx init --apply`](init.md#import) moves such a project to the standard form.
- `hex.lock.json` is made from `mix.lock`. A `mix.exs` that lists a package and has no `mix.lock` gets one from the pinned mix. When `mix.lock` has an entry that is not from `hexpm`, such as a `:git` dependency, dx prints a note that names it, writes no lock and does not fail. When `MODULE.bazel` already uses the `hex` extension, for example for a lock in another directory, dx writes no lock at the root.
- For any other manifest, and for a `cpanfile` without a `cpanfile.snapshot`, declare the lock in `MODULE.bazel` first, as the [page of your language](https://devhusdk.github.io/rules_dx/) shows. The next `dx generate --apply` writes the lock.
- `build.zig.zon`, `fpm.toml`, `PSGallery.requirements.psd1`, `Project.toml` and `*.opam` files get a lock only when they list a package. The OCaml compiler and dune do not count as one.
- When `MODULE.bazel` already uses the extension of `build.zig.zon`, `fpm.toml`, `PSGallery.requirements.psd1`, `Project.toml`, `cabal.project` or the `*.opam` files, for example for a lock in another directory, dx writes no lock at the root.
- A `swiftpm.lock.json`, `hex.lock.json`, `cabal.lock.json`, `opam.lock.json`, `cpan.lock.json`, `ruby.lock.json` or `Manifest.bazel.json` that already sits at the root beside its manifest gets its hub without that step.
- A `pyproject.toml` or `package.json` in another directory gets its first lock by the same rules, beside the manifest. A `Cargo.toml` there gets one when it lists workspace members or a crate that is not a `path` dependency. A member of a Cargo, uv or pnpm workspace gets none, because it uses the lock of the workspace. When dx can't read such a manifest, it prints why and goes on.
- In another directory, `Cargo.lock`, `uv.lock`, `pnpm-lock.yaml` and `pubspec.lock` files that exist get a hub too. Declare every other lock yourself.
- The `pubspec.lock` at the root gets the hub `@pub_deps`, or the first one when the root has no `pubspec.yaml`. Each other one gets a hub named after its directory, such as `@pub_deps_example` for `example`. The tag lists each package that the lock takes from a `path` in your repository under `resolve`, with the target that `dx generate` writes for it.
- When `MODULE.bazel` wires a `pnpm-lock.yaml`, dx also adds the `pnpm` extension there if it is missing. `dx add` and `dx update` run that pnpm.
- A wired `pnpm-lock.yaml` needs `allowBuilds` in the `pnpm-workspace.yaml` beside it. When neither that file nor `package.json` sets it, dx adds `allowBuilds: {}` and keeps your other lines.
- When a wired `pnpm-lock.yaml` has no entry for a package that `package.json` declares, `dx generate --apply` runs `pnpm install --lockfile-only` to add it. Without `--apply`, dx prints `dx: pnpm-lock.yaml has no entry for <packages>; run dx generate --apply` and exits `1`. A package that the lock leaves out on purpose, such as one with a `'-'` override, does not count.
- dx skips directories named `testdata`, `fixtures`, `fixture`, `target` or `node_modules`, or whose name starts with `.` or `bazel-`, directories you exclude with `# gazelle:exclude`, and other Bazel modules.
- A `go.mod` in another directory is wired when a `.go` file in or below that directory has it as its nearest `go.mod`. It gets its own `use_extension` with `isolate = True`, so two directories can have different versions of one module. The repository of a module it requires is named after the directory, such as `@com_github_pkg_errors_app` for `app`. When a name is taken, dx adds a number.
- dx leaves such a `go.mod` alone and prints why when its `go.sum` is missing or when no `.bazelrc` line sets `--experimental_isolated_extension_usages`. The preset of `dx init --apply` sets it.
- When a `go.work` uses a `go.mod`, dx wires the `go.work` instead, once for all its modules. Imports between those modules resolve to the targets in your repository. When two of the modules require different versions of a package, all of them get the highest one, as in Go. dx prints why when it can't wire a `go.work`, such as when a `use` line leaves its directory. `dx update` does not update the packages of a `go.work`: run `go get` in the module, then `go work sync`.
- The Cargo, npm or Python hub of another directory is named after it, such as `@crates_tools` for `tools`, `@npm_apps_web` for `apps/web` or `@pypi_svc` for `svc`. So two directories can have different versions of one package. When that name is taken, dx adds a number, such as `@crates_tools_2`.
- Cargo reads one `Cargo.lock` for a whole workspace. When a directory with a `Cargo.lock` belongs to a workspace above it, dx adds no hub for it and prints which workspace covers it.
- A stanza you wrote is left alone.
- When `MODULE.bazel` already has another repository with the name in the Hub column, dx adds no hub and prints which name is taken. Remove or rename that repository, then run `dx generate --apply` again.
- When a `BUILD` file loads `java_proto_library` and the Maven lock has `com.google.protobuf:protobuf-java`, dx adds a `maven.override` that points it at `@protobuf//java/core`. Generated classes and your libraries then share one protobuf runtime. A `maven.override` you wrote for it is left alone.
- Without `--apply`, dx prints what it would create or add, such as `dx: would create <lock>; run dx generate --apply`, and exits `1`.
- Each wiring step is also a `notice` in JSON, with code `wiring`, `wiring_pending`, or `wiring_failed`.

[`dx add`](add.md) adds a dependency.

When the root `Cargo.toml` has a `[workspace]`, `dx generate --apply` keeps its `members` in step with the crates in the repo:

- It adds each directory whose `Cargo.toml` has a `[package]` and that is not a member yet. A member glob and a path dependency of a member count as members.
- It drops a member whose `Cargo.toml` is gone, also from `default-members`. Globs stay as they are.
- It then runs `cargo update --workspace` when `Cargo.lock` is not empty, so the lock matches. When that fails, `Cargo.toml` is left as it was.
- It also runs `cargo update --workspace` when `Cargo.lock` lacks a member or still has a dropped one, for example after an interrupted run.
- It leaves out a crate with its own `[workspace]` or a `package.workspace` key, a crate below another workspace or Bazel module, a vendored crate (one with a `.cargo-checksum.json`), and a crate under the workspace `exclude`, a `# gazelle:exclude` or `ignore_directories` in `REPO.bazel`. It also skips directories named `testdata`, `fixtures`, `fixture`, `examples`, `target` or `node_modules`, or whose name starts with `.` or `bazel-`. List such a crate yourself.

Without `--apply`, dx prints `dx: Cargo.toml members are out of date: <changes>; run dx generate --apply` or `dx: Cargo.lock is out of step with the Cargo workspace members; run dx generate --apply` and exits `1`.

`dx generate --apply` also writes an empty `BUILD.bazel` in each package of a `crate.from_cargo` workspace, and in each folder whose lock or manifest a label such as `//api:uv.lock` in `MODULE.bazel` names, that has no `BUILD` file. Without `--apply`, dx prints `dx: would create <package>/BUILD.bazel; run dx generate --apply` and exits `1`.

## Targets you name yourself

You can split a library, or give a target another name than the one dx would choose. dx keeps your names and your `srcs`, and keeps `deps` in step with the imports. For example, split a Kotlin package in two:

```starlark
load("@rules_dx//kotlin:defs.bzl", "kotlin_library")

kotlin_library(
    name = "model",
    srcs = ["Model.kt"],
)

kotlin_library(
    name = "ui",
    srcs = ["App.kt"],
)
```

When `App.kt` imports a class from `Model.kt`, `dx generate --apply` adds `deps = [":model"]` to `ui`.

- A new file that no target lists goes to the library with the name dx would choose. dx creates that library when you have none.
- When a target from `@rules_dx` that is no library or test, such as a `typescript_bench`, has that name and lists the file, dx keeps it and writes no library or test for the file.
- When you delete a file, dx removes it from the `srcs` of a library or test. An entry marked `# keep` stays.
- A dependency that no source imports is reported, not removed: `<kind> "<name>" in <path> lists <deps> in deps, and none of its sources imports it; ...`. [`dx check --apply`](check.md) removes it. To keep it, for example because the program needs it only at run time, put `# keep` on its line.
- A dependency on a folder of your repository that no longer exists is removed, unless its line has `# keep`.
- dx reports a dependency only when it can tell what that target provides. A package from a lock file is never reported.
- dx reports no dependency of a target when it cannot read all its sources, for example when `srcs` lists a target that generates files. The same holds when another attribute that dx does not read may name a source, such as `textual_hdrs`. JavaScript, TypeScript, Ansible, Dart, Elixir, Erlang, Julia, Lua, OCaml, Perl, PHP and PowerShell also report none when a source picks what it loads at run time, such as `require(name)`.
- Rust: a macro can use a crate that no source names. When a target uses a `rust_proc_macro` of your repository, dx reports none of its dependencies. When it uses a `rust_library` of your repository with `#[macro_export]` and the sources of that library name a dependency, dx reports that dependency, but `dx check --apply` keeps it. The same holds for every dependency that no source imports when dx cannot read all sources of a `rust_library` that the target uses, for example when a target generates them. dx does not look for macros in crates from a lock file.
- An import that another attribute gives to the compiler is not added to `deps`: `implementation_deps` in C and C++, `associates` in Kotlin, `private_deps` in Swift, `exports` and `narrowed_deps` in Haskell. `runtime_deps` and `data` never count. An `alias` of a target counts as that target.
- dx never adds a dependency that closes a cycle. It prints `<target> needs <dep>, but <dep> already depends on <target>, so dx did not add it: ...`. Put the sources of both in one target, or move what both need to a third. This also holds for targets that dx named.
- An import that dx cannot place prints a line that says how to fix it, and the run goes on. In a target that dx named, the same import stops the run.
- `srcs` and `deps` can use `glob()` and `select()`. dx adds a dependency next to a `select()` and never changes what is in it. When dx cannot read part of `deps`, it changes nothing in it.
- dx changes only targets loaded from `@rules_dx`. A rule of another project stays as you wrote it.
- Ansible: a new file joins the target named `ansible`, also when an `ansible_library` you wrote lists the playbook that includes it.
- Go: a new source file joins the `go_library` that already lists the other files of the folder. A new test file joins the `<directory>_test` target.
- Go: dx cannot lay out a folder that has more than one package, a file that imports `C`, or tests without other sources. When your own targets list every Go file of such a folder, dx only keeps their dependencies in step. Otherwise the run fails.
- JavaScript and TypeScript: a new source file gets a target of its own, also when a library you wrote lists the other files of the folder. In a `javascript_test` and a `javascript_binary`, dx adds what the sources import to `data` and never reports an entry there, because `data` also lists what the program reads.
- Julia: a new file joins the target whose source includes it. When a library you wrote lists `src/<name>.jl`, the other new files of `src` and `ext` join it, and dx sets its `entry` if you did not. The same holds for a test that lists `test/runtests.jl`.
- Lua: dx updates the libraries and tests you wrote. It leaves `lua_binary` as you wrote it.
- PHP: dx updates the libraries, tests and programs you wrote. It adds the files they read with a path after `__DIR__` to `data`, and never changes a `data` that uses `glob()`.
- Dart: a file outside `lib/` that your library, program or test imports and that no library lists joins its `srcs`. A file in `lib/` becomes a dependency.
- OCaml: dx updates the `ocaml_module`, `ocaml_binary` and `ocaml_test` targets you wrote. A new `.ml` file always gets a target of its own, because each target has one file. dx sets `sig` when you add the `.mli` file and removes it when you delete that file. It leaves `ocaml_bench` and `ocaml_fuzz_test` as you wrote them.
- PowerShell: when one library you wrote lists the modules of the folder, a new module joins it. With more than one, a new module goes to the library with the name dx would choose. A script that a module dot-sources joins the library of that module. If another library lists the script, dx prints a line that names the dependency to add. A module also counts as used when a source has the name of a command it defines.
- JavaScript and TypeScript: dx writes tests for Jest, Vitest and `node:test`. An import of `node:test`, `vitest` or `@jest/globals` picks the runner of a test file. Otherwise the nearest `package.json` picks it. If dx wrote a Jest test for the file before, dx changes that test. A test in which you set `runner` or a Jest option keeps it. A `node:test` test needs no Jest packages. For a TypeScript file that imports `node:test`, `vitest` or `vite`, dx adds `@types/node` to `deps` when `package.json` lists it. For a package with its types in `@types`, dx also looks in the `package.json` of the folders above.
- JavaScript and TypeScript: `vscode` comes from the editor, so a VS Code extension needs only `@types/vscode` in `package.json`. dx adds that package to the `deps` of a TypeScript file that imports `vscode`.
- JavaScript and TypeScript: a file can import its own package by name, as in Node, when the nearest `package.json` has that `name` and an `exports` entry for the import. dx adds the target of the source file, and the `package_json` target, to the dependencies.
- JavaScript and TypeScript: a test file that none of these can run gets no test, for example because it imports `bun:test` or because `package.json` lists no runner. dx prints one line that says what to change and generates the rest of the package.
- To stop dx from changing a target at all, put `# keep` above it.

## Your own generated files

When a target of yours writes files you commit, such as a `write_source_files` target, list it in `MODULE.bazel`:

```starlark
dx.settings(generate_targets = ["//tools:update"])
```

`dx generate --apply` then runs `bazel run` on each target, in order, after it wrote the `BUILD` files. `dx check --apply` does the same.

- The targets run only when the scope reaches the workspace root, such as the default scope. `dx generate --apply svc/` runs none.
- Without `--apply`, none runs. The tests of a `write_source_files` target report a stale file.
- dx shows what a target printed only when the target fails, or when you run dx in a terminal.
- When a target fails, dx prints `dx: generate_targets: <label> exited <code>`, runs the next one, and exits `1`.
- When a target is incompatible with your platform, dx prints `dx: generate_targets: <label> not run: it is incompatible with this platform` and goes on.
- When a target reads a file that another target writes, list the other target first.
- When a language extension fails, none runs.

## Patches from rules_dx

Some modules rules_dx depends on need a fix their newest release lacks. `dx generate --apply` and `dx init --apply` give your build the same patches rules_dx tests with. Without them Bazel fails to load rules_dx, for example with `unknown attribute 'target_settings' provided`. The commands do this:

- They copy each patch into `third_party/rules_dx/`, next to a `BUILD.bazel` that exports it and a `.gitattributes`. That file keeps the patch bytes as they are and marks the directory as generated, so GitHub collapses it in pull request diffs. GitLab does so too when the repo has a `.gitlab-ci.yml`.
- They write `third_party/rules_dx/rules_dx.MODULE.bazel` with one `single_version_override` per module your `MODULE.bazel` depends on. Each pins the module to the version rules_dx tests and applies the patches.
- They add `include("//third_party/rules_dx:rules_dx.MODULE.bazel")` after the rules_dx `bazel_dep` in `MODULE.bazel`. When that `bazel_dep` has `dev_dependency = True`, the `include` gets it too, so Bazel skips it when another module depends on yours. If you add or remove `dev_dependency` later, the next `dx generate --apply` updates the `include`.

`dx upgrade --apply` writes the patches of the new rules_dx. When a module's release has the fix, its patch and override go away, and the directory and the `include` go away with the last one. `dx update` leaves these overrides alone. `dx check` fails while `third_party/rules_dx` or the `include` differ from what the installed rules_dx gives; run `dx generate --apply`.

Your own overrides win:

- A `single_version_override` you wrote at the same version gets the rules_dx patches added to its `patches`.
- An override at another version, an `archive_override`, `git_override` or `local_path_override`, or a `bazel_dep` above the tested version keeps your choice, and dx warns that the rules_dx patches for that module do not apply.

dx owns `third_party/rules_dx/` and deletes any other file in it. To keep a module unpatched, override it yourself.

## The `.dx` tree

Every dx command except `init`, `status` and `upgrade` first brings `.dx` in step with the `dx` tags in `MODULE.bazel`. It writes:

- The `.dx/bazelrc` preset, with the languages of the tree and of the `dx.tools` tags.
- `.dx/.gitattributes`, which marks both files dx writes in `.dx` as generated in the same way. Commit it with the preset.
- The tool bases under `.cache/dx/config/`.

Only the language families whose files are in the tree are wired. dx deletes every other file under `.dx`.

- A `.dx` file that a root tool config still names is kept, with `dx: warning: <file> references <path>, which dx does not render; kept it`.
- A named path that does not exist prints `dx: warning: <file> references <path>, which does not exist`.
- It looks at the tree each time, so the next command wires a language you add later. A file that already has the right content is not written again.
- When the sync fails, the command prints `dx: warning: .dx not refreshed: <error>` and runs anyway.

## Directives

Set directives as `# gazelle:<name> <value>` comments in a `BUILD` file. They apply to the directory and below. A `dx_` directive that dx does not know fails generation.

| Directive                                      | What it does                                                                                                                                                                                                                              |
| ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dx_ignore_import <language> <import>`         | Skip one import. Fails when nothing matches, the language is unknown, or the value is malformed.                                                                                                                                          |
| `resolve <language> <import> <label>`          | Map one import to an exact label.                                                                                                                                                                                                         |
| `dx_external <ecosystem> <path\|off> [<repo>]` | Choose the manifest or lockfile that third-party imports resolve through, when `MODULE.bazel` leaves a choice.                                                                                                                            |
| `dx_rust_crates_hub <repo>`                    | Choose the crate hub when several `from_cargo` tags in `MODULE.bazel` name the same Cargo workspace. With one tag, Gazelle finds the hub itself. `MODULE.bazel` must import the hub with `use_repo` when the package uses crates from it. |
| `dx_cuda_gpu_archs <spec> <spec>...`           | Set `gpu_archs` of a generated `cuda_library` or `cuda_binary`. Required for `.cu` and `.cuh` files.                                                                                                                                      |
| `dx_fixture_testonly true\|false`              | Mark generated libraries, and C, C++, D and Java binaries, under a `tests/`, `fixtures/` or `testdata/` directory `testonly`. Off by default. Inherited by child packages.                                                                |
| `lang <languages>`                             | Must list `dx_dispatch`, for example `go,dx_dispatch`.                                                                                                                                                                                    |

When `.dx/bazelrc` from `dx generate` names the families, `@rules_dx` binds every `ruff.toml` in the repo, so Gazelle writes no `ruff_config` target and no `aspect_hints` for them.

`dx_ignore_import` takes every language `dx generate` writes rules for, including schema languages such as `protobuf` and `avro`. An unknown language fails, and the error lists the accepted ones.

Most repositories need no `dx_external`. Gazelle reads the lockfile and the hub name from the extension tags in `MODULE.bazel` and the files it includes, such as `lock_file` and `name` of `maven.install`. The lockfile can have any name and be in any directory.

- An import comes from the lockfiles in the nearest directory at or above the package. When they do not have it, the run fails and names a lockfile that does. Add the package with `dx add`. When no lockfile is at or above the package, Gazelle searches all the hubs the tags name.
- A Scala import of a Java class goes to your own Java target that has the class, before the lockfile.
- For Java, Kotlin and Scala, when no lockfile is at or above the package, the default `rules_jvm_external` hub, `maven`, goes before the other hubs. When that hub has no lockfile in your repository and another hub provides the import, the run fails. Set `lock_file` in its `maven.install` tag.
- When two hubs provide an import and neither rule chooses one, the run fails, names both and shows the line to add.
- The hub needs a `use_repo` entry. Gazelle writes the name you give it there.
- The run also fails when a package has an import to look up and the nearest lockfile with a default name is one that no tag names. Name it in a tag, or choose a lockfile with `dx_external`. This does not apply to `go.mod`.
- The run fails when a hub has two lockfiles, except with `uv.project`, or when a lockfile is missing or unreadable.
- Write the lockfile, the hub name, the names in `use_repo` and the arguments of `use_extension` as plain strings. Call the tags on the name you give `use_extension`. The run fails at anything it cannot read.

When no tag names a lockfile for an ecosystem, each file below applies to its own directory and the ones under it. The run fails when one of these files is there but Gazelle cannot read or parse it, for example a link that leads nowhere or a folder with that name. The same goes for a `pnpm-lock.yaml` it cannot read, even with `dx_external npm off`, because Gazelle also uses that lock to decide where `npm_link_all_packages` goes. When tags name npm lockfiles, a `pnpm-lock.yaml` that no tag names gets no `npm_link_all_packages`.

| Ecosystem  | File                                                                                | Default `<repo>`                      |
| ---------- | ----------------------------------------------------------------------------------- | ------------------------------------- |
| `ansible`  | `ansible.lock.json`                                                                 | `ansible_collections`                 |
| `cabal`    | `cabal.lock.json`                                                                   | `hackage`                             |
| `composer` | `composer.lock.json`                                                                | `composer`                            |
| `cpan`     | `cpan.lock.json`                                                                    | `cpan`                                |
| `dub`      | `dub.lock.json`                                                                     | `dub`                                 |
| `go`       | `go.mod`                                                                            | none; the directive takes no `<repo>` |
| `hex`      | `hex.lock.json`                                                                     | `hex`                                 |
| `julia`    | `Manifest.bazel.json`                                                               | `julia`                               |
| `luarocks` | `luarocks.lock.json`                                                                | `rocks`                               |
| `maven`    | `maven_install.json`                                                                | `maven`                               |
| `npm`      | `package.json` at the root, beside a `pnpm-lock.yaml` or in a pnpm workspace member | none; the directive takes no `<repo>` |
| `nuget`    | `nuget.lock.json`                                                                   | `nuget`                               |
| `opam`     | `opam.lock.json`                                                                    | `opam`                                |
| `pub`      | `pubspec.lock`                                                                      | `pub_deps`                            |
| `python`   | `uv.lock`                                                                           | `pypi`                                |
| `ruby`     | `ruby.lock.json`                                                                    | `gems`                                |
| `swiftpm`  | `swiftpm.lock.json`                                                                 | `swiftpkg`                            |
| `zig`      | `zig.lock.json`                                                                     | `zig`                                 |

A lock below the root, except one of `go`, `maven`, `npm`, `pub` or `python`, has the default `<repo>_<directory>`, with `/` written as `.`, such as `dub_tools.app`.

Use `dx_external` to choose between hubs that provide the same import. Without `<repo>`, the hub name comes from the tag that names the file, and the run fails when the tags leave the hub name open. Repeat the line to use several files. `off` drops an inherited file. When an import is unresolved but such a file in another directory provides it, the error names the `dx_external` line to add. When the package already uses another file, the error names that file, so that you can add the dependency there.

```starlark
# gazelle:dx_external maven third_party/jvm/maven_install.json
# gazelle:dx_ignore_import python requests
# gazelle:resolve python yaml @pypi//pyyaml
```

For `java`, `kotlin`, and `scala`, name the fully qualified import or its package. A bare class name does not match.

```starlark
# gazelle:resolve kotlin com.google.common.collect.ImmutableList @maven//:com_google_guava_guava
```

For `csharp`, name the full namespace, such as `Newtonsoft.Json`.

For `javascript`, `typescript`, `vue`, `svelte`, `astro` and `mdx`, a bare import also resolves through `compilerOptions.paths` and `baseUrl` in the nearest `tsconfig.json` or `jsconfig.json`. An alias to an existing file that is not a module, such as `@/logo.svg` or `@/main.css`, needs no library: dx adds the file to `data`. An alias to a file that does not exist fails.

A `.ts` file can import a `.js` file of the workspace by a relative path or an alias, and a `.js` file can import a `.ts` file. When both languages have a file for the import, dx takes the one in the language of the file that imports it.

A `require` or `import()` inside a `try` that has a `catch` is optional. dx adds the package when it finds it, and reports no error when it does not. The same name imported anywhere else in the file is required.

A `.vue`, `.svelte`, `.astro` or `.mdx` file can import a component of any of these four languages with its extension, and any JavaScript or TypeScript module.

When a `tsconfig.json` extends `astro/tsconfigs/*` or includes `.astro/types.d.ts`, and `package.json` lists `astro`, dx adds `astro/client` to the `types` of the `typescript_config`. Modules such as `astro:content`, `import.meta.env` and `import.meta.glob` then have types without a run of `astro sync`.

When `extends` names a package, such as `astro/tsconfigs/strict`, add the package to `package.json`. For `$app/tsconfig` of SvelteKit, add `@sveltejs/kit`. A config file that `extends` names must exist, unless Git ignores its path because a tool generates it. While `.svelte-kit/tsconfig.json` is not generated yet, `$lib` means `src/lib`, the default of SvelteKit. When another alias comes from a config that is not generated yet, the error names the config to generate.

## Third-party imports

An import resolves in this order:

1. An exact `resolve` mapping.
2. A library in the workspace.
3. A `dx_ignore_import` entry.
4. The lockfiles for the language, from `MODULE.bazel`, the default file names or `dx_external`.
5. Otherwise the run fails with an unresolved import.

When several libraries declare an import, the run fails as ambiguous, unless one of these applies:

- The target provides the import itself. Gazelle then adds no library for it, and removes one that you listed only for that import.
- The target is a test and Gazelle gives it the library of its directory, which is one of them. Gazelle uses that one.
- The language is `scala` and the libraries are the `jvm` and `shared` folders of one project, such as `lib/jvm/src/main`. Gazelle uses both.
- The language is `java` or `kotlin` and the libraries are the source sets of one Kotlin multiplatform module, such as `lib/src/commonMain` and `lib/src/jvmMain`. Gazelle uses the library in `commonMain` and the one for the platform of the target: `android` for a target in `androidMain` or `androidTest`, and otherwise the platform of the libraries in its `deps`, or else `jvm`, or else `android`. A target in `commonMain` of the same module gets only the library in `commonMain`. When Gazelle cannot tell which library is for the platform, this rule does not apply.
- The target already depends on exactly one of the libraries, not counting those that its other imports need. Gazelle keeps that one and adds no other.
- No other rule here applies, the language is `python`, and exactly one of them is in the package of the target. Gazelle uses that one.
- No other rule here applies, the language is `go`, and the nearest `go.mod` directly requires the module of the import. Gazelle uses that module. This does not apply when `go.mod`, `go.work` or a `go.mod` that `go.work` uses takes the module from a folder.
- The target already depends on several of them, and the language is `csharp` or `fsharp`, where several libraries can share a namespace. Gazelle keeps those and adds no other. In every other language the run still fails as ambiguous. The error names the libraries.

When several hubs lock the package of an import, Gazelle takes the hub that the target already depends on, or else the one that the targets in the same `BUILD` file depend on. The run fails as ambiguous when that does not leave exactly one.

To choose a library, map the import to it with `# gazelle:resolve`.

| Language                                                                                  | Resolves through                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `go`                                                                                      | `go.mod` direct requires, as `@<repo>//<package>`. An `// indirect` module fails. A `go_proto_library` for a gRPC service uses the `google.golang.org/grpc` that `go.mod` requires. If you write one by hand, list its packages `grpc`, `codes` and `status` in `deps`. A dependency you wrote on the same package under another `use_repo` name stays, and dx adds no second one. So does a package of another repository that no lockfile provides, when its name is the last part of the import. If several such packages fit, dx takes the one with the longest path that ends the import.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `java`, `kotlin`, `scala`                                                                 | `maven_install.json`, as `@maven//:<group>_<artifact>`. When several artifacts have the package, Gazelle takes the one that has the class. When several have the class, it takes the only one that the version catalog lists. Otherwise, add a `resolve` mapping.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `rust`                                                                                    | `Cargo.toml`. A target that uses every crate in its scope, or a crate from a `[target.*]` table, gets `all_crate_deps`; otherwise it lists the crates it uses as `@<hub>//<package>`. With a path dependency in its scope, the call has `cargo_only = True`, and Gazelle lists the path dependencies by label. `all_crate_deps` also has the path dependencies that are in another Cargo workspace, so a target with one lists its crates instead of the call. When it finds no library for one of them, it lists the package of the folder, or fails if the folder has no `BUILD` file. A path dependency outside the repository fails only when the package imports it. A package without a `Cargo.toml` gets the crates that the members of the Cargo workspace above it depend on. A folder that the workspace lists in `exclude`, and every folder below it, gets none of them. Gazelle reads them from the `cargo_lock` of the `from_cargo` tag. When the members use several versions of a crate, add the one you want to `deps` yourself. A crate that you list in `deps` from another hub stays. A unit test uses the label that its library lists, unless the label in the test has `# keep`. When the hub of a `Cargo.toml` package changes, Gazelle moves the labels from the hub that the `BUILD` file loaded. A label from an old hub stays when the `BUILD` file has no `data.bzl` load from that hub; change it yourself. In a `select`, change them yourself. The run fails when an import needs a crate that you list and the `Cargo.lock` of its hub no longer has. A `rust_proto_library` provides the crate named after its `protobuf_library`, with `-` and `/` as `_`, or the `crate_name` of a `rust_proto_transform` that the `protobuf_library` lists in `data` and that is in the same `BUILD` file. An undeclared `runfiles`, `prost`, `prost_types`, `tonic`, `tokio`, `tokio_stream`, `wasm_bindgen` or `wasm_bindgen_test` resolves to `@rules_dx//rust:<crate>`. |
| `python`                                                                                  | `uv.lock`, as `@pypi//<name>`. Lowercase the name and replace `-`, `_`, `.` with `_`. A package that the target already lists stays when its name starts or ends with the import name, such as `pyyaml` for `yaml`. An optional import adds no package that the `dep_group` of the target lacks. For any other import name, `--apply` finds the one package whose wheel has the module and writes the `resolve` mapping. When packages share a top-level module, such as `google`, it maps a longer name, such as `google.auth`. It reads the file lists of the locked wheels over the network. When several packages have the same module, or the package has no wheel, add the mapping yourself.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `javascript`, `typescript`, `vue`, `svelte`, `astro`, `mdx`                               | `package.json`, as `//<its directory>:node_modules/<package>`. A module that a framework provides needs the package of the framework: `astro` for `astro:content`, `@astrojs/db` for `astro:db`, and `@sveltejs/kit` for `$app/state`, `$env/static/public` and `$service-worker`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `julia`                                                                                   | `Manifest.bazel.json`, as `@<repo>//:<package>`, for the `[deps]` of `Project.toml`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `dart`                                                                                    | `pubspec.lock`, as `@pub_deps//:<package>`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `csharp`, `d`, `elixir`, `erlang`, `fsharp`, `lua`, `perl`, `php`, `ruby`, `swift`, `zig` | The lock of the language in the table above, as `@<repo>//<package>`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `haskell`                                                                                 | `cabal.lock.json`, as `@<repo>//:<package>`. A module that no locked package has, such as `Data.Map`, resolves to the library that GHC ships, as `@rules_dx//haskell/lib:<package>`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `ocaml`                                                                                   | `opam.lock.json`, as `@<repo>//<package>`, for every module that the package makes public, such as `Lwt_list` from `lwt`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `powershell`                                                                              | One `resolve` line per import.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `ansible`                                                                                 | `ansible.lock.json`, as `@<repo>//<namespace.collection>`. See [Ansible imports](#ansible-imports).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |

### Ansible imports

Gazelle reads playbooks and roles, and adds the collections and roles they use to `deps`:

- A full module name, such as `community.general.ufw`, needs its collection. So do a full name in `action`, `local_action`, `with_<name>`, `module_defaults`, `connection`, `become_method` or `strategy`, and each entry of `collections`. When no lock has the collection, add it to `requirements.yml` and run `dx generate --apply`.
- `ansible.builtin` and `ansible.legacy` need nothing.
- A short module name, such as `ufw`, belongs to the one collection that `collections` lists. When `collections` lists none or several, the run fails: write the full name. A module in a `library` or `action_plugins` directory above the file needs nothing.
- A role resolves to the role in the workspace with that name, first in the directories above the playbook. A role listed under `roles` in `requirements.yml` needs nothing.
- A collection in the workspace, found by its `galaxy.yml`, comes before a locked one.
- A full name inside a Jinja expression, such as `{{ x | community.general.json_query('a') }}`, adds its collection only when a lock or the workspace has it.

Gazelle does not find these. Add the dependency to `deps` yourself and mark it with `# keep`:

- A name in a Jinja expression that no lock has, or that is short, such as `json_query`.
- A file, role or module name that contains `{{ }}`.
- A collection that only an inventory file, `ansible.cfg`, a plugin's own code or a file without a YAML extension names.
- Anything in a file encrypted with Ansible Vault.

## Folders that Git ignores

`dx generate` creates no `BUILD` file in a folder that a `.gitignore` in the repository matches, such as `vendor/`, `deps/` or `obj/`. The same holds for a folder whose own `.gitignore` ignores everything in it, as in `.venv`. A committed file does not change this: dx reads only the `.gitignore` files.

A `BUILD` file that is already in such a folder stays, and dx keeps it up to date. To get targets for an ignored folder, add an empty `BUILD.bazel` to it and run `dx generate --apply`. To stop them, delete the `BUILD` file.

## Generated targets by language

When you delete every source of a generated rule, Gazelle removes the rule. A rule you changed stays: one with a comment, or with an attribute or value Gazelle would not write.

A new library is public. When the package's `package()` or the `repo()` in your root `REPO.bazel` sets `default_visibility`, Gazelle writes no `visibility` on it, so your default applies. Schema bindings, npm packages and the targets of `package.json` and `tsconfig.json` are always public. Gazelle never changes a `package()` or `repo()` call.

Gazelle sets these attributes only when the rule lacks them. Set one yourself to keep your value. Gazelle never removes them. A rule marked `# keep` owns the sources in its `srcs`; Gazelle generates no rule for them. A `genrule`, a `filegroup` or `exports_files` does not own the files it lists, so they get a target too.

When a target in another package lists the file in its sources, that target checks it. For a file exported to exactly that package, as in `exports_files(["main.rs"], visibility = ["//tools:__pkg__"])`, Gazelle writes no second target, unless a rule in the file's own package lists it. An export that is public or names `__subpackages__` does not count.

When `deps` uses a constant, as in `deps = COMMON`, Gazelle keeps it and adds only the dependencies it lacks. Gazelle reads a constant only when the same BUILD file assigns it once. For any other constant or call it adds nothing and prints the dependencies to check.

- When another target in the package already has the name of a new binary, generate leaves that target as it is and adds no binary. Every run prints both targets until you rename or delete the target, or rename the file. A Rust binary without a target gets no unit test either. A target that generate removes in the same run does not keep its name. When another language removes it, the binary can take one more run.
- Java and Kotlin: each file whose name ends in `Test`, `Tests` or `TestCase`, such as `GreetTest.java` or `GreetTests.kt`, gets its own test named in snake case, such as `greet_test`. The test runs every top-level test class in the file. A handwritten rule that lists a test source in `srcs` owns it. Mark a dependency no import gives with `# keep`.
- Java and Kotlin: a JUnit Jupiter test gets `runner = "junit_platform"`, and the engine and launcher in `runtime_deps`. `dx generate` adds both to your lock when a library you list brings in Jupiter. A Kotlin test that uses `kotlin.test` runs on the JUnit version in your lock.
- Kotlin: a Kotest spec gets a test when its file name ends in `Spec` or in one of the test names above, such as `GreetSpec.kt`. It gets `runner = "junit_platform"`, with the Kotest runner and the launcher in `runtime_deps`. List `io.kotest:kotest-runner-junit5-jvm` in your version catalog. A `*Spec.kt` file without a Kotest spec joins the library.
- Scala: a test that uses ScalaTest gets no `runner`. A test that uses another framework from your lock, such as MUnit, uTest, ZIO Test or specs2, gets `runner = "sbt"`, and the library that connects the framework to sbt in `runtime_deps`. A JUnit Jupiter test gets `runner = "junit_platform"`.
- Java, Kotlin and Scala: a file whose name starts with `Test`, such as `TestGreet.java`, gets its own test when it holds test methods or extends a test class. Otherwise it joins the library.
- Java, Kotlin and Scala: a test class that another file under the same source root uses joins the library as well, and the tests that use it depend on the library.
- Java, Kotlin and Scala: a file with a test name that holds only abstract classes, interfaces or traits joins the library, so other tests can use it. In Java, a class without test methods whose name starts with `Abstract` counts as abstract.
- Java, Kotlin and Scala: a test file joins the library too when another file of the source set uses a class it declares. Both tests then depend on the library.
- Java, Kotlin and Scala: each folder gets its own library. When folders under a source root, such as `src/main/java`, import each other in a circle, the source root gets one library with all their files, as in Maven and Gradle, and a test there is named after its folder too, such as `shop_cart_test`. A subfolder with its own `BUILD.bazel` file keeps its own targets. To get one library without a circle, list a file of a subfolder in `srcs` of a library in the source root. It stays one library until you delete that `BUILD.bazel` file.
- Java: a source root with a `module-info.java` gets one library with all its files, because Java compiles a module in one go. When the project also has a `src/main/java-templates` folder, as with Maven's templating plugin, `src/main` gets the one library with the files of both. dx doesn't fill in placeholders such as `${project.version}` in the templates. In a source root with tests, `module-info.java` goes in no target: Bazel runs tests on the class path, where Java does not read it.
- Java, Kotlin and Scala: when a folder has Java files and also Kotlin or Scala files, each language gets its own library. The first one has the name of the folder, and the other one ends in its language, such as `greet_kotlin`. A library that already has the name of the folder keeps it. When the files of the two languages use each other, the folder gets one `kotlin_library` or `scala_library` with the Java files too. When a rule you wrote already lists those Java files, dx adds the dependency one way and names both targets, because Bazel allows no circle.
- Java, Kotlin and Scala: when `src/main/java` and `src/main/kotlin` (or `src/main/scala`) import each other in a circle, `src/main` gets one library with the files of both, and so does `src/test`. A `BUILD.bazel` file in `src/main/java` or `src/main/kotlin` keeps the two apart.
- Java, Kotlin and Scala: `src/main/resources` and `src/test/resources` each get a `java_library` named `resource_files` with all their files. The libraries and tests of that source set, such as those in `src/main/java`, list it in `runtime_deps`, so your code finds the files on the class path. A test can also open a file by its path, such as `src/test/resources/cart.txt`. Write a rule with `resources` in that folder to list the files yourself; Gazelle then adds nothing there.
- Java, Kotlin and Scala: libraries that your code needs only when it runs, such as a logging backend, have no import. List them in a [bundle](https://docs.gradle.org/current/userguide/version_catalogs.html) named `runtime` in `gradle/libs.versions.toml`, and each binary and test gets them in `runtime_deps`. Tests also get the `testRuntime` bundle. For one folder and the folders below it, name the bundles after it, such as `runtime-app` for `app`.
- The bundle names `runtime`, `testRuntime`, `runtime-<folder>` and `testRuntime-<folder>` are reserved for this. A bundle you wrote under one of these names is added to `runtime_deps` too. `dx generate` prints a notice for each target that lists what it added. When you remove a library from a bundle, delete it from `runtime_deps` yourself.
- Java, Kotlin and Scala: in a Maven project, dx reads the excludes in your `pom.xml` and its parent files. A Java file that the `maven-compiler-plugin` excludes, such as a benchmark, gets no target. A test that the `maven-surefire-plugin` excludes joins the library and gets no test of its own. To run it, write a test rule for it. A test rule that lists the file already stays, so delete it if you no longer need it.
- Kotlin: a test can use the `internal` members of the code it tests, as in Maven and Gradle. For a library or test under `src/test`, or a source set such as `src/jvmTest`, dx lists the Kotlin libraries of the same project folder in `associates` instead of `deps`. In a target you changed, dx adds a new dependency to `deps`: move it to `associates` yourself when you need its `internal` members.
- Kotlin: in a multiplatform module, dx builds the JVM and Android code. Source sets for other platforms, such as `src/jsMain`, `src/nativeMain` and `src/iosTest`, get no targets. When a file in `src/commonMain/kotlin` has an `expect` declaration, or when `src/commonMain/kotlin` and `src/jvmMain/kotlin` import each other in a circle, `src` gets one library with the files of both, and the common files are also in `common_srcs`. A source set with a name of its own, such as `src/zlibMain`, keeps its own library, so an `expect` or `actual` declaration there does not compile yet: move it to `src/commonMain` or `src/jvmMain`.
- Java, Kotlin and Scala: code that extends your old build tool gets no targets, because it only compiles inside that tool. That is `buildSrc`, a project whose `build.gradle` or `build.gradle.kts` applies `kotlin-dsl`, `java-gradle-plugin` or `groovy-gradle-plugin`, and the `project` folder of an sbt build. Targets you write there stay as they are.
- JavaScript: in a Symfony app with an `importmap.php` and no `package.json`, an import of a name in that file gives no dependency, because the browser loads the package. `dx check` still checks your scripts.
- JavaScript: in a Phoenix app, an import that Mix provides gives no dependency when your npm packages don't have it, because dx does not build `assets/`. These are the packages in your `mix.lock`, such as `phoenix`, plus `phoenix-colocated` and `tailwindcss`. `dx check` still checks your scripts.
- Scala: a project for several platforms, with folders such as `lib/shared/src` and `lib/jvm/src`, builds for the JVM only. The code in `lib/js` and `lib/native` gets no targets.
- Scala: a source folder for one Scala version, such as `src/main/scala-2.12` or `src/main/scala-3+`, gets targets only when it matches the `scala_version` of your `scala.toolchain`, or the default version when you set none.
- Scala: when `shared/src/main/scala` and `jvm/src/main/scala` import each other in a circle, the folder above them gets one library with the files of both. When `src/main/scala` and `src/main/scala-2.13` do, `src/main` gets it. A `BUILD.bazel` file in one of the source folders keeps it apart.
- Scala: when the tests in `shared/src/test/scala` and `jvm/src/test/scala` use each other, the folder above them gets one test with the files of both, such as `scopt_test`. A `BUILD.bazel` file in one of the test folders keeps them apart, so delete those files when an older dx wrote them. When only one folder uses the other, each keeps its own tests.
- Java, Kotlin and Scala: a class that the code names in full without an import, such as `munit.FunSuite`, also gives a dependency when dx finds its package.
- Java, Kotlin and Scala: a class that the code uses without an import, because it is in the same package, also gives a dependency. When `src/main` and `src/test` hold the same package, code in `src/main` depends only on `src/main`. The same goes for a top-level function or property in Kotlin. An operator such as `+` gives no dependency, so add that one yourself and mark it with `# keep`.
- Java and Kotlin: an `android.*` or `dalvik.*` import sets `platforms = ["android"]` on the library. Gazelle never derives Android resources, the `R` class, or manifests.
- C and C++: each source with a `main` gets its own `cc_binary` or `qt_cc_binary`, named after the file. When the library of the directory has that name, the binary is `<file>_bin`. It depends on that library, and the source leaves the library. A `main` inside `#if` or `#ifdef` does not count.
- C and C++: a source gets a `cc_test` when its name ends in `_test`, such as `shape_test.cpp`. A `test_shape.cpp` gets one when it has a `main` or includes GoogleTest, Catch2 or doctest. See [C and C++ tests](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#tests).
- C and C++: each folder gets its own library. When folders below `include/<name>` or a top folder include each other in a circle, that folder gets one library with all their files. A subfolder with its own `BUILD.bazel` file keeps its own targets.
- Qt: a source with `QTEST_MAIN`, `QTEST_GUILESS_MAIN` or `QTEST_APPLESS_MAIN` gets a `qt_cc_test`, whatever its name. A source with `Q_OBJECT`, `Q_GADGET` or `Q_NAMESPACE` that includes its own `<name>.moc` is listed in `moc_srcs`.
- C and C++: a header of your own gives a dependency when the include has quotes. For angle brackets, see [Headers under `include/`](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#headers-under-include).
- C++: a `<capnp/...>` or `<kj/...>` include gives a dependency on the Cap'n Proto copy that the generated schema code uses, such as `@rules_dx//capnproto:capnp`, `:capnp_rpc` or `:kj_test`. `kj_test` brings its own `main`. To use another copy, add a `# gazelle:resolve cc` line.
- C and C++: a quoted include of a local `.inc` file adds the file to `textual_hdrs` of the library, or to `srcs` of the binary or test. A header included from the `.inc` file still gives a dependency.
- C and C++: a source in the `srcs` of a binary stays there, even when Gazelle sees no `main` in it. A handwritten binary keeps its name and attributes, and gets its missing dependencies. When you delete the source, Gazelle removes the binary, unless you changed its name or set another attribute.
- Java, Kotlin and Scala: each source with a `main` stays in the library and gets a `java_binary`, `kotlin_binary` or `scala_binary`, named after the file, with `main_class` and the library in `runtime_deps`. Gazelle leaves a binary you wrote as it is, and writes no second one for its class, even when you used the binary rule of another of these languages.
- Java, Kotlin and Scala: a source with a test name, such as `SpeedTest.java`, that only has a `main` counts as a program and gets no test. It gets one when it has a test annotation, or when a class in it extends another class or an interface. To remove a test that an older dx wrote for such a file, delete that test rule and run `dx generate --apply`.
- Java, Kotlin and Scala: when you delete the source, Gazelle removes the binary it wrote. Gazelle can't tell a binary it wrote from one you edited when the class has another name than the file. Delete that binary yourself, and update its `main_class` when you rename the class or `@main` method.
- Java: an instance `main`, as in Java 25, counts.
- Kotlin: a top-level `main` counts unless it is `private`, and so does a `@JvmStatic` one in an object or companion object. A `main` that `@JvmName` renames does not. Gazelle reads the class name from `@file:JvmName` when it is a plain string.
- Scala: an object with a `main` method, an object that extends `App`, and a `@main` method count. A `main` an object inherits from another trait does not, so write that binary yourself.
- C and C++: an `<android/*.h>` include sets `target_compatible_with = ["@platforms//os:android"]` and `linkopts` (`-llog`, `-landroid`). Under `__ANDROID__`, `linkopts` becomes a `select`. `ANativeActivity_onCreate`, `JNI_OnLoad`, or a `Java_*` function sets `alwayslink = True`.
- C# and F#: each source with a main gets its own `csharp_binary` or `fsharp_binary`, named after the file. When the library of the directory has that name in any letter case, the binary is `<file>_bin`. It depends on that library, and the source leaves the library. A binary you wrote keeps its name, attributes and sources.
- C# and F#: Gazelle lists the tests it generates and the binaries with one source that depend on the library in its `internals_visible_to`, so they can use its `internal` code. It keeps the names you add. Add the names of tests you wrote and of binaries with several sources yourself. When the value contains a `select`, write each name twice, as `"app_test"` and `"app_test_upstream"`. Gazelle adds no names to a library with a `keyfile`, so write `"app_test, PublicKey=<key>"` yourself.
- C# and F#: The library and the tests cannot use code of the main's file, and a C# `partial` type cannot span both. The compiler reports such code. Move it to a file without a main.
- C#: a static `Main` method and top-level statements count as a main.
- F#: a function with `[<EntryPoint>]` counts as a main. So do top-level statements in a file that declares no namespace or module.
- C# and F#: without a project file, a file with a test attribute gets its own test, whatever its name.
- Haskell, Ruby, Swift and Zig: each source with a main gets its own `haskell_binary`, `ruby_binary`, `swift_binary` or `zig_binary`, named after the file. When the library of the directory has that name, the binary is `<file>_bin`. It depends on that library, and the source leaves the library. A binary you wrote keeps its name, attributes and sources. When you delete the source, Gazelle removes the binary, unless you changed its name or set another attribute.
- Haskell: a module with a `main` counts. Gazelle sets `main_function` when the module is not `Main`, and updates it when you rename the module. It keeps a value that names another function than `main`. A main module that another file imports stays in the library too.
- Haskell: a file named `*Spec.hs`, `*Test.hs` or `*Tests.hs` joins the library of its directory when another file imports it, unless a `haskell_test` lists it. The others get no target, so [write a `haskell_test`](https://github.com/devhusdk/rules_dx/blob/main/haskell/README.md#tests) for them.
- Haskell: each folder gets its own library. When folders below a source folder, such as `lib`, import each other in a circle, the source folder gets one library with all their files. A subfolder with its own `BUILD.bazel` file keeps its own targets.
- Haskell: a new library or binary gets the `default-extensions` and the `-X` and `-f` options of its component in the `.cabal` file as `ghcopts`. A binary also gets `-threaded`, `-rtsopts` and `-with-rtsopts`. Gazelle leaves out options inside an `if` block, and keeps a `ghcopts` that is already there.
- Haskell: when a file imports `Paths_<package>`, the module that Cabal makes, the directory of `<package>.cabal` gets a `haskell_cabal_paths`. It has only `version`. When you write a `Paths_<package>.hs` yourself, Gazelle uses that one.
- Ruby: a file that compares `__FILE__` with `$0` or `$PROGRAM_NAME` counts as a main. A script without that check stays in the library, so write its binary yourself. A main that another file in the directory requires stays in the library too.
- Ruby: a `*_spec.rb` file gets a `ruby_test` that runs it with the `rspec` bin of your gem lock. Generate fails when the lock has no `rspec` gem. A file that requires `minitest/autorun`, `rspec/autorun` or `test/unit` runs itself. A `main` you set stays.
- Swift: a source with `@main` and a `main.swift` count as a main. A `main.swift` that imports `UIKit` or `AppKit` gets no `swift_binary`. The main's file sees only the `public` code of the library, and must import its module.
- Swift: a target in `Package.swift` becomes one `swift_library`, `swift_binary` or `swift_test` in the folder of the target, with the files of the folders below it. Gazelle follows `path`, `sources`, `exclude` and the `.copy` entries of `resources` when they are plain strings. When one of the first three is computed, it prints a line that names the target, and each folder gets its own library. So does a folder outside every target, and one with its own BUILD file.
- Swift: dx builds a package in the Swift language mode its `Package.swift` declares, taken from `swiftLanguageModes` or else `swift-tools-version`. Below Swift 6, the targets get `language_mode` and are built without the strict Swift 6 checks.
- Zig: a source with `pub fn main` counts as a main. The binary lists the files its main imports by name in `srcs`, and the files they embed in `extra_srcs`. A `zig_test` lists the files its `*_test.zig` file imports in the same way. A file that a test names by its path from the repo root goes to `data`. For a file of another package, generate prints a line that names it. A module takes the files of a directory below it when one of its files imports a file there, and the directories between them. A directory with a BUILD file cannot join, and neither can one with a `*_test.zig` file or a main that no rule lists. When the module stops importing the directory, the same run gives the directory its own rules. When the root file of the library gains `pub fn main`, the binary replaces the library. A library you edited stays, and generate prints a line that names it. When a directory has no library root, files that only mains import get no `zig_library`. A main that the library imports by name stays in the library too. Zig allows a file in only one module, so a main that uses the library cannot also import a file that the library imports. A library or program whose main file has a `test` block gets a `zig_test` named `<target>_test`, with `module` set to the target. A target with the tag `manual` gets none. Gazelle removes the test when the main file has no `test` block left, unless you edited the test.
- CUDA: each `.cu` source with a `main` gets its own `cuda_binary`, with the `gpu_archs` of `dx_cuda_gpu_archs`. It depends on the `cuda_library` of the directory. When the file has the name of the directory, or a `.cc` main has the same name, the binary is `<file>_bin`.
- D: a directory with `.d` files gets a `d_library`. A module-scope `main` gets a `d_binary`. A source in the `srcs` of a `d_binary` stays there and gets no second one, even without a `main`. When you delete the source, Gazelle removes the binary it wrote. A `unittest` block gets a `d_test` named `<library>_test`.
- Dart: a `pubspec.yaml` gets a `dart_library`, a `dart_binary` per `bin/*.dart`, and a `dart_test` per `test/**/*_test.dart`. With a `flutter` dependency they become `flutter_library` and `flutter_test`. Each `flutter_test` depends on the `flutter_test` package when the pubspec names it, because the test runner needs it. A `package:` import must name a `pubspec.yaml` dependency. A helper that a library you wrote already lists becomes a dep on that library.
- Flutter desktop: the `linux` and `windows` folders that `flutter create` writes get no C++ or CMake target. dx prints one line per folder. rules_dx has no Flutter desktop app rule yet.
- Ansible: a directory with a playbook, a role or a `galaxy.yml` gets an `ansible_library` named `ansible`. It lists the playbooks, the YAML files they include, and the `group_vars` and `host_vars` beside them. For a role it lists the YAML files in `tasks`, `handlers`, `defaults`, `vars` and `meta`. Files encrypted with Ansible Vault are left out. Generate fails on a file that is not valid YAML: fix it, or leave it out with `# gazelle:exclude`. It also lists each playbook in `playbooks`, such as `playbooks = ["site.yml"]`, so `ansible_lint` checks it under any name.
- PowerShell: a `*.ps1` script whose first line names `pwsh` gets a `powershell_binary`, named after the file in lower case. Its `srcs` also list the `*.ps1` scripts it dot-sources. A script that another script dot-sources, a test and a script without that first line get no binary. A binary you wrote for the script keeps its name. The `data` of a `powershell_test` gets the scripts of the same folder that the test dot-sources, also through another script. Other files you list there stay. `using module Runfiles` adds `@rules_powershell//powershell/runfiles` to `deps`.
- Rego: each file named `*_test.rego`, and each other file with a rule whose name starts with `test_`, gets a `rego_test`. The other files go into one `rego_library`. A policy file with tests in it, such as `policy.rego`, stays in the library and also gets a `rego_test`, named `policy_inline_test`. A file with `test` as a word in its name, such as `test_policy.rego`, is only a test.
- Shell: a `*.sh`, `*.bash` or extensionless script whose first line names `bash` or `sh` gets its own target. A file named `*_test.sh` or `*_test.bash` gets a `shell_test` named after the file. Any other gets a `shell_binary` named `<file>_bin`. In a directory with no `BUILD` file, the target goes into the nearest package above it and its name starts with the path, such as `scripts_greet_bin` for `scripts/greet.sh`. `deps` lists the targets of the scripts it sources. A script stays in `shell_files` when it has no such first line, when another script sources it, when only a rule of another rule set lists it, or when its target name is taken. A target you wrote for the script keeps its name, and Gazelle adds no second one. When you delete the script, Gazelle removes the target, unless you changed it.
- Avro: an `.avsc` file has no imports, so each type it names but does not define gives a dependency on the `avro_library` that defines the type. When no library defines it, the run fails and names the type.
- Protobuf: the files of a folder that `buf.yaml` or `buf.work.yaml` names as a module import each other by the path below it, so their `protobuf_library` gets it as `strip_import_prefix`. A `strip_import_prefix` other than `/` that you write stays.
- Protobuf: a `protobuf_library` in `src/main/proto`, `src/test/proto`, `src/main/protobuf` or `src/test/protobuf` gets that folder as `strip_import_prefix`, so its files import each other by the path below it. When one of them imports a file of the folder by the path from the workspace root, it gets `/`. A `java_proto_library`, `python_proto_library` or `go_proto_library` is added when `MODULE.bazel` uses the `maven`, `uv` or `go` extension, or has a `bazel_dep` on `rules_java`, `rules_python` or `rules_go`. A `cc_proto_library` is added when it has one on `rules_cc`. A `rust_proto_library` is added when `MODULE.bazel` reads your crates from a `Cargo.toml`, a `typescript_proto_library` when it has a `bazel_dep` on `aspect_rules_ts`, and a `csharp_proto_library` when it has a `nuget` hub. A service also gets a `python_grpc_library`, a `java_grpc_library` when your Maven lock has `grpc-protobuf` and `grpc-stub` or you have a `bazel_dep` on `grpc-java`, and a `cc_grpc_library` when you have one on `grpc`. A Java import of a generated class gives a dependency on it. So does an import of a generated gRPC module or class in Python, C++ and Java. A file with an `edition` gets no `rust_proto_library`, because prost cannot read it.
- Avro, Thrift, Cap'n Proto and FlatBuffers: a folder's schema files go in a library named after the folder and the schema language: `shapes_avro`, `shapes_thrift`, `shapes_capnp` or `shapes_fbs`. So schemas and code can share a folder. Each schema library also gets a library with its generated C++ code when `MODULE.bazel` has a `bazel_dep` on `rules_cc`, and one with its generated Java code when it has one on `rules_java`. For a `thrift_library` named `shapes_thrift` these are the `thrift_cc_library` `shapes_thrift_cc` and the `thrift_java_library` `shapes_thrift_java`. Run `dx add --apply bazel:rules_java <version>` to add the `bazel_dep`. A Thrift, Cap'n Proto or FlatBuffers library gets a Rust library, `shapes_thrift_rust`, when `MODULE.bazel` reads your crates from a `Cargo.toml`.
- Thrift, Cap'n Proto and FlatBuffers: an `#include` of a generated header, a Java import of a generated class, or a Rust `use` of a generated crate gives a dependency on the binding of the library that owns the schema, such as `shapes_thrift_cc`. A library with a schema whose file name gives no Rust module name, such as `odd-name.fbs`, gets no Rust binding, and neither does a library that imports it.
- OpenAPI and AsyncAPI: a root `openapi.yaml` can name other files with a relative `$ref`. The `api_spec_library` lists those in its folder or below it: YAML and JSON files in `refs`, other files in `data`. A folder with a `BUILD` file is a separate package. dx adds no file from it. To lint such a spec, add `exports_files` there and put the file's label in `data`.
- OpenAPI: a Python file that imports the module of an `api_spec_python_client` gets a dependency on the client, and on the `attrs` and `httpx` packages of your lock, which the client imports.
- Dockerfile, CMake, Bicep and AsciiDoc: files found by name get one ownership rule per directory so `dx lint` covers them. `Dockerfile`, `Containerfile` and variants give `dockerfile_library` `dockerfile`. `CMakeLists.txt` and `*.cmake` give `cmake_library` `cmake`. `*.bicep` and `*.bicepparam` give `bicep_library` `bicep`. `*.adoc` and `*.asciidoc` give `asciidoc_library` `asciidoc`. A handwritten rule of the same kind that lists a file owns it.
- Bicep: a `module`, `using`, `extends` or `import` of a file in another folder adds the `bicep_library` of that folder to `deps`. A `br:` or `br/public:` reference adds the [locked module](dependency-sets.md#bicep). A file that `loadTextContent`, `loadJsonContent`, `loadYamlContent` or `loadFileAsBase64` reads goes into `data`. A file outside the folder of the target, or in another package, is yours to list in `data`.
- Cue, Gherkin, Jupyter, YAML and other files that no language rule takes: see [Files that are only checked](#files-that-are-only-checked).
- Julia: a `Project.toml` with `src/<name>.jl` gets a `julia_library` that also lists `ext/**/*.jl`, and `test/runtests.jl` adds a `julia_test`.
- Julia programs: a `.jl` file that uses `@main`, or that compares `PROGRAM_FILE` with `@__FILE__`, gets a `julia_binary` named `<file>_bin`. Files in `src`, `ext`, and `test` of a package, and files named `*_test.jl`, get none. The files it includes from its own folder join its `srcs`. When it includes a file from another folder, or one whose name is not a plain string, generate prints a notice and you write the binary. A `julia_binary`, `julia_test`, `julia_bench` or `julia_library` you wrote that lists the file stops generate from adding one. Gazelle removes a `julia_binary` only when its main file no longer exists. It keeps the binary even then if you added an attribute such as `args`, or if `srcs` is a `glob`, and prints a line that names the missing file. Mark a file that the program does not include with `# keep` to keep it in `srcs`. To get no binary for a file, add `# gazelle:exclude <file>`.
- OCaml: each `*_test.ml` file gets an `ocaml_test`, `main.ml` an `ocaml_binary`, and each other `.ml` file an `ocaml_module`. `main.ml` gets an `ocaml_module` when it has a `main.mli`, or when another file in the folder uses the module `Main`. For a program in a file with another name, change its `ocaml_module` into an `ocaml_binary`, and its `src` into `main`. When the folder has a `dune` file, that file decides which files are programs and tests. A stanza that is off in dune's default profile, `dev`, gets no targets. An `executable` that a `runtest` rule runs is a test, unless it has a `public_name` or the rule reads its output. An `ocaml_binary` you already have for it stays, so change it into an `ocaml_test` yourself. `deps` lists the modules that the `.ml` file and its `.mli` name. A module of the same package wins over one with the same name elsewhere. A name that is also a module of the standard library, `unix`, `str` or `threads` means your module only in the same package, when `deps` already lists it, or in the test named after it, such as `domain_test.ml` for `Domain`. Otherwise add a `resolve` line. An `ocaml_signature` provides its module when no `ocaml_module` uses it as `sig`. After an `open` or `include` of a module outside the standard library, or with `open` or `-open` in the rule, a name that no target provides may come from that module. Gazelle then reports nothing for it and keeps the `deps` you wrote. Mark other dependencies that no name gives, such as a library linked for its side effects, with `# keep`.
- JavaScript and TypeScript: `*.test.*`, `*.spec.*`, and `*_test.*` sources become `javascript_test` or `typescript_test`. So do `*.test.svelte.js` and `*.test.svelte.ts`. When Jest is the test runner, a file below a `__tests__` folder is a test too if it calls `test`, `it` or `describe` when it loads. Its target has the name of the file, and other files there stay libraries. `.d.ts` files are never tests. Gazelle sets `tsconfig` only when the nearest `tsconfig.json` is not in the workspace root. Without `tsconfig`, a target uses `//:tsconfig`. It sets `isolated_typecheck = False` when that config does not set `isolatedDeclarations`, and `preserve_jsx = True` on a library with `.tsx` files when the config sets `"jsx": "preserve"`. It changes neither when you set the attribute yourself, or when the target has its own `tsconfig` or `extends`.
- Astro and SvelteKit: when the nearest `package.json` lists `astro` or `@sveltejs/kit`, Gazelle writes a `framework_types` target that runs the project's own `astro sync` or `svelte-kit sync` in the build, so the type check sees the generated types. You do not run sync yourself or commit its output. Gazelle also writes a `types_srcs` target in each source directory, to give that step its inputs. For the types that come from your own code, such as content collection schemas and `load` functions, list `typescript` in the same `package.json`.
- JavaScript, TypeScript, Vue, Svelte, Astro and MDX: a target is named after its file without the extension. When files of two languages would get one name, such as `page.svelte` and `page.js`, the component gets `page` and the script `page_js`. TypeScript comes before JavaScript, and a `.d.ts` file comes last. Two files of one language work the same way: `a.js` and `a.mjs` get `a` and `a_mjs`. A target that exists keeps its name.
- A `.ts` file that holds a Qt Linguist translation is not TypeScript, so it gets no target and needs no `tsconfig.json`.
- Scala: sources ending in `Test`, `Spec`, or `Suite` become `scala_test`.
- Scala: Gazelle looks up the first name of an import as the compiler does: in the file, then in the packages that the `package` clauses open, then from the root, and last in `scala`, as in `import collection.mutable`. Start the import with `_root_` to use only the root. Gazelle does not look for relative names in Maven packages, so write those imports in full.
- Rust: with or without a `Cargo.toml`, each `src/bin/<name>.rs` and `src/bin/<name>/main.rs` gets a `rust_binary` named `<name>`. In a package without `Cargo.toml` whose library has that name, the binary is `<name>_bin`. Unit tests in the source get a `rust_test` named `<name>_bin_test`. A binary you wrote for the file keeps its name and attributes. Put a module that several binaries share in a folder, such as `src/bin/shared/mod.rs`, or list the file in `# gazelle:exclude` so it gets no binary.
- Rust: with a `Cargo.toml`, each target gets the `default` features of the package in `crate_features`, with every feature they turn on. In a workspace, it also gets the features that the other members ask for, as `cargo build` of the whole workspace does. Features that only `[dev-dependencies]` or `[target]` tables ask for are not turned on. A list you wrote stays, and a unit test copies the list of its library or binary. When you change features later, change the lists too, or delete them and run generate again. A target whose `required-features` are not all on by default gets no rule; generate names it, and you can write it with its own `crate_features`.
- Rust: in a package without `Cargo.toml`, each `*_test.rs` directly in the package gets a `rust_test` named after the file. It gets none when another source declares it as a module, when another rule or macro call in the BUILD file names it, when it is the crate root of a `testonly` `rust_library` that tests share through `crate`, or when a `rust_test_suite` globs it into `srcs`. A `tests/` directory without a BUILD file belongs to its parent package. When the parent has `# gazelle:ignore`, generate prints a notice that names the test files. An existing `rust_test` for the file keeps its name and attributes, and Gazelle updates its `srcs` and `deps`. A written dependency that the source uses only by path, as in `tar::Archive`, stays when its name matches. When no name matches, generate stops and names the dependency, unless the path starts at a name the crate itself declares or a `# gazelle:resolve` directive already maps the dependency.
- Perl: the `perl_library` lists the files below `lib/` that are not modules in `data`, so a module can read a file beside it. The files below `public/`, `templates/`, `views/` and `environments/`, and the settings file of a Dancer2 or Mojolicious app, are listed too. Entries you added to `data` stay. To leave a file out, add `# gazelle:exclude <file>`. Each `.pl` file gets a `perl_binary` named `<file>_bin`. So does a file without an extension in a `bin` or `script` directory when its first line names `perl`, as in `#!/usr/bin/env perl`. A `perl_binary`, `perl_test`, `perl_bench` or `perl_library` you wrote that lists the file stops generate from adding one. dx keeps the `deps` of that target in step with the imports, except in a `perl_bench`. When the main file no longer exists, Gazelle removes the `perl_binary`, also when its `visibility` is public. It keeps the target when you added something else, such as `args`, a comment or `# keep`, even if other files in `srcs` still exist. A kept target is broken, and generate prints a line that names it: point it at another file or delete it yourself. `deps` you added do not keep it. Generate then prints a line with the `deps` that no generated program in the package has, so you can add them to the new target. To get no binary for a file, add `# gazelle:exclude <file>`.
- Python: each `*_test.py` file gets a `python_test` named after the file. No other name makes a test. `dx generate` fails on a `test_*.py` file that defines tests or a `main` block, and on another file named `test*`, such as `tests.py`, that has test cases: a class with a base class and a `test*` method, or a `test*` function in a file that imports `pytest`. The message names the `git mv` to run. Below a `python_test` that runs `manage.py test`, a `*_test.py` file with test cases stays in the library, and that `python_test` needs `--pattern=*_test.py` in its `args`.
- Python: each program gets its own `python_binary` that depends on the library of the file. A program is a file named `__main__.py`, a `main.py` that runs code, a file that compares `__name__` in a top-level `if`, or a file that calls `main()` at the top level. The binary is named `<file>_bin`. In a directory without an `__init__.py`, a library you renamed gives its name to the binary: the program of a library `server` gets `server_bin`. In a directory with an `__init__.py`, the binary of `main.py` is `<directory>_bin`. A test, a `conftest.py` and an `__init__.py` get no binary. A file with a relative import runs only with `python -m`. In a directory with an `__init__.py`, the binary of `__main__.py` or `main.py` then gets `main_module`, so it runs that way. Another file with a relative import gets no binary. When the main file no longer exists, Gazelle removes the `python_binary`, also when its `visibility` is public. It keeps the target when you added something else, such as `args`, a comment or `# keep`, even if other files in `srcs` still exist. A kept target is broken, and generate prints a line that names it: point it at another file or delete it yourself. `deps` you added do not keep it. Generate then prints a line with the `deps` that no generated program in the package has, so you can add them to the new target. A binary you wrote for the file, or one with other `deps`, stops generate from adding a second one. dx adds the `deps` it misses and changes nothing else in it. When a file in a directory without an `__init__.py` has a relative import that reaches the package above, such as `from ..config import DEBUG`, the directory counts as part of that package.
- Python: each `python_binary`, `python_test` and `python_bench` without a `dep_group` gets the [dependency group](https://github.com/devhusdk/rules_dx/blob/main/python/README.md#dependency-groups) that has all the packages it uses, also when you wrote the target. A `python_library` gets the group that you name for its folder, for `dx check`. A `dep_group` you wrote stays, unless no `pyproject.toml` in use has that group.
- Python: `import conftest` resolves to the target of the nearest `conftest.py`, from the package of the file upwards. It skips a directory with an `__init__.py`: pytest loads that `conftest.py` by its dotted name, such as `tests.conftest`, so import it that way. A `conftest.py` that would import itself is an unresolved import. A `# gazelle:resolve` directive wins. A new library that imports a `conftest.py` is `testonly`.
- JavaScript and TypeScript: each program gets a binary named `<file>_bin`. A program is a file named `main`, such as `main.js` or `main.ts`, a file that starts with `#!/usr/bin/env node`, or a file that `bin` in the nearest `package.json` names. For a `.ts` file, `bin` can also name the `.js` file beside it that the compiler writes. A path into another output folder, such as `dist/cli.js`, matches no source, so start that program with `#!/usr/bin/env node`. A test, a `.tsx` file and a file without an extension get no binary. A TypeScript program that is not named `main`, or that another file in the directory imports, also gets a `typescript_library`, and the binary runs it through `library`. Gazelle removes a `javascript_binary` or `typescript_binary` only when its main file no longer exists, so delete the binary by hand when the file stops being a program. It keeps the binary even then if you added an attribute such as `args`, or if `srcs` is a `glob`, and prints a line that names the missing file. A binary you wrote for the file, or one that you changed to run another file, stops generate from adding a second one. dx adds the imports it misses to its `deps` or `data`. A program in a library you named runs from that library. A `.ts` file in the `srcs` of a `typescript_binary` or `typescript_test` you wrote gets no `typescript_library`, so another file cannot import it. Generate then stops and names the target: move the imported code to a `typescript_library`. A binary with its own `tsconfig`, `extends`, `transpiler` or `declaration` keeps the file in `srcs`.
- `android_apk` with a custom `manifest`: dx checks the manifest `package` and `minSdkVersion` against the rule. A mismatch exits `1`.

## Files that are only checked

`dx check`, `dx lint` and `dx format` only read files that a target lists. For the files below, `dx generate` writes a rule whose one job is to list them:

```starlark
load("@rules_dx//core:defs.bzl", "yaml_library")

yaml_library(
    name = "yaml_files",
    srcs = ["config.yaml"],
)
```

| Rule                        | Target                | Files                                                                                                                                                                                  |
| --------------------------- | --------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `css_library`               | `css_files`           | `*.css`, `*.scss`, `*.less`                                                                                                                                                            |
| `cue_library`               | `cue`                 | `*.cue`                                                                                                                                                                                |
| `elixir_library`            | `elixir_files`        | `*.ex`, `*.exs`, such as `mix.exs`, `.formatter.exs` and `config/*.exs`                                                                                                                |
| `gherkin_library`           | `gherkin`             | `*.feature`                                                                                                                                                                            |
| `go_module_library`         | `go_module_files`     | `go.mod`, `go.work`                                                                                                                                                                    |
| `graphql_library`           | `graphql_files`       | `*.graphql`, `*.gql`                                                                                                                                                                   |
| `html_library`              | `html_files`          | `*.html`, `*.htm`, except templates                                                                                                                                                    |
| `html_template_library`     | `html_template_files` | `*.html` and `*.htm` files that contain `{{`, `{%` or `<%`, `*.gohtml`, `*.hbs`, `*.njk`, and HTML with a template suffix, such as `*.html.j2` or `*.html.tmpl`                        |
| `json_library`              | `json_files`          | `*.json`, `*.jsonc`, `*.json5`                                                                                                                                                         |
| `jsonnet_library`           | `jsonnet`             | `*.jsonnet`, `*.libsonnet`                                                                                                                                                             |
| `jupyter_library`           | `jupyter`             | `*.ipynb`                                                                                                                                                                              |
| `latex_library`             | `latex`               | `*.tex`, `*.sty`, `*.cls`                                                                                                                                                              |
| `markdown_library`          | `markdown_files`      | `*.md`                                                                                                                                                                                 |
| `nix_library`               | `nix`                 | `*.nix`                                                                                                                                                                                |
| `pkl_library`               | `pkl`                 | `*.pkl`                                                                                                                                                                                |
| `powershell_source_library` | `powershell_files`    | `*.ps1`, `*.psd1`, `*.psm1`                                                                                                                                                            |
| `shell_library`             | `shell_files`         | `*.sh`, `*.bash`, and files without an extension that start with a shell shebang line, such as `#!/usr/bin/env bash`, that are not [programs or tests](#generated-targets-by-language) |
| `starlark_library`          | `starlark_files`      | `BUILD`, `WORKSPACE`, `*.bazel`, `*.bzl`, `*.star`                                                                                                                                     |
| `swift_source_library`      | `swift_files`         | `*.swift`, such as `Package.swift` and SwiftPM plugin files                                                                                                                            |
| `toml_library`              | `toml_files`          | `*.toml`                                                                                                                                                                               |
| `typst_library`             | `typst`               | `*.typ`                                                                                                                                                                                |
| `xml_library`               | `xml_files`           | `*.xml`, `*.xsd`, `*.xsl`, `*.xslt`, `*.wsdl`, `*.csproj`, `*.fsproj`                                                                                                                  |
| `yaml_library`              | `yaml_files`          | `*.yaml`, `*.yml`                                                                                                                                                                      |

`elixir_library` comes from `@rules_dx//elixir:defs.bzl`, `powershell_source_library` from `@rules_dx//powershell:defs.bzl` and `swift_source_library` from `@rules_dx//swift:defs.bzl`. The other rules come from `@rules_dx//core:defs.bzl`.

The targets whose name ends in `_files` appear only in a directory that has a `BUILD` file or gets one for another reason. They also list the files in subdirectories that have no `BUILD` file. A file that another rule lists as a source is left out. A file that a rule lists only in `data`, `embedsrcs` or `string_srcs`, or that only a deployment lists, is still added. To check files that no such directory holds, add an empty `BUILD.bazel` above them and run `dx generate --apply`.

In a Git repository, dx asks `git` for the list of files. If `git` cannot give it, the command fails.

These targets leave out:

- lockfiles, such as `package-lock.json` and `pnpm-lock.yaml`, and files with `.local.` in the name
- files that a `.gitignore` in the repository matches
- symbolic links
- directories that start with a dot, except `.github`
- `node_modules`, directories that Bazel ignores, and directories with their own `MODULE.bazel` or `WORKSPACE`
- Elixir files in `deps` and `_build` next to a `mix.exs`

When a JSON, TOML or YAML file names a schema, the target lists the schema in `schemas`, with every file the schema refers to. For a schema in another package, dx adds a public `filegroup` named `schema_linked_files` to that package. dx owns a `filegroup` with the name `schema_linked_files` or `markdown_linked_files`, and a `javascript_types_sources` with the name `imported_files`: it changes the files in it and deletes it when no target needs it. To keep an entry in it, mark it with `# keep`. See [JSON, YAML and TOML schemas](quality-tools.md#json-yaml-and-toml-schemas).

When a JavaScript or TypeScript file imports a file that is not a module, such as `./theme.css`, the target lists that file in `data`. For a file in another package, dx adds a public `javascript_types_sources` named `imported_files` to that package. dx does not remove a file from `data` when the import is gone, unless the file is gone too.

When a Pkl file names another module in `import`, `import*`, `amends` or `extends`, the target lists the target of that file in `deps`. Mark a dependency that Gazelle does not find, such as a path put together from strings, with `# keep`.

A `terraform_library` lists what `terraform validate` needs:

- `deps` lists the target of each folder that a `module` names with a plain `./` or `../` path.
- `providers` lists each provider that the files need and that `terraform.lock.json` has. A provider without a lock is left out, and `dx typecheck` names it.
- When the module has a provider in two hubs, `dx generate` adds neither. Add the one you want.
- In the target named `terraform`, a provider that no file needs goes away. Mark one you want to keep with `# keep`.

When you run `dx generate` on one directory, a file that a `_files` target in a parent directory outside the run lists stays there. Run it on the parent directory too to move the file.

A file that you list in a rule of the same kind under a name of your own stays there, and the target in the table gets only the other files. In that target, `dx generate` keeps the entries it would not write itself, such as a label.

To leave a file out of every target and every check, list it in a `filegroup` tagged `no-format`, `no-lint` and `no-typecheck`. This also works for a source file of a program. The next `dx generate --apply` takes the file out of its target, and removes a target in the table that lists nothing else. If you gave that target attributes or comments of your own, or if it is the library or program of a language, delete it yourself. You can also add the directory of the file to `ignore_directories` in `REPO.bazel`.

`# gazelle:exclude <file>` in the `BUILD` file only takes the file out of the targets. [`dx check`](check.md#scopes) then fails, because no target checks the file. When a target lists only such files, `dx generate` keeps it and prints a line that names it. Delete the target, or mark it `# keep` if you wrote it.

When an HTML page gets its first template tag or loses its last one, the next `dx generate --apply` moves it to the other target.

A page without a template tag gets the checks of `html_library`, not `djlint`. To keep `djlint` on such a page, list it in an `html_template_library` under a name of your own:

```starlark
load("@rules_dx//core:defs.bzl", "html_template_library")

html_template_library(
    name = "partials",
    srcs = ["footer.html"],
)
```

For a template with another name, such as `base.jinja`, write the `html_template_library` yourself under a name of your own.

### Rules you write yourself

`dx generate` does not write a `text_library`. Add one when you want dx to check `*.txt` files that no other target lists:

```starlark
load("@rules_dx//core:defs.bzl", "text_library")

text_library(
    name = "notes",
    srcs = ["notes.txt"],
)
```

`dx generate` fills the `links` of `markdown_files`, `html_files`, `rst`, `asciidoc` and each `mdx_library` with the files in your repository that their pages link to and that are not in `srcs`. For a linked file in another package, it adds a public `filegroup` named `markdown_linked_files` to that package. It leaves out folders, files that Git or Bazel ignores, and files in a nested workspace.

In an HTML page, a link to a folder stands for the `index.html` in it. In any page but Markdown, a link that starts with `/` is added only when the page has a [site root](quality-tools.md#docs-and-markup).

In a library of pages that you write yourself, such as a `markdown_library` or an `rst_library`, list those files in `links`. A link to a file that neither `srcs` nor `links` lists is reported as broken. Every such library except `markdown_library` can list a file that a build makes. In a `markdown_library` that is an error: the file is missing when someone reads the page on GitHub, so link to the page on your site instead.

A `yaml_library` that lists files directly in a `.github/workflows` folder checks them as GitHub workflows. The folder can be in any directory, such as a project template. Other YAML files, such as an `action.yml`, are checked as plain YAML.
