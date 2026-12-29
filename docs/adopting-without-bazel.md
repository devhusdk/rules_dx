# Adopting rules_dx Without Bazel Experience

This page helps you build and test a repo that has no Bazel files yet, and
move the steps of its Makefile, CMake, Gradle or Maven build.

You keep your manifests and lock files, and run `dx` where you ran `cargo`,
`pytest`, `npm`, `make`, `cmake`, `gradle` or `mvn`.

## Steps

1. Install `dx` as in the [tutorial](tutorial.md#install).

2. Move and rename your tests to match the
   [test layout](adopting-existing-bazel.md#test-layout). For example, Python
   tests are `tests/test_*.py` and Java tests go under `src/test/java/`.

3. From the repo root, set it up and try it:

   ```sh
   dx init
   dx sync
   dx build
   dx test
   ```

   `dx init` asks a few questions and lists the files before writing them.
   `dx sync` fills in what your editor needs.

4. If another tool reads every file below the root, exclude `bazel-*` in it.
   These are links to Bazel's build outputs. Without this, `vitest`, `tsc` and
   `pytest` run or check the files behind them. `jest` and `eslint` skip links.

   Vitest, in `vitest.config.ts`:

   ```ts
   import { configDefaults, defineConfig } from "vitest/config";

   export default defineConfig({
     test: { exclude: [...configDefaults.exclude, "bazel-*/**"] },
   });
   ```

   TypeScript, in `tsconfig.json`:

   ```json
   { "exclude": ["node_modules", "bazel-*"] }
   ```

   pytest, in `pyproject.toml`:

   ```toml
   [tool.pytest.ini_options]
   norecursedirs = [".*", "*.egg", "bazel-*", "build", "dist", "node_modules", "venv"]
   ```

   Sphinx, in `conf.py`:

   ```python
   exclude_patterns = ["bazel-*"]
   ```

5. If you have a Makefile, CMake files, a Gradle or Maven build, or npm
   scripts, [move your build scripts](#move-your-build-scripts).

6. Commit the files in [What to commit](#what-to-commit).

## What `dx init` writes

- `MODULE.bazel` makes the directory a Bazel module and tells Bazel to fetch
  the packages your lock files pin.
- `.bazelversion` and `.bazelrc` set the Bazel version and its settings.
- `BUILD.bazel` files, written from your manifests, tell Bazel what to build in
  each directory. `dx generate --apply` rewrites them.

## Example

A repo with `Cargo.toml`, `pyproject.toml` and `package.json` at the root:

```sh
dx init --apply
dx check --apply
dx test
dx test //pytools/...
```

`//pytools/...` limits the run to the `pytools` directory and everything under
it.

## Commands

| You ran                                                  | Run                 |
| -------------------------------------------------------- | ------------------- |
| `cargo build`, `npm run build`                           | `dx build`          |
| `cargo test`, `pytest`, `npm test`                       | `dx test`           |
| `cargo clippy`, `ruff check`, `ty`, `tsc`, `biome check` | `dx check`          |
| `ruff format`, `cargo fmt`, `biome format`               | `dx check --apply`  |
| `cargo update`, `uv lock --upgrade`, `npm update`        | `dx update --apply` |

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

A label names one thing Bazel can build, test or run: `//app:server` is the
target `server` in the directory `app`.

## Move your build scripts

`dx init` leaves your Makefiles, CMake files, Gradle and Maven builds and npm
scripts alone, so the old build keeps working while you move. It only moves
Gradle and Maven packages into `gradle/libs.versions.toml`
([Import](cli/commands/init.md#import)).

You or an AI agent can follow these steps:

1. List every step of the old build. `dx init --apply` names the Gradle and
   Maven plugins it could not move, with file and line.

2. Cross out the steps that only compile, link, test, lint, format or clean.
   `dx` already does those.

3. Run `dx build` and `dx test`, and fix what fails. A missing compiler flag
   goes in the target's `copts`, a missing test file in `data`.

4. Move what is left:

   | The step                                        | What to use                                                                                                              |
   | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
   | makes a file that the build needs               | [a `genrule`](#turn-a-custom-step-into-a-rule)                                                                           |
   | starts a server, fills a database and the like  | a program you start with `dx run <label>`                                                                                |
   | uploads or publishes                            | a target from the [deploy rules](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md), with `dx deploy`      |
   | builds outside C or C++ code with CMake or Make | [`cmake_library` or `make_library`](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#cmake-and-make-projects) |

5. Check that the old build and `dx build` make the same programs and run the
   same tests.

6. Delete the old build files, and switch your CI and README to `dx` commands.

## Turn a custom step into a rule

`genrule` runs one command to make files from other files. Take this Makefile
step, which writes a C header with the version in it:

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
       includes = ["."],
   )
   ```

2. Let `dx` write the other targets, then build. It writes `make_version_bin`
   for a script with an `if __name__ == "__main__":` block:

   ```sh
   dx generate --apply app
   dx build //app:version_header
   ```

`includes` lets code next to the header write `#include "version.h"`.

`srcs` lists every file the command reads, `outs` every file it writes, and
`tools` the programs it runs. In `cmd`, `$@` is the single output file.

Follow these rules, or the step works on one machine only:

- Name every input. The command can't see files you leave out.
- Write only to `outs`, never into the source tree.
- Run programs that Bazel builds or downloads, not ones installed on your
  machine.
- Don't use the network, the time or random numbers.
- Write `$$` for a `$` the shell should see.

Don't commit the generated file, and delete the old copy.

## Editors

`dx sync` sets up VS Code. For other editors, see [Editors](editors.md).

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
