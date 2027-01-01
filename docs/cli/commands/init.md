# `dx init`

Use `dx init` to start a new rules_dx workspace, or to add dx to a tree you already have.

With `dx` [installed](../../tutorial.md#install), run it in your directory and answer the questions:

```sh
dx init
dx init my-app
```

Then add your code and run [`dx check --apply`](check.md). It writes your `BUILD` files, formats your code (including files you already had) and checks it.

In a script, or when you know what you want, use flags. This asks nothing:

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

At a terminal, `dx init` [asks what to write](#questions). Elsewhere it checks and writes nothing.

## Questions

`dx init` asks when stdin, stdout and stderr are terminals. It never asks with `--apply`, `--quiet` or `--output json`, in CI, or when `TERM` is `dumb`. A Windows Git Bash window without ConPTY is not a terminal.

It asks which directory to set up, which agent tools you use (`--agents`), which CI provider (`--ci`), whether to accept any [license](#licenses) your tree needs (`--accept-license`), and whether to run `dx generate --apply` afterwards (`--no-generate`). A flag answers its question.

Use arrows, space to mark, Enter to confirm, and `y` or `n` for yes-or-no. Init then lists every file it would create, change or delete, prints the matching flag command, and asks `Write these files?`, which has no default. No writes nothing and exits `1`. Ctrl-C or Esc writes nothing and exits `130`; another signal exits with 128 plus its number.

When every file is current, or only absent paths remain, it asks nothing and prints the [check](#output).

## Flags

| Flag                    | What it does                                                                                   |
| ----------------------- | ---------------------------------------------------------------------------------------------- |
| `--apply`               | Write the files instead of only checking.                                                      |
| `--agents <list>`       | Add the files of these agent tools, as a comma list: `claude`, `codex`, `gemini`, `copilot`.   |
| `--ci <provider>`       | Write CI files for `github`, `gitlab` or `none`.                                               |
| `--no-generate`         | Write the files and the [patches from rules_dx](generate.md#patches-from-rules_dx), then stop. |
| `--accept-license <id>` | Accept this license id in `MODULE.bazel`. Repeatable. Outside a terminal, it needs `--apply`.  |

The [global flags](README.md) work too.

## Scopes

One optional directory, relative to the workspace, defaulting to the current one. Init creates it if missing. Labels and patterns are not scopes, and a second directory is a usage error.

Init refuses your home directory, where it would edit your own agent and shell files. Name a directory, such as `dx init app`.

The module name is the directory name, lowercased, with other characters folded to `_` (`my_project` for the current directory). An absolute path, a `..` segment, a name with `%`, `$` or a backtick, or with no letter fails before anything is written.

## New and existing trees

A directory is fresh when it is missing or holds only `.git`, `README*`, `LICENSE*`, `.gitignore`, `.gitattributes`, `.editorconfig`, `.github/` or `.gitlab-ci.yml`. There, and in any tree without one, init writes a `MODULE.bazel` (where a Bazel module declares its name and dependencies) that depends on `rules_dx`.

The Bazel Central Registry does not have rules_dx. So init adds an `archive_override` to `MODULE.bazel`, which makes Bazel download the source archive of the release:

```starlark
bazel_dep(name = "rules_dx", version = "<version>")

archive_override(
    module_name = "rules_dx",
    integrity = "<integrity>",
    strip_prefix = "rules_dx-<version>",
    urls = ["https://github.com/devhusdk/rules_dx/releases/download/v<version>/rules_dx-<version>.tar.gz"],
)
```

Init reads the values from the release's `source.json`, so it needs network access. If it can't read the file, it fails and writes nothing. If the version has no release, it says so and adds no override. It leaves your own override for `rules_dx` alone. To use a mirror, set `DX_RELEASE_BASE_URL`, as for the [global shim](README.md#global-shim).

rules_dx needs its own patched Bazel, named in `.bazelversion`. Init writes it when missing, and moves an older `devhusdk/` version up (refreshing `MODULE.bazel.lock`; if that fails, both files are restored). It keeps any other Bazel, and [`dx status`](status.md) prints the version to write.

rules_dx runs Python 3.12. When the `requires-python` of a `pyproject.toml` leaves it out, init adds `python.toolchain` with the lowest [other version](https://github.com/devhusdk/rules_dx/blob/main/python/README.md#toolchain) that every project allows. If no version fits them all, init names the projects and writes nothing.

You choose no language up front; dx wires each one when its sources appear. You can rerun `dx init --apply` at any time: it keeps your edits outside the parts dx owns.

With `--apply`, after writing the [files](#fixed-file-set), init [imports](#import) an old build's packages and runs `dx generate --apply`, which writes the `BUILD.bazel` files (the targets of each directory) and missing lockfiles. The output and exit code then follow `dx generate`, unless an import failed. A tree without `MODULE.bazel.lock` starts from the lookups rules_dx already made, so Bazel does not repeat them.

An import in your code that matches no package, or several, is listed with the line that fixes it, and init still exits `0`:

```text
csharp: //app:app: unresolved import "Acme.Tools"; ...; or add "# gazelle:dx_ignore_import csharp Acme.Tools" to app/BUILD.bazel
```

Fix them before `dx generate` or `dx check`, which fail until you do.

Init writes no `dx` tags, `security.toml` or `license.toml`; those are yours. Every language runs its default tools with the shipped [config](config.md).

## Import

`dx init` moves an old build's packages into the one manifest per language that dx reads. It looks in every folder, and skips a language that already has its dx manifest, naming the old files it did not read while that language has no lock. Without `--apply` it only names the files:

```text
would import app/pom.xml, pom.xml into gradle/libs.versions.toml
```

With `--apply`, dx asks the old build's own tool which packages and versions the projects use, which runs code from your build files. It writes the manifest and says what you must move by hand:

```text
wrote gradle/libs.versions.toml
dx: app/pom.xml:41: plugin org.jooq:jooq-codegen-maven; write a Bazel rule for it
```

- The import runs once and leaves the old files in place. Delete them when you no longer need them.
- When projects ask for different versions of a package, the newest wins and dx names the others.
- When a language's import fails, nothing is written for it; the rest continues and init exits non-zero.
- A Maven or Gradle repository that does not give a clear answer (429, 5xx, 401, 403, no connection) fails the Java import and names what it could not fetch, because the catalog would miss libraries. A Maven download that answers 408, 429, 500, 502, 503 or 504 is retried for about a minute, waiting at least as long as `Retry-After` says.
- `--no-generate` imports nothing. A later `dx init --apply` does.
- A script manifest with variables, loops or conditions (such as a `Gemfile`), or a `pyproject.toml` with only tool settings, is kept as `*.old` and a plain one is written.
- For a `Gemfile`, Bundler runs it with the Ruby dx pins to list its direct gems, including those your `gemspec` needs at run time. Gems of your repository (`gemspec`, `path:`) are not fetched: you depend on their targets, and `dx generate` finds code in their `lib` folders. dx names the ones it can't place. When Bundler fails, dx prints its reason and leaves your `Gemfile` as it is.

### .NET projects

The packages of all C# and F# projects (`.csproj`, `.fsproj`, `packages.config`, `paket.dependencies`, and imported props) move into one root `Directory.Packages.props`:

```text
wrote Directory.Packages.props
dx: app/App.csproj: the local library lib/Old.dll; write a Bazel target for the file and list it in `deps`
```

- Ranges and floating versions take the version in `packages.lock.json`. Without that file, a `[` range takes its lowest version, and dx names floating versions for you to choose. For Paket, dx uses `paket.lock`; run `paket install` if it is missing, or [leave out the folder](config.md#leave-out-a-folder).
- dx copies assembly names, `defines`, language version, `nullable`, `unsafe`, content files, resources, `InternalsVisibleTo` and implicit usings (to `GlobalUsings.cs`, or `ImplicitUsings.cs`) to the new targets.
- Compiler warnings fail the build. Fix them, or turn off one with `nowarn`, such as `nowarn = ["CS0219"]`. To let all warnings of a target pass, set `treat_warnings_as_errors = False`.
- dx locks one target framework and names the others, and names package sources other than nuget.org.
- An existing root `Directory.Packages.props` only gets the missing packages; one with conditions or variables is replaced. When dx changes the file, it keeps yours as `Directory.Packages.props.old`.

### Maven, Gradle and sbt projects

Libraries from `pom.xml`, `build.gradle`, `build.gradle.kts` and `build.sbt` move into `gradle/libs.versions.toml`:

```text
wrote gradle/libs.versions.toml
dx: app/build.gradle: build plugins: org.springframework.boot; use a Bazel rule for the ones you still need
```

- dx runs your Gradle wrapper version or sbt (1 or newer) with `JAVA_HOME` or `java` on `PATH`; set `JAVA_HOME` if it doesn't fit your build. Your Maven, Gradle and sbt user settings apply.
- A `gradle/libs.versions.toml` you already have keeps its lines. While there is no `maven_install.json`, dx still reads your Gradle builds, adds the libraries the catalog lacks and marks the BOMs they use. The old file becomes `gradle/libs.versions.toml.old`.
- dx writes what each project needs at run time into the `runtime` and `testRuntime` [bundles](generate.md) of the catalog, and its annotation processors into `annotationProcessor` and `testAnnotationProcessor`. Without `annotationProcessorPaths`, a Maven module runs Lombok, MapStruct, Immutables and the Hibernate and Spring Boot processors from its dependencies, so dx lists those too.
- Android projects need no Android SDK or NDK for the import. `externalNativeBuild` is not imported, and dx names each project that has one.
- For each Android module, dx writes a `BUILD.bazel` with `android_resources` and, for an application, `android_apk`. `android_resources` depends on the module's libraries, so resources and themes from AARs resolve. It never replaces a `BUILD.bazel` you have. `src/main/assets` becomes `assets`. `android_apk` keeps your `minSdk`, down to 21; a lower one is an error until you raise it. `productFlavors`, `buildTypes` settings, `src/debug` and `src/release` are not imported, and dx names each one.
- Compiler arguments become `javacopts`. The JVM arguments, system properties and environment of your unit tests become `jvm_flags` and `env` on the test targets. dx adds them to targets that don't set the attribute yet, and names what it can't move, such as paths on your machine, secrets, Failsafe settings, Kotlin compiler options and filtered resources.
- Code compiles as Java 17. For newer (up to 25), add `build --java_language_version=21` to `.bazelrc`.
- The lock reads Maven Central, Google Maven for Android libraries and the Gradle plugin portal for Gradle ones. dx writes other repositories your Gradle or Maven build declares to `MODULE.bazel`; add [credentials or later ones](https://github.com/devhusdk/rules_dx/blob/main/java/README.md#other-maven-repositories).
- A folder with both Gradle and Maven files is read as Gradle. Build plugin projects and Scala.js or Native libraries are skipped. Scala builds for the JVM, with 2.13 unless you [choose another](https://github.com/devhusdk/rules_dx/blob/main/scala/README.md#scala-versions).

You may need to write a target, or add a dep with `# keep`, for: templates from a build plugin other than Twirl, custom `TwirlKeys.templateImports` (copy them to the `twirl_library` `imports`), tests that use another module's test classes (move them to a shared folder), Scala imports from a value, and classes two libraries share (`dx generate` prints the line).

### Conan and vcpkg packages

Packages from `conanfile.txt`, `conanfile.py` and `vcpkg.json` are looked up in the [Bazel Central Registry](https://registry.bazel.build), Bazel's public module index, and added to `MODULE.bazel`:

```text
wrote MODULE.bazel
dx: vcpkg.json: libmagic 5.45; the Bazel Central Registry does not have it; build it with cmake_library or another rule of @rules_dx//cc:defs.bzl
```

- dx takes your version or the next newer one there, and names each change. Your own `bazel_dep` lines stay unless the build needs a newer version; dx only names one that is older than your packages ask for.
- Each `dx init --apply` reads these files again, so delete them once you no longer need them.
- `conanfile.py` is read, not run. dx names what it can't read or move: options, features, tools and private packages.
- Headers you include become `deps`. For others, see [C and C++](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#dependencies).

### npm, Yarn and Bun locks

dx installs npm packages from one `pnpm-lock.yaml`. When the root has none, `--apply` builds it from every `bun.lock`, `yarn.lock`, `npm-shrinkwrap.json` and `package-lock.json`, keeping the locked versions, and writes `pnpm-workspace.yaml` with your members and pnpm settings (without tokens).

- dx names versions it couldn't keep and packages with install scripts; list those under `allowBuilds` to run them.
- A root `package.json` with settings that move is kept as `package.json.old`.
- A `pnpm-lock.yaml` older than `lockfileVersion: 9.0` is not wired. Rewrite it with pnpm 9 or newer (`pnpm install --lockfile-only`), then run `dx generate --apply`.
- A binary `bun.lockb` stops the import. Convert it, then run init again:

  ```sh
  bun install --save-text-lockfile --frozen-lockfile --lockfile-only
  rm bun.lockb
  ```

- `patch:`, `portal:` and `exec:` dependencies stop the import; the error says what to write instead.

## Build scripts

Init leaves old build scripts (Makefiles, `CMakeLists.txt`, `build.gradle`, justfiles, `package.json` scripts and so on) alone. In a tree without `MODULE.bazel` it names them and links the [migration guide](../../adopting-without-bazel.md); with `--output json` this is an `init_next_step` notice.

## A module without rules_dx

If your `MODULE.bazel` has no `bazel_dep` for `rules_dx`, `dx init --apply` prints the line to add and accepts no license. Add the line, then run the same command again.

## Licenses

Some toolchains need you to accept the vendor's license: `android-sdk-license`, `apple-xcode-license`, `cuda-eula`, `visual-studio-build-tools` and `windows-sdk-buildtools`. `--accept-license <id>` adds a `dx_licenses.accept(ids = [...], terms_sha256 = {...})` tag to `MODULE.bazel`. Only your root module's tags count. An unknown id is a usage error.

On Windows, every workspace needs `visual-studio-build-tools`, whatever its languages: the tools `dx check` runs are built with MSVC. Init never accepts it for you. A workspace set up on Linux or macOS doesn't have it, so the first build on Windows that needs it fails and prints the flag to run.

When the terms change, the build fails with `dx_licenses: terms of <id> changed: <url>; re-accept with <tag>` until you replace the tag.

If your tree needs a license you haven't accepted, `--apply` writes nothing and fails (at a terminal it asks first):

```text
dx: init_failed: dx init: cc needs license visual-studio-build-tools; accept it with --accept-license visual-studio-build-tools
next: fix the problem above and run the command again.
```

## CI files

`--ci github` writes three `.github/workflows` files, pinned to a reviewed rules_dx commit. `--ci gitlab` writes a `.gitlab-ci.yml` that includes the GitLab template. Without `--ci`, init keeps your existing provider, or picks `gitlab` when the `origin` remote names GitLab, else `github`.

With GitHub, `--apply` ends with `next:` lines for the settings to add:

- require the `dx / dx-ci (aggregate)` check;
- set the `DX_REMOTE_CACHE` variable and the `BUILDBUDDY_API_KEY` secret;
- let Actions create and approve pull requests;
- set the `DX_UPDATE_APP_ID` and `DX_UPDATE_APP_PRIVATE_KEY` secrets.

## Agent files

Init writes tool files only for agents you choose. Without any, it writes just the [`AGENTS.md` block](#agent-commands-block). Add one later with `dx init --apply --agents <tool>`.

| Agent                      | Files                                                      | [Hooks](worktree.md#hooks)                |
| -------------------------- | ---------------------------------------------------------- | ----------------------------------------- |
| Claude Code (`claude`)     | `.claude/settings.json`, `CLAUDE.md`                       | all four                                  |
| Cursor                     | `.claude/settings.json`, through Third-Party Imports       | all four                                  |
| Codex (`codex`)            | `.codex/hooks.json`                                        | `guard`, after you trust it with `/hooks` |
| Gemini CLI (`gemini`)      | `.gemini/settings.json`                                    | `guard`, in a trusted folder              |
| GitHub Copilot (`copilot`) | `.github/copilot-instructions.md`, `.github/hooks/dx.json` | `guard`                                   |

A new `.claude/settings.json` also allows `dx check *`, `test *`, `build *` and `status *`. Existing hooks files only get the missing entries.

## Ignore files and editor settings

The `.gitignore` lists `target/`, `/bazel-*`, `node_modules/`, `__pycache__/`, `*.pyc`, `.gradle/`, `.venv/`, `.dart_tool/`, `/build/`, `/.cache/dx/`, `/.vscode/.rules_rust_analyzer/` and `/user.bazelrc` (folders Git already tracks are left out). If it hides generated `.dx` files, ignore only `/.cache/dx/`.

Some tools follow the `bazel-*` links. See [how to exclude them](../../adopting-without-bazel.md#steps).

`REPO.bazel` lists directories Bazel and dx skip. Add your own as plain strings (`*` matches a name, `**` any depth). dx also honors `.bazelignore`.

```python
ignore_directories([
    "**/node_modules",
    "**/.venv",
    "**/.angular",
    "**/.astro",
    "**/.next",
    "**/.nuxt",
    "**/.output",
    "**/.svelte-kit",
    ".cache/dx",
])
```

The editor settings point language servers at the managed interpreter and tools, including rust-analyzer.

## Output

Questions and the file list go to stderr. Without `--apply`, init checks each file it would write. It flags a missing preset import, a non-semver `rules_dx` version, an outdated `AGENTS.md` block, missing hooks and a missing `@AGENTS.md` import. Agent files count only if they exist or you name the agent.

When all is well it prints `init current: <module>`. When planned files are only absent (not the essential `.gitignore`, `REPO.bazel`, `MODULE.bazel` or named agent files, which count as missing), it exits `0`:

```text
init absent: <paths> (run `dx init --apply` to recreate)
```

Otherwise:

```text
dx: init_failed: init drift: missing <paths>; stale <paths>; absent <paths>; <path> lacks hooks: <hooks>; CLAUDE.md lacks @AGENTS.md; invalid rules_dx version in MODULE.bazel ("<pin>")
next: run `dx init --apply`.
```

`--apply` does not fix an invalid version; `dx upgrade --to <this dx version> --apply` does. It checks every destination first, so a path under a file, an unreadable hooks file or an unterminated `AGENTS.md` block fails with `init_failed` and writes nothing. It prints `wrote <path>` per file (hidden by `--quiet`), and `dx: <path> (absent-only, left untouched)` on stderr for files it keeps.

With `--output json`, see the [stream rules](README.md#output). The check reports `init_absent` notices and `init_plan` events. With `--apply` there is a `change` per file (`create`, `modify` or `delete`; `applied`, or `refused` with `reason` `exists`), `wiring` and `init_next_step` notices, `init_import` notices for what an import could not move or would import, an `error` on failure, and `phase_started`/`phase_finished` for `files`, `import`, `generate` (its events are [`dx generate`](generate.md)'s, with paths under `<dir>`) and `attributes`.

`dx init` writes no reports.

## Exit codes

| Code  | Meaning                                                                                                     |
| ----- | ----------------------------------------------------------------------------------------------------------- |
| `0`   | Check passed, perhaps naming absent paths, or `--apply` succeeded.                                          |
| `1`   | Drift, refused content, a failed import, an unaccepted license, or you answered no to `Write these files?`. |
| `2`   | Usage error, such as an extra argument or invalid directory.                                                |
| `36`  | `--apply` could not read, write or start something.                                                         |
| `130` | You stopped at a question. Nothing was written.                                                             |
| `141` | `--apply` wrote every file but stdout closed early.                                                         |

## Fixed file set

`dx init --apply` writes these paths. "dx owns" says what dx still touches after you edit a file:

- `whole`: dx rewrites the whole file. Do not edit it.
- `extends`: the file extends a base dx owns. Git ignores it until you edit it; then it is yours and dx rewrites only the base.
- `keys`: dx sets only its own keys.
- `block`: dx rewrites only its marked block.
- `lines`: dx adds its missing lines.
- `pin`: dx keeps only the rules_dx pin current.
- `once`: dx writes it when missing and never again.

`dx status --files` lists every planned file with its label and state. Files with comment syntax start with a `dx:` line when dx creates them.

| Path                                         | dx owns | What it is                                                                                                                                                    |
| -------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `.dx/bazelrc`                                | whole   | The [Bazel preset](#bazel-preset), generated from your tree and `dx` tags. Commit it. Most dx commands keep it current.                                       |
| `.dx/.gitattributes`                         | whole   | Marks the files in `.dx/` as generated. Commit it.                                                                                                            |
| `.dx/schema/`                                | whole   | Schemas for `security.toml` and `license.toml`, when they have a `#:schema` line. Commit it.                                                                  |
| `.bazelrc`                                   | lines   | Gets the preset import, a `--registry` line if none is set, and a `user.bazelrc` import.                                                                      |
| `MODULE.bazel`                               | lines   | Written in a fresh directory. Gets the release `archive_override` and [Conan and vcpkg packages](#conan-and-vcpkg-packages); too old a `bazel_dep` is raised. |
| `.bazelversion`                              | pin     | Only an older `devhusdk/` version is updated.                                                                                                                 |
| `.gitignore`                                 | lines   | Gets the missing lines listed under [Ignore files](#ignore-files-and-editor-settings).                                                                        |
| `REPO.bazel`                                 | lines   | Gets the missing `ignore_directories` patterns.                                                                                                               |
| `djlint.toml`                                | once    | Only in a new workspace without templates; turns on [template formatting](quality-tools.md#templates).                                                        |
| `.envrc`                                     | once    | Puts `.cache/dx/bin` on `PATH`. If you have one, init prints the lines to add.                                                                                |
| `.vscode/extensions.json`                    | once    | Recommends editor extensions for your languages. Delete it and rerun to refresh.                                                                              |
| `.cache/dx/config/`                          | whole   | Generated tool config bases. Not committed.                                                                                                                   |
| `.vale.ini`, `biome.json`, `ruff.toml`       | extends | Written when a language uses the tool and you have no root config.                                                                                            |
| `BUILD.bazel`                                | once    | Written when the root has no `BUILD` file.                                                                                                                    |
| `.devcontainer/devcontainer.json`            | pin     | Only the `image` and bazel feature dx wrote are updated.                                                                                                      |
| `.gitattributes`                             | once    | LF line endings, and generated marks for lock files.                                                                                                          |
| `.vscode/settings.json`                      | once    | Editor settings for the managed tools.                                                                                                                        |
| `.github/workflows/ci.yml`                   | pin     | Only the `uses:` pin is updated.                                                                                                                              |
| `.gitlab-ci.yml`                             | pin     | With `--ci gitlab`. Only the commit in the `remote:` URL is updated.                                                                                          |
| `.github/workflows/dx-update.yml`            | once    | Scheduled dependency updates.                                                                                                                                 |
| `.github/workflows/release.yml`              | pin     | Written once a `BUILD` file calls `deployment` or a `*_deploy` macro. Releases on `v*` tags.                                                                  |
| `AGENTS.md`                                  | block   | The [agent commands block](#agent-commands-block).                                                                                                            |
| `CLAUDE.md`                                  | lines   | With `--agents=claude`: the `@AGENTS.md` import.                                                                                                              |
| `.github/hooks/dx.json`                      | keys    | With `--agents=copilot`: the hooks.                                                                                                                           |
| `.github/copilot-instructions.md`            | lines   | With `--agents=copilot`: a line pointing at `AGENTS.md`.                                                                                                      |
| `.claude/settings.json`                      | keys    | With `--agents=claude`: hooks and `permissions.allow` entries.                                                                                                |
| `.codex/hooks.json`, `.gemini/settings.json` | keys    | With the matching `--agents` value: the guard hook.                                                                                                           |

The check exits `1` for a missing essential or stale path (including an old pin in `ci.yml`) and `0` for other absent ones. `dx init --apply` recreates them, but a deleted agent file only with `--agents`.

## Init plan

With a root `MODULE.bazel`, the check also prints a read-only plan of conflicts with adding rules_dx. It runs no Bazel and never changes the exit code. Each finding names file and line:

- `override conflicts`: your own `*_override` on a rules_dx dependency.
- `toolchain conflicts`: your `python.toolchain`; rules_dx's Python is used until you [register yours](https://github.com/devhusdk/rules_dx/blob/main/python/README.md#toolchain).
- `bazelrc conflicts`: a root `.bazelrc` line that repeats a preset flag. Drop it, or the preset is not imported.

With `--output=json`, each finding is an `init_plan` event with `kind` (`override_conflict`, `toolchain_conflict`, `bazelrc_conflict`), `subject`, `before`, `after`, `path`, `line` and `hint`; notes are `init_plan_partial` notices.

## Agent commands block

`dx init --apply` writes its block into `AGENTS.md` between `<!-- dx:begin -->` and `<!-- dx:end -->`. It appends the block or replaces the text between those markers, so your edits inside them are lost. A begin marker without an end marker is an error.

The block has one test layout line for each language found in your files. Add a language and the block is outdated until you run `dx init --apply` again.

`dx status` reports a missing or outdated block, `@AGENTS.md` import or hook in its `init` check.

## Launcher

Install `dx` once; init writes no wrapper or pin files. At start `dx` reads the `rules_dx` version from `MODULE.bazel`, downloads that release, checks it against the sha256 in `MODULE.bazel.lock` and runs it. Commit the lockfile: without the sha256, `dx` runs through Bazel.

- The cache is `DX_CACHE_DIR`, else `$XDG_CACHE_HOME/dx`, else `~/.cache/dx` (`%USERPROFILE%\.cache\dx` on Windows).
- `DX_VERSION` overrides the version and needs `DX_SHA256` (the binary's sha256, from `dx-sha256sums.txt`).
- `DX_RELEASE_BASE_URL` downloads from a mirror: `<url>/v<version>/dx-<os>-<arch>.tar.gz` (`.zip` on Windows), over `https://`, or `http://` to localhost.
- If a cached binary changed, `dx` refuses it and prints the delete command.
- Write the `rules_dx` version as a plain string, once. With no `rules_dx` dep, `dx` stops and prints the line to add.
- In the rules_dx repo, or with your own `local_path_override`, `git_override` or `archive_override` for it, `dx` builds from source.

Without installing, `bazel run @rules_dx//dx/launch:dx -- <args>` works in a repo where `dx init --apply` has run.

Binaries exist for Linux, macOS and Windows on x86_64 and arm64.

## Git hooks

Init installs no Git hooks. For a commit or push hook, have it run `dx check //...`, and enforce the same in [CI](../../github-ci.md).

## Existing Bazel repos

See [Adopting rules_dx In An Existing Bazel Repo](../../adopting-existing-bazel.md).

## Bazel preset

`dx init --apply` writes the flags to `.dx/bazelrc` and imports it from the top of your `.bazelrc` with `try-import %workspace%/.dx/bazelrc`. Commit it, so plain `bazel` on a fresh clone builds like CI. dx refreshes it before each command. [Bazel preset](https://devhusdk.github.io/rules_dx/docs/bazel-preset.html) lists every line.

- The import adds `common --registry=https://bcr.bazel.build` unless you set one; see [Registries](update.md#registries).
- Opt out by commenting the import out.
- `dx check` fails when a tracked `.bazelrc` imports the preset but `.dx/bazelrc` or `.dx/.gitattributes` is untracked or stale, or git tracks a file in `.cache/dx/`.
- If your `.bazelrc` repeats preset lines or is a symlink, apply prints a note and adds no import.
- Machine-specific flags go in `user.bazelrc`:

  ```sh
  echo 'common --disk_cache=~/.cache/bazel-disk' >> user.bazelrc
  echo 'build --jobs=8' >> user.bazelrc
  ```
