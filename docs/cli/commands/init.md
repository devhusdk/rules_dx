# `dx init`

Use `dx init` to start a new rules_dx workspace, or to add dx to a tree you already have.

With `dx` installed as in the [tutorial](../../tutorial.md#install), run it in your directory and answer the questions:

```sh
dx init
dx init my-app
```

Then add your code and run [`dx check --apply`](check.md). It writes your `BUILD` files, formats your code and checks it. In a tree you already have, it formats the files you already wrote.

In a script, or when you know what you want, use the flags. This asks nothing:

```sh
dx init --apply
dx init --apply my-app
dx init --apply --agents claude --ci github
dx init --apply --accept-license visual-studio-build-tools
```

Run `dx init` again to see drift.

## Usage

```text
dx init [--apply] [--agents <list>] [--ci <provider>] [--no-generate] [--accept-license <id>] [dir]
```

At a terminal, `dx init` [asks what to write](#questions). Everywhere else it checks and writes nothing. `--apply` writes the files and asks nothing.

## Questions

`dx init` asks when stdin, stdout and stderr are all terminals. On Windows, a Git Bash window without ConPTY does not count as one. It never asks with `--apply`, `--quiet` or `--output json`, in CI, or when `TERM` is `dumb`. It then checks, or writes with `--apply`.

A flag you give answers its question. Each question starts at what init would pick:

| Question                              | Asked when                                                                     | Starts at                            | Flag               |
| ------------------------------------- | ------------------------------------------------------------------------------ | ------------------------------------ | ------------------ |
| Which directory should dx set up?     | The current directory has files and no `MODULE.bazel`                          | the current directory                | `[dir]`            |
| Which agent tools do you use?         | always                                                                         | the tools whose files exist          | `--agents`         |
| Which CI provider do you use?         | always                                                                         | the [provider init finds](#ci-files) | `--ci`             |
| Do you accept its terms?              | a language in the tree needs a [license](#licenses) that you have not accepted | no                                   | `--accept-license` |
| Run `dx generate --apply` after init? | always                                                                         | yes                                  | `--no-generate`    |

Move with the arrow keys, mark an agent tool with space, and press Enter to confirm. At a yes-or-no question, type `y` or `n` and press Enter. Enter alone takes the answer it starts at. Keys you press before a question appears do not answer it.

Init then lists every file it would create, change or delete, with the [patches from rules_dx](generate.md#patches-from-rules_dx). It prints the same command with flags, for PowerShell only when it says so, and asks `Write these files?`. This question has no default: type `y` or `n`. Yes does what that command does. No writes nothing and exits `1`.

Press Ctrl-C or Esc at any question to stop. Init then writes nothing and exits `130`. When another signal stops it, it exits with 128 plus the signal number, such as `143` for SIGTERM.

When every file is current, `dx init` asks nothing and prints the [check](#output). The same holds when only absent paths remain.

## Flags

| Flag                             | What it does                                                                                                                    |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `--apply`                        | Write the files instead of only checking.                                                                                       |
| `--agents <list>`                | Add the files of these agent tools, as a comma list: `claude`, `codex`, `gemini`, `copilot`.                                    |
| `--ci <provider>`                | Write the CI files of this provider: `github`, `gitlab` or `none`.                                                              |
| `--no-generate`                  | Write the files and the [patches from rules_dx](generate.md#patches-from-rules_dx), then stop before the rest of `dx generate`. |
| `--accept-license <id>`          | Accept this license id in `MODULE.bazel`. Outside a terminal, it needs `--apply`. Repeatable.                                   |
| `-o, --output text\|json`        | Choose the output format.                                                                                                       |
| `--workspace <dir>`              | Use this workspace directory.                                                                                                   |
| `-q, --quiet`                    | Hide summaries.                                                                                                                 |
| `-v, --verbose`                  | Show more logs.                                                                                                                 |
| `--color auto\|always\|never`    | Set color output.                                                                                                               |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                                                      |

## Scopes

One optional directory, relative to the workspace. It defaults to the current directory. Init creates it when it is missing. Bazel labels and patterns are not scopes. A second directory is a usage error.

The module name is the directory name, lowercased, with every run of other characters folded to `_`. For the current directory it is `my_project`. An absolute path, a `..` segment, a name with `%`, `$` or a backtick, or a name with no letter `a` to `z` fails before any file is written. To set up a directory whose name fails, run `dx init` inside it.

## New and existing trees

A directory is fresh when it is missing or holds only `.git`, `README*`, `LICENSE*`, `.gitignore`, `.gitattributes`, `.editorconfig`, `.github/` or `.gitlab-ci.yml`. In a fresh directory, init also writes a `MODULE.bazel` that depends on `rules_dx`. `MODULE.bazel` is the file where a Bazel module declares its name and dependencies.

## Where rules_dx comes from

The Bazel Central Registry does not have rules_dx. So `dx init --apply` adds an `archive_override` to `MODULE.bazel`, which makes Bazel download the source archive of the release:

```starlark
bazel_dep(name = "rules_dx", version = "<version>")

archive_override(
    module_name = "rules_dx",
    integrity = "<integrity>",
    strip_prefix = "rules_dx-<version>",
    urls = ["https://github.com/devhusdk/rules_dx/releases/download/v<version>/rules_dx-<version>.tar.gz"],
)
```

Init reads the three values from the release's `source.json`, so it needs network access. If it cannot read the file, it fails and writes nothing. If that version has no release, init says so and adds no override.

Init leaves your own override for `rules_dx` alone. To download from a mirror, set `DX_RELEASE_BASE_URL`, as for the [global shim](README.md#global-shim). The override then points at the mirror.

A tree with other files keeps its own `MODULE.bazel`. If it has none, init writes the same `MODULE.bazel` as in a fresh directory.

rules_dx needs its own patched Bazel, which `.bazelversion` names. Init writes that file when it is missing. When it names an older `devhusdk/` version, init updates it, and refreshes an existing `MODULE.bazel.lock` with that Bazel through `bazel mod deps --lockfile_mode=update`. If no `bazel` is that version, the refresh fails, or the refreshed lock would differ per host, init restores both files and fails, so you can run it again. When it names another Bazel, init keeps it, and [`dx status`](status.md) prints the version to write. A newer `devhusdk/` version stays too.

You choose no language up front. dx wires each language when its sources appear.

Init writes every path in the [fixed file set](#fixed-file-set). You can rerun `dx init --apply` at any time. It keeps your edits outside the parts dx owns.

When the writes succeed, `--apply` [imports](#import) the packages of an old build and runs `dx generate --apply` over the directory. That writes every `BUILD.bazel` file and every missing lockfile. A `BUILD.bazel` file declares the Bazel targets of one directory. The output and exit code then follow `dx generate`, unless an import failed. It does not run when a write or the lockfile refresh fails, or with `--no-generate`.

Some imports in your code may match no package and no target, or more than one. Init still writes every `BUILD.bazel` file, lists each of these imports with the line that fixes it, and exits `0`:

```text
csharp: //app:app: unresolved import "Acme.Tools"; ...; or add "# gazelle:dx_ignore_import csharp Acme.Tools" to app/BUILD.bazel
```

Fix them before you run `dx generate` or `dx check`: both fail until you do.

Init writes no `dx` tags in `MODULE.bazel`, and no `security.toml` or `license.toml`. Those are yours. When the repo uses ruff, biome or vale, it writes a root [`ruff.toml`, `biome.json` or `.vale.ini`](config.md#root-files) that extends the shipped config. Every language runs its default tools with the shipped config; see the [config reference](config.md). Init then writes the [`.dx` tree](generate.md#the-dx-tree) from the `dx` tags, or from the defaults when there are none, for the languages it finds.

## Import

`dx init` moves the packages of an old build into the one manifest per language that dx reads. It looks for the old files in every folder. A language that has its dx manifest already is skipped, and `dx init` names the old files it did not read while that language has no lock. For npm, Yarn and Bun projects the [lock](#npm-yarn-and-bun-locks) decides instead.

Some manifests are scripts, such as a `Gemfile`. dx reads only the plain form of these files. A file with variables, loops or conditions is imported too: dx writes the plain file, and keeps yours under a new name, such as `Gemfile.old`.

A `pyproject.toml` can hold only the settings of tools such as ruff. dx then writes a new one with those settings and the packages, and keeps yours as `pyproject.toml.old`.

Without `--apply`, the check names the files and starts nothing:

```text
would import app/pom.xml, pom.xml into gradle/libs.versions.toml
```

With `--apply`, dx asks the old build's own tool which packages and versions the projects use. This runs the code in those build files. It then writes the manifest and says on stderr what you must move by hand:

```text
wrote gradle/libs.versions.toml
dx: app/pom.xml:41: plugin org.jooq:jooq-codegen-maven; write a Bazel rule for it
```

- The import runs once. dx never reads the old files again. It changes none of them, except for the new name of a script. Delete them when you no longer need them.
- When projects ask for different versions of a package, the newest one moves, and dx names each project that had another.
- When an import fails, dx writes nothing for that language and gives the reason. The other languages still import, `dx generate --apply` still runs, and init exits non-zero.
- `--no-generate` imports nothing. A later `dx init --apply` does.

### .NET projects

The packages of every C# and F# project move into one `Directory.Packages.props` at the root. dx reads `.csproj` and `.fsproj` files, `packages.config` and `paket.dependencies`, with the props files they import:

```text
wrote Directory.Packages.props
dx: app/App.csproj: the local library lib/Old.dll; write a Bazel target for the file and list it in `deps`
```

- A version range or a floating version such as `1.*` becomes the version in `packages.lock.json`. Without that file, a range becomes its lowest version, and dx names a floating version for you to choose.
- .NET ignores a `packages.config` beside a project that starts with `<Project Sdk="...">`. dx leaves out its packages and names the file, so that you can delete it.
- For Paket, dx takes the versions in `paket.lock`. When that file is missing, run `paket install` first, or [leave out the folder](config.md#leave-out-a-folder).
- dx names each package source other than nuget.org, without its password.
- dx locks packages for one target framework. It names the other ones that your projects use, so that you can list them.
- When the new targets are written, dx copies the assembly name, `defines` and language version of each project to them, and for C# also the `nullable`, `unsafe` and documentation file setting. It takes the values for the target framework that it locks.
- Files that a project copies beside the program go to `content_files`, and embedded files go to `resources`.
- Implicit usings and `<Using>` items of a C# project go to a `GlobalUsings.cs` file in its folder. If you have a file with that name, dx writes `ImplicitUsings.cs`.
- A web project builds against ASP.NET, and its program finds `appsettings.json` when you run it with `bazel run`.
- Compiler warnings fail the build, also for an imported project. Fix them, or set `warnings_as_errors = False` on the target.
- dx names what you must still do by hand, such as listing files that come from another folder.
- A root `Directory.Packages.props` that you already have stays as it is. dx still reads your project files, and adds only the packages that the file lacks. The old file then becomes `Directory.Packages.props.old`.
- A root `Directory.Packages.props` with conditions or variables is kept as `Directory.Packages.props.old`.

### Maven, Gradle and sbt projects

The libraries of every Java, Kotlin and Scala project move into one `gradle/libs.versions.toml` at the root. dx reads `pom.xml`, `build.gradle`, `build.gradle.kts` and `build.sbt`, with their parents, properties and plugins:

```text
wrote gradle/libs.versions.toml
dx: app/build.gradle: build plugins: org.springframework.boot; use a Bazel rule for the ones you still need
```

- dx runs the Gradle in your `gradle/wrapper/gradle-wrapper.properties` and the sbt in your `project/build.properties`. It reads sbt 1 and newer.
- Gradle and sbt use the Java in `JAVA_HOME`, or else the `java` on your `PATH`. When that Java is too new or too old for your build, set `JAVA_HOME` to another one.
- dx compiles your code as Java 17, whatever version the old build names. For a newer one, up to 25, add a line such as `build --java_language_version=21` to `.bazelrc`.
- dx takes the versions that Gradle, Maven or sbt picks for you, such as those of a BOM (a list of versions that a project imports).
- A folder with both a `build.gradle` and a `pom.xml` is read as a Gradle project.
- A `gradle/libs.versions.toml` that you already have keeps its lines. While there is no `maven_install.json`, dx still reads your Gradle builds, adds the libraries that the catalog lacks and marks the BOMs that they use. The old file then becomes `gradle/libs.versions.toml.old`.
- dx reads your `~/.m2/settings.xml`, the `gradle.properties` and init scripts in your Gradle home, and the global settings and `repositories` in `~/.sbt`.
- dx names each repository other than Maven Central. The lock reads Maven Central. When the catalog lists a library of `androidx`, `com.android`, `com.google.android` or `com.google.firebase`, it also reads `https://maven.google.com`. When the name of a library has the word `gradle` in it, as in `jmh-gradle-plugin`, it takes what those repositories do not have from the Gradle plugin portal, `https://plugins.gradle.org/m2`. For any other repository, [list it in `MODULE.bazel`](https://github.com/devhusdk/rules_dx/blob/main/java/README.md#other-maven-repositories).
- Projects that build plugins for Gradle or sbt, such as `buildSrc`, are not imported. Neither are the libraries of Scala.js and Scala Native projects. dx builds your Scala code for the JVM, with Scala 2.13 unless you [choose another version](https://github.com/devhusdk/rules_dx/blob/main/scala/README.md#scala-versions).

Some code needs a target or a dependency that you write yourself. See [how dx sets up Java, Kotlin and Scala](generate.md) and add a dependency to `deps` with `# keep`:

- Templates that a build plugin turns into code, other than Twirl. Write a target that runs the template compiler.
- Twirl templates that use your own `TwirlKeys.templateImports`. Copy the list to `imports` of the `twirl_library`.
- A test class that a test in another module or source root uses. Move it to a folder that both depend on.
- Test files of a cross project where `shared/src/test` uses a file in `jvm/src/test` that uses `shared/src/test` back. Move the files to one of the two folders.
- A Scala import from a value, such as `import profile.api._`.
- A class that two of your libraries hold. Pick one with the line that `dx generate` prints.

### Conan and vcpkg packages

C and C++ packages come from the [Bazel Central Registry](https://registry.bazel.build), Bazel's public index of ready-made modules. dx looks up each package of your `conanfile.txt`, `conanfile.py` and `vcpkg.json` files there, and adds the ones it finds to `MODULE.bazel`:

```text
wrote MODULE.bazel
dx: vcpkg.json: libmagic 5.45; the Bazel Central Registry does not have it; build it with cmake_library or another rule of @rules_dx//cc:defs.bzl
```

- Your own `bazel_dep` lines stay. dx adds the modules that are missing, and names each module that you have at an older version than your packages ask for.
- When rules_dx or a new module needs a newer version of one you have, dx raises that line and says so, because Bazel would use the newer version anyway.
- Each `dx init --apply` reads these files again. Delete them when you no longer need them, or a `bazel_dep` you removed comes back.
- dx takes the version you ask for, or the next newer one that the registry has, and names each package whose version changed. A Conan range takes the version in `conan.lock`, or the newest one that fits. A vcpkg package without a version takes the one of your baseline.
- dx reads `conanfile.py` and does not run it. It names each line it can't read, such as a version from a variable.
- dx names what does not move: options, features, tools such as CMake, and packages from your own registry, user or channel.
- dx adds the packages to the `deps` of your targets from the headers you include. For a header it does not know, see [C and C++](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#dependencies).

### npm, Yarn and Bun locks

dx installs npm packages from one `pnpm-lock.yaml`. When the root has none, `dx init --apply` makes it from every `bun.lock`, `yarn.lock`, `npm-shrinkwrap.json` and `package-lock.json` in the repository, and keeps the versions they lock:

```text
wrote pnpm-lock.yaml
wrote pnpm-workspace.yaml
```

- A lock without a `package.json` in its folder is left alone, such as the `kotlin-js-store/yarn.lock` that Kotlin writes.
- A `package.json` that lists `workspaces` and has no lock is imported too. It gets the newest versions that fit its ranges.
- `pnpm-workspace.yaml` lists every project and workspace member. It also holds the settings that pnpm reads there, such as your `overrides`, `resolutions`, `catalog`, `trustedDependencies` and registries. Tokens and passwords are left out.
- When the root `package.json` has settings that move, dx writes a new one and keeps yours as `package.json.old`. The other `package.json` files stay as they are.
- dx names each locked version that `pnpm-lock.yaml` does not have, and each package with an install script. pnpm runs an install script only when you list the package under `allowBuilds` in `pnpm-workspace.yaml`.
- dx reads a `pnpm-lock.yaml` with `lockfileVersion` 9.0. pnpm 8 and older write an older one. dx then leaves that folder unwired and names it. Write the lock again with pnpm 9 or newer, then run `dx generate --apply`:

  ```sh
  pnpm install --lockfile-only
  ```

- A binary `bun.lockb` stops the import. Turn it into a `bun.lock` in its folder, then run `dx init --apply` again:

  ```sh
  bun install --save-text-lockfile --frozen-lockfile --lockfile-only
  rm bun.lockb
  ```

- A dependency that starts with `patch:`, `portal:` or `exec:` stops the import. The error says what to write instead. Change it, then run `dx init --apply` again.

## Build scripts

`dx init` leaves the scripts of an old build unchanged: Makefiles, `CMakeLists.txt`, `build.gradle`, `build.sbt`, `pom.xml`, justfiles, Taskfiles and the scripts in `package.json`. When a tree without a `MODULE.bazel` has any, init names the nearest one of each kind and the guide for moving them:

```text
dx leaves CMakeLists.txt, web/package.json unchanged; to move the commands to dx, see https://devhusdk.github.io/rules_dx/docs/adopting-without-bazel.html
```

With `--output json`, this is a `notice` with code `init_next_step`.

## Licenses

`--accept-license <id>` appends `dx_licenses.accept(ids = [...], terms_sha256 = {...})` to `MODULE.bazel` with each given id that no `dx_licenses.accept` tag lists yet. When no name binds the extension, it first adds `dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")`.

`terms_sha256` records the hash of each license's terms as `core/licenses/pins.json` pins them today. When the vendor changes the terms and rules_dx updates the pin, the build fails with `dx_licenses: terms of <id> changed: <url>; re-accept with <tag>` until you read the new terms and replace the tag. A tag with `ids` alone stays valid.

Only the root module's `dx_licenses.accept` tags count. A tag in a dependency's `MODULE.bazel` is ignored, so a dependency can never accept a license for you.

The ids are `android-sdk-license`, `apple-xcode-license`, `cuda-eula`, `visual-studio-build-tools` and `windows-sdk-buildtools`. An unknown id is a usage error. So is the flag without `--apply` when init does not ask.

When a language in the tree needs a license id on this host that is neither given nor in `MODULE.bazel`, `--apply` writes nothing and fails. At a terminal, `dx init` shows the id and a link to the terms, and asks. If you say no, it fails the same way:

```text
dx: init_failed: dx init: cc needs license visual-studio-build-tools; accept it with --accept-license visual-studio-build-tools
next: fix the problem above and run the command again.
```

## CI files

`--ci github` writes the three `.github/workflows` files. `--ci gitlab` writes one `.gitlab-ci.yml` that includes the GitLab template at the pinned rules_dx commit. `--ci none` writes no CI file.

Without `--ci`, init keeps the provider of an existing `.gitlab-ci.yml` or `.github/workflows/ci.yml`. Otherwise it picks `gitlab` when the `origin` remote URL names GitLab, and `github` in every other case.

With the GitHub files, `dx init --apply` ends with `next:` lines for the settings they need:

- require the `dx / dx-ci (aggregate)` check;
- set the `DX_REMOTE_CACHE` variable and the `BUILDBUDDY_API_KEY` secret;
- let Actions create and approve pull requests;
- set the `DX_UPDATE_APP_ID` and `DX_UPDATE_APP_PRIVATE_KEY` secrets.

The lines are fixed text. Init makes no network or `gh` calls.

The CI caller pins the `rules_dx` reusable workflow at a reviewed commit.

## Agent files

Init writes agent tool files only for the agents you choose or name with `--agents`. Without any, init writes the `AGENTS.md` block and no tool file. To add a tool's files later, run `dx init --apply --agents <tool>`. Running it again changes nothing.

Each agent gets the `dx worktree` hooks:

| Agent                      | Hooks file                                                     | Hooks                                     |
| -------------------------- | -------------------------------------------------------------- | ----------------------------------------- |
| Claude Code (`claude`)     | `.claude/settings.json`, and `CLAUDE.md`                       | all four                                  |
| Cursor                     | `.claude/settings.json`, through Third-Party Imports           | all four                                  |
| Codex (`codex`)            | `.codex/hooks.json`                                            | `guard`, after you trust it with `/hooks` |
| Gemini CLI (`gemini`)      | `.gemini/settings.json`                                        | `guard`, in a trusted folder              |
| GitHub Copilot (`copilot`) | `.github/copilot-instructions.md`, and `.github/hooks/dx.json` | `guard`                                   |

See [Hooks](worktree.md#hooks). The hooks run `dx`. On Windows, that also works in a Git Bash or MSYS2 shell.

Init also writes a marked block to `AGENTS.md` and creates the file when it is missing; see [Agent commands block](#agent-commands-block). With `--agents claude`, it writes `CLAUDE.md` with an `@AGENTS.md` import when the import is missing.

A new `.claude/settings.json` also carries a `permissions.allow` list for the read-only commands `dx check *`, `test *`, `build *` and `status *`. When a hooks file already exists, the missing hook and allow entries are added in place, and your other entries stay.

## Ignore files and editor settings

The `.gitignore` lists `target/`, `/bazel-*`, `node_modules/`, `__pycache__/`, `*.pyc`, `.gradle/`, `.venv/`, `/build/`, `/.cache/dx/`, `/.vscode/.rules_rust_analyzer/` and `/user.bazelrc`.
A folder line is left out when Git already tracks files in that folder, such as scripts in `build/`.

The `REPO.bazel` tells Bazel and dx which directories to skip:

```python
ignore_directories([
    "**/node_modules",
    "**/.venv",
    ".cache/dx",
])
```

Add your own directories to the list. `*` matches any name and `**` any number of directories. Write the list as plain strings: dx stops with an error when it is computed. dx also skips the directories in a `.bazelignore`, as Bazel does, and never changes that file.

If the `.gitignore` ignores a generated `.dx` file, it prints:

```text
dx: .gitignore hides generated .dx files; ignore only /.cache/dx/ so the others are committed
```

The editor settings point at the managed interpreter and tools, with host-native names. For Rust, they point rust-analyzer at the `rules_rust` discover and flycheck launchers that `dx sync` copies to `.cache/dx/ide/rust_analyzer/`. Discover and flycheck each use their own Bazel output base under `.cache/dx/ide/`. An output base is the directory where Bazel keeps its build outputs. The file watcher and search exclude `bazel-*` and `.cache/dx/ide/`. The settings configure language servers, not debuggers. See [Supported Surface](README.md#supported-surface).

## Output

The questions and the file list go to stderr. When init does not ask and you give no `--apply`, it checks every file it would write. It flags:

- a missing preset import;
- a non-semver `rules_dx` version in `MODULE.bazel`;
- an `AGENTS.md` without the current dx block;
- a hooks file that lacks dx hooks;
- a `CLAUDE.md` without the `@AGENTS.md` import.

It looks at the agent tool files only when they exist or `--agents` names their agent, so a deleted tool file is not drift.

A missing `.gitignore`, `REPO.bazel` or `MODULE.bazel`, or a missing file of an agent named with `--agents`, is missing drift. Any other planned file that is gone, such as `AGENTS.md`, `.vscode/settings.json` or `.github/workflows/ci.yml`, is absent.

When nothing is missing, stale, absent or invalid and the `rules_dx` version is valid, the check prints `init current: <module>` to stdout, naming the module that `MODULE.bazel` declares.

When only absent paths remain, it prints this to stderr and exits `0`:

```text
init absent: <paths> (run `dx init --apply` to recreate)
```

Otherwise it prints the parts that apply of this line to stderr, then the command to run. It names your directory when you gave one, `dx init <dir> --apply`:

```text
dx: init_failed: init drift: missing <paths>; stale <paths>; absent <paths>; <path> lacks hooks: <hooks>; CLAUDE.md lacks @AGENTS.md; invalid rules_dx version in MODULE.bazel ("<pin>")
next: run `dx init --apply`.
```

`--apply` adds the missing hooks to an existing hooks file. It does not fix an invalid `rules_dx` version: `dx upgrade --to <this dx version> --apply` rewrites the pin.

`--apply` checks every destination before the first write. These fail with `init_failed` and write nothing: a path whose parent is a file, such as a `.vscode` file; an unreadable hooks file; an `AGENTS.md` with a begin marker and no end marker.

`--apply` then writes every file. It prints `wrote <path>` to stdout for each file it creates or refreshes, including `wrote AGENTS.md` when the block changes and `wrote CLAUDE.md` when the import is added. For each scaffold file that already exists and is kept, it prints this to stderr:

```text
dx: <path> (absent-only, left untouched)
```

`--quiet` hides the stdout lines. The stderr lines still print. When a write fails, `--apply` still lists the files it already wrote, then the `init_failed` error. Closing stdout early does not stop the writes.

`--output json` prints one event per line on stdout. The [stream rules](README.md#output) apply. The check reports absent paths as an `init_absent` notice and the plan as `init_plan` events; see [Init plan](#init-plan).

```sh
dx init --apply --output=json
```

With `--apply`, the events are:

- `change` for each file. `kind` is `create`, `modify` or `delete`, and `effect` is `applied`. A file that is kept has `effect` `refused` and `reason` `exists`.
- `notice` with code `wiring` for each stderr note, and with code `init_next_step` for each next step.
- `error` when init fails, after the changes it already made.

`--apply` runs in the phases `files`, `import` and `generate`, and then `attributes` when the import found settings for the new targets. An `init_import` notice names each thing the import could not move, and without `--apply` each import it would run. Each has a `phase_started` and a `phase_finished` event. The events of the `generate` phase are those of [`dx generate`](generate.md). With a `<dir>`, their paths start at that directory. `--no-generate` has no phases.

`dx init` writes no reports.

## Exit codes

| Code  | Meaning                                                                                                                                                           |
| ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`   | The check passed, perhaps naming absent paths on stderr, or `--apply` succeeded.                                                                                  |
| `1`   | The check found drift, `--apply` failed on content dx refuses, an import failed, a needed license id is not accepted, or you answered no to `Write these files?`. |
| `2`   | Usage error, including an extra positional, an unknown flag, or an invalid directory.                                                                             |
| `36`  | `--apply` could not read, write or start something.                                                                                                               |
| `130` | You stopped at a question. Nothing was written.                                                                                                                   |
| `141` | `--apply` wrote every file but stdout closed early.                                                                                                               |

## Fixed file set

`dx init --apply` writes these paths. The "dx owns" column says what dx still
touches after you edit the file:

- `whole`: dx rewrites the whole file to match the running dx. Do not edit it.
- `extends`: the file extends a base dx owns. Git ignores it until you edit it. After that it is yours, and dx rewrites only the base.
- `keys`: the file is yours. dx sets only its own keys; comments, other keys and order stay.
- `block`: the file is yours. dx rewrites only its marked block.
- `lines`: the file is yours. dx adds its missing lines and leaves the rest.
- `pin`: the file is yours, except the rules_dx pin dx keeps current.
- `once`: dx writes the file when it is missing and never rewrites it.

`dx status --files` lists every planned file with its label and state.

A file that dx creates and whose format has comments starts with a one-line `dx:` comment that says what dx does to it. JSON and Markdown files and `.bazelversion` have none. A file that already exists keeps its bytes.

| Path                                         | dx owns | What `dx init --apply` updates                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| -------------------------------------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `.dx/bazelrc`                                | whole   | Generated from the files in the tree and the `dx` tags in `MODULE.bazel`; commit it like a lockfile. [`dx check`](check.md) fails when the committed copy is missing or differs. Rewritten when it differs, by `dx init --apply`, `dx upgrade --apply` and every other dx command except `status`, `completion` and `worktree`. It names the families found in the tree and the tags in `--repo_env=DX_FAMILIES`, and your own tool configs in `--repo_env=DX_CONFIGS`. From these and the tags, `@rules_dx//config` defaults to the policy of the workspace, to each root tool config such as `ruff.toml`, and to `off_tool` for each tool no selected family runs, so Bazel never fetches it. A `--@rules_dx//config:` flag in your root `.bazelrc` wins. Go builds with cgo only when a language found in the tree or named by a tag needs a C or C++ toolchain. Add `dx.tools(language = "cc")` to `MODULE.bazel` to use cgo in a repository without C files. Until `.dx/bazelrc` names such a language, a `cc_*` target or a Go target with `cgo = True` fails and tells you to run `dx init --apply`. When the tree or a tag names a language, it also sets `--repo_env=DX_LANG_SETTINGS_OFF=` to those of Go, Python, Rust and Scala that it does not have, so Bazel does not fetch their rule sets for the settings alone. |
| `.dx/.gitattributes`                         | whole   | Marks the files dx writes in `.dx/` as generated, so GitHub collapses them in pull request diffs, and GitLab too when the repo has a `.gitlab-ci.yml`. It works next to a root `.gitattributes` of your own. Commit it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `.dx/schema/`                                | whole   | The JSON Schema of `security.toml` and of `license.toml`, each written only while the file has the `#:schema ./.dx/schema/...` line. Commit it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `.bazelrc`                                   | lines   | Created when missing. A `try-import %workspace%/.dx/bazelrc` line is added at the top when no line names it, with `common --registry=https://bcr.bazel.build` below it when nothing sets `--registry`, and `try-import %workspace%/user.bazelrc` at the bottom when no line names it. Other lines stay.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `MODULE.bazel`                               | lines   | Written in a fresh directory. Gets the [`archive_override` for `rules_dx`](#where-rules_dx-comes-from). Gets a `bazel_dep` line for each [Conan or vcpkg package](#conan-and-vcpkg-packages) that moves. A `bazel_dep` older than the version the build needs is raised to that version, and dx names it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `.bazelversion`                              | pin     | Written when missing. Only an older `devhusdk/` version is updated, together with an existing `MODULE.bazel.lock`. Any other version is kept.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `.gitignore`                                 | lines   | Written when missing. An existing file gets each line of the list above that no line covers appended. The lines between `# dx:begin` and `# dx:end` name the root tool configs dx makes; every dx command that writes `.dx/bazelrc` keeps them current.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `REPO.bazel`                                 | lines   | Written when missing. An existing file gets each pattern of the list above that no pattern covers added to its `ignore_directories`. The rest stays.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `djlint.toml`                                | once    | Written only in a new workspace that has no templates. It turns on [template formatting](quality-tools.md#templates).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `.envrc`                                     | once    | Written when missing. Never rewritten. Holds `PATH_add .cache/dx/bin` and `watch_file .cache/dx/current`; it never runs dx. When the file exists, `dx init --apply` prints those two lines to add to it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `.vscode/extensions.json`                    | once    | Written when missing. Never rewritten.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `.cache/dx/config/`                          | whole   | Generated, not committed: a `base.<ext>` for each tool of a language found in the tree, and a `root.<ext>` for each root file dx makes. dx removes the files under `.dx` that it does not generate.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `.vale.ini`, `biome.json`, `ruff.toml`       | extends | Written when a language in the tree uses the tool and you have no root config for it. dx deletes an unedited one when no language uses the tool.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `BUILD.bazel`                                | once    | Written when the root has neither `BUILD` nor `BUILD.bazel`. Never rewritten.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `.devcontainer/devcontainer.json`            | pin     | Written when missing. Only the `image` and the bazel feature version are updated, and only while they still name the image and feature dx wrote. Another image or feature is kept.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `.gitattributes`                             | once    | Written when missing. Never rewritten. `.gitattributes` sets `* text=auto eol=lf` and CRLF for `*.bat`, `*.cmd` and `*.ps1`. It also marks `MODULE.bazel.lock` and the lock files of the package ecosystems dx supports as generated, so GitHub collapses them in pull request diffs. GitLab does so too when you pass `--ci gitlab`, or when dx finds `.gitlab-ci.yml` or a GitLab `origin` remote. An existing file gets no marks for lock files.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `.vscode/settings.json`                      | once    | Written when missing. Never rewritten.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `.github/workflows/ci.yml`                   | pin     | Written when missing. Only the `uses:` pin of the rules_dx workflow is updated.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `.gitlab-ci.yml`                             | pin     | Written with `--ci gitlab` when missing. Only the commit in the template `remote:` URL is updated.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `.github/workflows/dx-update.yml`            | once    | Written when missing. Never rewritten.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `.github/workflows/release.yml`              | pin     | Written when missing and a BUILD file calls `deployment` or a `*_deploy` macro from `@rules_dx//deploy:defs.bzl`; run init again after adding the first one. Init reads the text of the BUILD files, because it runs before Bazel can load the repo. A deployment made by your own macro is not found: [`dx status --files`](status.md) then lists the file as `absent`. Only the `uses:` pin is updated. Calls `reusable-release.yml` on `v*` tags. A `workflow_dispatch` takes `publish` (default `false`), so a branch dispatch only plans and dry-runs. Existing files keep their triggers; add `publish` by hand.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `AGENTS.md`                                  | block   | Created when missing. Only the text between `<!-- dx:begin -->` and `<!-- dx:end -->` is rewritten.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `CLAUDE.md`                                  | lines   | Created when missing and `--agents=claude` is given. `@AGENTS.md` is added when the import is missing.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `.github/hooks/dx.json`                      | keys    | Created when missing and `--agents=copilot` is given; missing hook entries are merged in place.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `.github/copilot-instructions.md`            | lines   | Created when missing and `--agents=copilot` is given. A line pointing at `AGENTS.md` is added when the file does not mention it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `.claude/settings.json`                      | keys    | Written when missing and `--agents=claude` is given. When it exists, the missing hooks and `permissions.allow` entries are added in place.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `.codex/hooks.json`, `.gemini/settings.json` | keys    | Written when missing and the matching `--agents` value is given. When they exist, the guard hook is added if it is missing.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |

`.vscode/extensions.json` recommends the Bazel extension, plus the editor extension for each language with files in the tree (Python for `.py`, Go for `.go`, and so on). Edit the file to change the list. To get the current list or settings from dx, delete the file and run `dx init --apply`.

Check reports a missing essential path or a stale path as drift, and exits `1`. It reports any other missing planned path as absent and exits `0`. An old pin in `.github/workflows/ci.yml` is stale. Deleting a tool file stops check from reporting it, and `dx init --apply` does not write it again unless you pass `--agents`. `dx init --apply` recreates an absent path. To opt out of the preset, comment out its import (see
[Bazel preset](#bazel-preset)).

## Init plan

When the root has a `MODULE.bazel`, the check also prints a read-only plan of
what adding rules_dx would change, read from the declared files. It runs no Bazel
and writes nothing. A toolchain is the set of tools Bazel picks to build one language
for one platform. Sections:

- `override conflicts`: a `*_override` you own on a rules_dx dependency.
- `toolchain conflicts`: a `python.toolchain` tag of `rules_python`. rules_dx's Python is used
  until you [register yours](https://github.com/devhusdk/rules_dx/blob/main/python/README.md#toolchain).
- `bazelrc conflicts`: a line in the root `.bazelrc`, or a file it imports through
  `%workspace%/`, that exactly repeats a flag line the dx preset owns. dx
  does not import the preset while the root file repeats it, so drop the line.

Each finding names the file and line, including `include()`d `.MODULE.bazel` files.
Findings are advice and never change the exit code. When the tree is current, the plan
is printed only if it has findings or notes, and it ends without a `next:` step.

With `--output=json`, the plan is one `init_plan` event per finding instead of text, with
`kind` (`override_conflict`, `toolchain_conflict`, `bazelrc_conflict`),
`subject`, `before`, `after`, `path`, `line` (left out when unknown) and `hint`. Plan notes, such as a `MODULE.bazel` that could not be compared, are `notice` events
with code `init_plan_partial`.

## Agent commands block

`dx init --apply` writes this block between `<!-- dx:begin -->` and
`<!-- dx:end -->` markers in `AGENTS.md`:

```text
<!-- dx:begin -->
- Start: in a checkout only you use (a cloud session, a container, your tool's own worktree), work there. In a shared one, run `dx worktree add <branch>`, work in the slot it prints, then `dx worktree release`.
- Fix first: `dx check --apply <paths>`.
- Then verify: `dx test <paths>`.
- Before a PR: `dx check <paths>`. CI runs the full gate.
- One file: `dx test <file>`.
- One test: `dx test <label> -- --test_filter=<name>`.
- Read the `--output=json` result.
- Lint config: edit the tool's own root file; for tools without extends, run `dx config override <tool>`; never edit `.dx/` (generated, drift-checked).
<!-- dx:end -->
```

An existing file gets the block appended. A block that is out of date is
replaced. Text outside the markers is never touched, and CRLF files keep CRLF.
A begin marker without an end marker is an error and the file is left as is.
`dx status` reports a missing or out-of-date block, a missing `@AGENTS.md`
import, and a missing hook in its `init` check.

## Launcher

`dx init` writes no launcher, wrapper or pin file: no `dx`, `tools/dx.cmd`, `tools/bazel`, `tools/bazel.bat` and no `.dx/pins`.

Install `dx` once. At start it reads the version of the `bazel_dep` named `rules_dx` in `MODULE.bazel`, downloads that release into `<cache>/bin/<version>/`, checks it against the sha256 in `MODULE.bazel.lock`, and runs it. No Bazel server starts. Commit `MODULE.bazel.lock`: without a sha256 for that version in it, `dx` runs through Bazel, which adds it.

`<cache>` is `DX_CACHE_DIR`, else `$XDG_CACHE_HOME/dx`, else `~/.cache/dx` (`%USERPROFILE%\.cache\dx` on Windows).

```text
dx --version
dx check //...
```

Binaries exist for Linux, macOS and Windows, each on x86_64 and arm64.

`DX_VERSION` sets the version and wins over `MODULE.bazel`. It needs `DX_SHA256`, the sha256 of that binary from `dx-sha256sums.txt` of the release. It is the sha256 of the binary, not of the archive it downloads in.

If a cached binary changed, `dx` refuses to run it and prints the command that deletes it. Run that command, then run `dx` again.

Write the version of the `rules_dx` dep as a plain string. With two such deps or a computed version, `dx` runs through Bazel, which is slower to start. With no such dep, `dx` stops and prints the line to add.

In the rules_dx repository itself, and when `MODULE.bazel` has your own `local_path_override`, `git_override` or `archive_override` for `rules_dx`, `dx` never downloads a release binary. It builds dx from source with `bazel run`. The [global shim](README.md#global-shim) section says which build each command runs in the rules_dx repository.

In a repo where `dx init --apply` has run, `bazel run @rules_dx//dx/launch:dx -- <args>` runs dx with nothing installed. Before that, Bazel lacks the [patches from rules_dx](generate.md#patches-from-rules_dx) and fails.

Set `DX_RELEASE_BASE_URL` to download from a mirror: `<url>/v<version>/dx-<os>-<arch>.tar.gz` (`.zip` for Windows), `https://` or `http://` to `127.0.0.1`, `[::1]` or `localhost`.

## Git hooks

Init and `dx worktree add` do not install Git hooks. For a commit or push hook, write a plain hook or use a hook tool, and have it
run:

```sh
dx check //...
```

Enforce the same check in CI. See [GitHub CI](../../github-ci.md).

## Existing Bazel repos

To adopt `rules_dx` in a repo that already uses upstream rules, see
[Adopting rules_dx In An Existing Bazel Repo](../../adopting-existing-bazel.md).

## Bazel preset

`dx init --apply` writes the execution preset to one generated file, `.dx/bazelrc`,
and puts a `try-import %workspace%/.dx/bazelrc` line at the top of the root
`.bazelrc` (created when missing; its other bytes, BOM and line endings stay as
they are) and `try-import %workspace%/user.bazelrc` at the bottom when no line
names `user.bazelrc`. Commit `.dx/bazelrc`, so plain `bazel` on a fresh clone
builds with the same flags as CI. Before each command, dx writes it when it is
missing or out of date. Plain `bazel` skips the import while the file does not exist.
[Bazel preset](https://devhusdk.github.io/rules_dx/docs/bazel-preset.html) lists every line it writes.

- With the import, dx adds `common --registry=https://bcr.bazel.build`, unless the repository
  already sets a `--registry` of its own. A registry in your own `~/.bazelrc` then comes last. See
  [Registries](update.md#registries).
- Opt out of the preset by commenting its import out (`# try-import ...`); the
  file may then be deleted. The import is added only when no line, active or
  commented, names `.dx/bazelrc`.
- `dx check` fails when git tracks a `.bazelrc` that imports `.dx/bazelrc` and
  does not track both `.dx/bazelrc` and `.dx/.gitattributes`, when a tracked
  copy is stale or edited, or
  when git tracks a file in `.cache/dx/`.
- If the root `.bazelrc` repeats lines the preset owns, or is a symlink, apply
  prints a note and adds no import.
- Warnings are errors in the rules_dx wrappers. Set `warnings_as_errors = False`
  on a target to allow them there.
- Machine-specific flags go in `user.bazelrc`:

  ```sh
  echo 'common --disk_cache=~/.cache/bazel-disk' >> user.bazelrc
  echo 'common --remote_cache=grpcs://cache.example.com' >> user.bazelrc
  echo 'common --credential_helper=cache.example.com=%workspace%/tools/cache-helper.sh' >> user.bazelrc
  echo 'build --jobs=8' >> user.bazelrc
  ```
