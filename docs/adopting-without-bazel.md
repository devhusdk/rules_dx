# Adopting rules_dx Without Bazel Experience

This page helps you build and test a repo with `dx` when it has no Bazel files
yet, and move the steps of its Makefile, CMake, Gradle or Maven build.

`dx` runs Bazel for you. You keep your manifests and lock files. You run `dx`
in place of tools such as `cargo`, `pytest`, `npm`, `make`, `cmake`, `gradle`
or `mvn`.

## Steps

1. Install `dx` as in the [tutorial](tutorial.md#install).

2. From the repo root, run `dx init` and answer its questions. It lists the
   files before it writes them:

   ```sh
   dx init
   ```

3. Fill the editor files:

   ```sh
   dx sync
   ```

4. Build and test:

   ```sh
   dx build
   dx test
   ```

5. If you still run other tools that read every file below the root, exclude
   `bazel-*` in them. These are links to Bazel's build outputs, and a tool that
   follows them reads thousands of files that are not yours. For Sphinx, add
   the pattern to `conf.py`:

   ```python
   exclude_patterns = ["bazel-*"]
   ```

6. If the repo has a Makefile, CMake files, a Gradle or Maven build, or npm
   scripts, [move its build scripts](#move-your-build-scripts).

7. Commit the files listed in [What to commit](#what-to-commit).

## What `dx init --apply` writes

- `MODULE.bazel`: the file that makes the directory a Bazel module, the unit
  Bazel builds. It depends on `rules_dx`, downloaded from its
  [GitHub release](cli/commands/init.md#where-rules_dx-comes-from), and gets one stanza per lock file, which tells Bazel to fetch
  the packages that lock file pins.
- `.bazelversion`: the Bazel version Bazelisk runs.
- `.bazelrc`: Bazel's settings file.

It ends with `dx generate --apply`, which writes the `BUILD.bazel` files from
your manifests. A `BUILD.bazel` file tells Bazel what to build in its
directory. `dx update` reads the lock file stanzas, so your manifest and lock
file stay the source of truth.

## Example

A repo with `Cargo.toml`, `pyproject.toml` and `package.json` at the root:

```sh
dx init --apply
dx check --apply
dx test
dx test //pytools/...
```

`dx check --apply` formats and writes the lint fixes. `dx test` runs every
test. `//pytools/...` is a scope: it limits the run to the `pytools`
directory and everything under it.

## Commands

| You ran                                                  | Run                 |
| -------------------------------------------------------- | ------------------- |
| `cargo build`, `npm run build`                           | `dx build`          |
| `cargo test`, `pytest`, `npm test`                       | `dx test`           |
| `cargo clippy`, `ruff check`, `ty`, `tsc`, `biome check` | `dx check`          |
| `ruff format`, `cargo fmt`, `biome format`               | `dx check --apply`  |
| `cargo update`, `uv lock --upgrade`, `npm update`        | `dx update --apply` |

`dx update` without `--apply` only checks. Python type checking is `ty`. The
JavaScript and TypeScript lint default is `biome`.

From a Makefile, CMake, Gradle or Maven:

| You ran                                                         | Run                                           |
| --------------------------------------------------------------- | --------------------------------------------- |
| `make`, `cmake --build build`, `gradle assemble`, `mvn package` | `dx build`                                    |
| `make test`, `ctest`, `gradle test`, `mvn test`                 | `dx test`                                     |
| `make run`, `gradle run`, `mvn exec:java`                       | `dx run <label>`                              |
| `make lint`, `gradle check`, `mvn verify`                       | `dx check`, then `dx test`                    |
| `make format`, `gradle spotlessApply`                           | `dx check --apply`                            |
| `make publish`, `gradle publish`, `mvn deploy`                  | [`dx deploy <label>`](cli/commands/deploy.md) |
| `make clean`, `gradle clean`, `mvn clean`                       | nothing: Bazel rebuilds what changed          |
| `cmake -B build`, `./configure`                                 | nothing: the compiler comes with rules_dx     |

A label names one thing Bazel can build, test or run. `//app:server` is the
target `server` in the directory `app`.

## Move your build scripts

`dx init` leaves Makefiles, `CMakeLists.txt`, `build.gradle`, `pom.xml`,
justfiles, Taskfiles and the scripts in `package.json` unchanged, so the old
build keeps working while you move. It moves only the packages of a Gradle or
Maven build, into `gradle/libs.versions.toml`. See
[Import](cli/commands/init.md#import).

You or an AI agent can follow these steps:

1. List every step of the old build: each Make target, each
   `add_custom_command` and `add_custom_target` in CMake, each Gradle task,
   each Maven plugin and each npm script. `dx init --apply` names the Gradle
   and Maven plugins it could not move, with their file and line.

2. Cross out the steps that only compile, link, test, lint, format or clean.
   `dx generate --apply` writes the targets for your source files, and the
   commands above do the rest.

3. Run `dx build` and `dx test`. Fix what fails before you go on. A missing
   compiler flag goes in `copts` of its target, and a missing test file in
   `data`.

4. Move each step that is left:

   | The step                                                                | What to use                                                                                                              |
   | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
   | makes a file that the build needs                                       | [a `genrule`](#turn-a-custom-step-into-a-rule)                                                                           |
   | does something for you, such as starting a server or filling a database | a program that you start with `dx run <label>`                                                                           |
   | uploads or publishes                                                    | a target from the [deploy rules](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md), with `dx deploy`      |
   | builds outside C or C++ code with CMake or Make                         | [`cmake_library` or `make_library`](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#cmake-and-make-projects) |

5. Compare the results: run the old build and `dx build`, and check that both
   make the same programs and run the same tests.

6. Delete the old build files, and change your CI and README to the `dx`
   commands.

## Turn a custom step into a rule

A rule tells Bazel how to make files from other files. `genrule` is the rule
for running one command. Take this step in a Makefile, which writes a C header
with the version in it:

```make
app/version.h: app/version.txt
	python3 app/make_version.py app/version.txt app/version.h
```

1. Add the rule to `app/BUILD.bazel`, with a library for the header:

   ```starlark
   load("@rules_dx//cc:defs.bzl", "cc_library")

   genrule(
       name = "version_header",
       srcs = ["version.txt"],
       outs = ["version.h"],
       cmd = "$(execpath :make_version_bin) $(execpath version.txt) $@",
       tools = [":make_version_bin"],
   )

   cc_library(
       name = "version",
       hdrs = ["version.h"],
   )
   ```

2. Write the other targets:

   ```sh
   dx generate --apply app
   ```

   This adds `make_version_bin`, the program target of `make_version.py`. Code
   with `#include "app/version.h"` now depends on the library.

3. Build it:

   ```sh
   dx build //app:version_header
   ```

Each part of the old step has its place:

| In the old build                                     | In the `genrule`                                       |
| ---------------------------------------------------- | ------------------------------------------------------ |
| Make prerequisites, CMake `DEPENDS`, Gradle `inputs` | `srcs`: every file the command reads                   |
| Make target, CMake `OUTPUT`, Gradle `outputs`        | `outs`: every file the command writes                  |
| The program it starts                                | `tools`, and `$(execpath <label>)` in `cmd`            |
| The command line                                     | `cmd`, where `$@` is the output file when there is one |

Follow these rules, or the step works on one machine only:

- Name every input. The command cannot see files that you leave out.
- Write only to `outs`. Never change a file in the source tree.
- Start programs that Bazel builds or downloads, not ones installed on your
  machine.
- Don't use the network, the time or a random number. Bazel reuses the result
  until an input changes.
- Write `$$` for a `$` that the shell should see.

Don't commit the generated file, and delete the old copy.

## Editors

Run `dx sync`. It fills `.cache/dx/ide/`, which the Python and TypeScript
settings in `.vscode/settings.json` point at. rust-analyzer uses the rules_rust
discover and flycheck launchers that `dx sync` copies to
`.cache/dx/ide/rust_analyzer/`. Other editors are on the
[Editors](editors.md) page.

## What to commit

- `MODULE.bazel`, `MODULE.bazel.lock` and `.bazelversion`
- `.bazelrc`, `REPO.bazel`, `.gitignore`, `.gitattributes` and `.envrc`
- every `BUILD.bazel`
- every lock file that dx wrote or changed, such as `pnpm-lock.yaml`
- `.dx/bazelrc`, `.dx/.gitattributes` and, when dx wrote it, `.dx/schema/`
- `third_party/rules_dx/`, when dx wrote it
- `AGENTS.md`, `.vscode/` and `.devcontainer/`
- `.github/workflows/` or `.gitlab-ci.yml`, and the agent files from `--agents`
- root tool configs such as `ruff.toml`, when you write or edit them

Do not commit the paths `dx init` adds to `.gitignore`. The full file list is
in [`dx init`](cli/commands/init.md).
