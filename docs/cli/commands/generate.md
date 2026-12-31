# `dx generate`

Use `dx generate` to keep your `BUILD` files in step with your source code.

A `BUILD` file declares the targets of one directory: the libraries, binaries and tests Bazel builds. `dx generate` runs Gazelle, which reads your sources and their imports and writes those declarations for you. Without `--apply` it only checks.

## Examples

```sh
dx generate                          # check the whole repo, fail if BUILD files are stale
dx generate --apply                  # write them
dx generate --apply svc/             # only the tree under svc/
dx generate --apply svc/new.py       # pick up a new file
dx generate --here --diff            # show the edits for the current directory as a patch
dx generate --apply -- --jobs=4      # pass options to Bazel
```

## Usage

```text
dx generate [--apply] [--here] [--diff] [scope ...] [-- bazel-options ...]
```

| Flag      | What it does                                                                                              |
| --------- | --------------------------------------------------------------------------------------------------------- |
| `--apply` | Write the updated `BUILD` files. It reruns until nothing changes, or fails with `not_converged`.          |
| `--diff`  | Print one unified patch per stale file, or per file `--apply` wrote or refused. Not with `--output json`. |
| `--here`  | Use the current directory tree.                                                                           |

The [global flags](README.md) work too. Arguments after `--` go to Bazel unchanged, also in the lock steps.

A check that found nothing is not repeated until a file, setting, environment variable or the `bazel` or `dx` binary changes.

With `--apply`, `dx generate` also locks a dependency set again when its manifest changed. Without it, the command fails with `lock of <set> is stale; run dx generate --apply` and writes nothing.

## Scopes

A scope is a label in your repository such as `//pkg:lib` (that package only), a pattern such as `//pkg/...`, or a file or directory path. A file means its own directory, a directory the tree under it. Labels of other repositories are usage errors. With no scope, `dx generate` covers `//...`, or with `--here` the current directory tree.

## Targets you name yourself

You can split a library, or name a target differently. dx keeps your names and `srcs`, and keeps `deps` in step with the imports:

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

- A new file that no target lists goes to the library with the name dx would choose, which dx creates if needed. A deleted file leaves `srcs`, unless its line has `# keep`.
- A dependency that nothing imports is reported, not removed: `<kind> "<name>" in <path> lists <deps> in deps, and none of its sources imports it; ...`. [`dx check --apply`](check.md) removes it. Put `# keep` on the line to keep it, for example for a run-time need.
- A dependency on a deleted folder of your repo is removed, unless it has `# keep`.
- dx reports nothing it can't judge: lock-file packages, targets whose sources it can't all read, and files that choose what to load at run time.
- dx never adds `runtime_deps` or `data` for an import, nor moves one into attributes such as `implementation_deps`, `associates` or `exports`.
- dx never adds a dependency that closes a cycle. It prints `<target> needs <dep>, but <dep> already depends on <target>, so dx did not add it: ...`. Put the sources in one target, or move what both need to a third.
- An import dx can't place prints a line saying how to fix it. In a target dx named, it stops the run.
- `srcs` and `deps` may use `glob()` and `select()`. dx adds beside a `select()` and never edits inside it.
- dx only changes targets loaded from `@rules_dx`. Put `# keep` above a target to stop dx changing it at all.

Where a new file lands depends on the language. Most join the library you wrote for the folder (or the one that lists what includes it); JavaScript, TypeScript and OCaml give each file its own target. A test you wrote keeps its runner.

## Your own generated files

When a target of yours writes files you commit, such as a `write_source_files` target, list it in `MODULE.bazel`:

```starlark
dx.settings(generate_targets = ["//tools:update"])
```

`dx generate --apply` and `dx check --apply` then `bazel run` each, in order, after writing `BUILD` files.

- They run only when the scope reaches the workspace root, such as the default.
- A failed target prints `dx: generate_targets: <label> exited <code>`; the others still run and dx exits `1`. One that doesn't support your platform is skipped with a line.
- When a target reads another's output, list that one first. None run if a language extension fails.

## Patches from rules_dx

Some modules rules_dx depends on need a fix their newest release lacks. `dx generate --apply` and `dx init --apply` give your build the patches rules_dx tests with. Without them Bazel fails to load rules_dx, for example with `unknown attribute 'target_settings' provided`.

They write `third_party/rules_dx/` with the patches and a `rules_dx.MODULE.bazel` holding one `single_version_override` per affected module you depend on, and `include` it from `MODULE.bazel` (with `dev_dependency = True` if the rules_dx dep has it). dx owns that folder and deletes other files in it. `dx check` fails while it differs from what rules_dx gives. `dx upgrade --apply` updates the patches; `dx update` leaves the overrides alone.

Your overrides win. A `single_version_override` of yours at the same version gets the rules_dx patches added. An override at another version, an `archive_override`, `git_override` or `local_path_override`, or a newer `bazel_dep` keeps your choice, and dx warns that the patches don't apply.

## The `.dx` tree

Every dx command except `init`, `status`, `upgrade`, `completion` and `worktree` first syncs `.dx` with the `dx` tags in `MODULE.bazel`: the `.dx/bazelrc` preset, `.dx/.gitattributes` (commit both) and the tool bases under `.cache/dx/config/`. Only languages with files in the tree are wired. Other files under `.dx` are deleted, except ones a root tool config still names (dx warns). If the sync fails, dx warns `.dx not refreshed` and carries on.

## Directives

Set directives as `# gazelle:<name> <value>` comments in a `BUILD` file. They apply to that directory and below.

| Directive                                      | What it does                                                                                         |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `resolve <language> <import> <label>`          | Map an import to a label.                                                                            |
| `dx_ignore_import <language> <import>`         | Skip an import. Fails when nothing matches.                                                          |
| `dx_external <ecosystem> <path\|off> [<repo>]` | Pick the lockfile third-party imports resolve through.                                               |
| `dx_rust_crates_hub <repo>`                    | Pick the crate hub when several `from_cargo` tags name one Cargo workspace.                          |
| `dx_cuda_gpu_archs <spec> <spec>...`           | Set `gpu_archs` for CUDA targets. Required for `.cu` and `.cuh` files.                               |
| `dx_fixture_testonly true\|false`              | Mark libraries (and C, C++, D, Java binaries) under `tests/`, `fixtures/` or `testdata/` `testonly`. |
| `lang <languages>`                             | Must include `dx_dispatch`, for example `go,dx_dispatch`.                                            |

```starlark
# gazelle:dx_external maven third_party/jvm/maven_install.json
# gazelle:dx_ignore_import python requests
# gazelle:resolve python yaml @pypi//pyyaml
# gazelle:resolve kotlin com.google.common.collect.ImmutableList @maven//:com_google_guava_guava
```

For Java, Kotlin and Scala, name the fully qualified import or package. For C#, the namespace.

Most repos need no `dx_external`: dx reads lockfiles and hub names from the tags in `MODULE.bazel` (hubs need a `use_repo`, and these values must be plain strings). A hub is one Bazel repository holding a target per locked package. An import comes from the lockfiles in the nearest directory at or above the package. When two hubs provide it and nothing picks one, the run fails and shows the line to add. When no tag names a lockfile, these files apply to their directory and below:

| Ecosystem  | File                  | Default `<repo>`      |
| ---------- | --------------------- | --------------------- |
| `ansible`  | `ansible.lock.json`   | `ansible_collections` |
| `cabal`    | `cabal.lock.json`     | `hackage`             |
| `composer` | `composer.lock.json`  | `composer`            |
| `cpan`     | `cpan.lock.json`      | `cpan`                |
| `dub`      | `dub.lock.json`       | `dub`                 |
| `go`       | `go.mod`              | none                  |
| `hex`      | `hex.lock.json`       | `hex`                 |
| `julia`    | `Manifest.bazel.json` | `julia`               |
| `luarocks` | `luarocks.lock.json`  | `rocks`               |
| `maven`    | `maven_install.json`  | `maven`               |
| `npm`      | `package.json`        | none                  |
| `nuget`    | `nuget.lock.json`     | `nuget`               |
| `opam`     | `opam.lock.json`      | `opam`                |
| `pub`      | `pubspec.lock`        | `pub_deps`            |
| `python`   | `uv.lock`             | `pypi`                |
| `ruby`     | `ruby.lock.json`      | `gems`                |
| `swiftpm`  | `swiftpm.lock.json`   | `swiftpkg`            |
| `zig`      | `zig.lock.json`       | `zig`                 |

A lock below the root (except `go`, `maven`, `npm`, `pub` and `python`) defaults to `<repo>_<directory>`, such as `dub_tools.app`. `off` drops an inherited file. Repeat the line to use several files. An npm `package.json` counts at the root, beside a `pnpm-lock.yaml` or in a pnpm workspace member. A file that exists but can't be read fails the run.

## Third-party imports

An import resolves to, in order: a `resolve` mapping, a library in your workspace, a `dx_ignore_import`, then the lockfiles. Otherwise the run fails with an unresolved import.

When several libraries provide one import, the run is ambiguous and names them. dx picks for you only in clear cases, such as a target that already depends on one of them, Scala or Kotlin multiplatform source sets, a Python library in the same package, or a Go module that `go.mod` requires. Otherwise add `# gazelle:resolve`.

| Language                                                                                  | Resolves through                                                                                                |
| ----------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `go`                                                                                      | Direct requires in `go.mod`, as `@<repo>//<package>`. An `// indirect` module fails.                            |
| `java`, `kotlin`, `scala`                                                                 | `maven_install.json`, as `@maven//:<group>_<artifact>`. Add a `resolve` line if several artifacts have a class. |
| `rust`                                                                                    | `Cargo.toml`, as `@<hub>//<package>` or `all_crate_deps`.                                                       |
| `python`                                                                                  | `uv.lock`, as `@pypi//<name>`, lowercase with `-` and `.` as `_`.                                               |
| `javascript`, `typescript`, `vue`, `svelte`, `astro`, `mdx`                               | `package.json`, as `//<dir>:node_modules/<package>`.                                                            |
| `csharp`, `d`, `elixir`, `erlang`, `fsharp`, `lua`, `perl`, `php`, `ruby`, `swift`, `zig` | Their lock file, as `@<repo>//<package>`.                                                                       |
| `haskell`                                                                                 | `cabal.lock.json`; GHC's own modules resolve to `@rules_dx//haskell/lib:<package>`.                             |
| `julia`                                                                                   | `Manifest.bazel.json`, for the `[deps]` of `Project.toml`.                                                      |
| `dart`                                                                                    | `pubspec.lock`, as `@pub_deps//:<package>`.                                                                     |
| `ocaml`                                                                                   | `opam.lock.json`, for every public module of a package.                                                         |
| `ansible`                                                                                 | `ansible.lock.json`. See [Ansible imports](#ansible-imports).                                                   |
| `powershell`                                                                              | One `resolve` line per import.                                                                                  |

Notes by language:

- **Python.** When the import name differs from the package, `--apply` finds the package whose wheel has the module and writes a `resolve` line, reading wheel file lists over the network.
- **Rust.** A `rust_proto_library` provides the crate named after its `protobuf_library`. Undeclared `runfiles`, `prost`, `prost_types`, `tonic`, `tokio`, `tokio_stream`, `wasm_bindgen` and `wasm_bindgen_test` resolve to `@rules_dx//rust:<crate>`. A package without `Cargo.toml` gets the crates of the workspace above. With several versions of a crate, add the one you want to `deps` yourself.
- **JavaScript and TypeScript.** `compilerOptions.paths` and `baseUrl` of the nearest `tsconfig.json` or `jsconfig.json` are honored, and an alias to a non-module file such as `@/logo.svg` goes to `data`. A `.ts` file can import a `.js` file and the reverse. A `require` or `import()` inside `try`/`catch` is optional.
- **Files your code finds next to itself.** In JavaScript, TypeScript and Python, a path built from `__dirname`, `import.meta.url` or `__file__` with constant parts adds that file to `data`. Add a file you name any other way to `data` yourself.
- **Frameworks.** `.vue`, `.svelte`, `.astro` and `.mdx` files can import each other with their extension. Add the framework package to `package.json`: `astro` for `astro:content`, `@sveltejs/kit` for `$app/state`, and `@types/vscode` for `vscode`. For Astro, dx adds `astro/client` to the `typescript_config` types.

### Ansible imports

dx reads playbooks and roles and adds the collections and roles they use to `deps`:

- Use full names such as `community.general.ufw`. A short name works only when `collections` lists exactly one. When no lock has the collection, add it to `requirements.yml` and run `dx generate --apply`.
- `ansible.builtin`, `ansible.legacy`, modules in a `library` or `action_plugins` directory and roles listed under `roles` in `requirements.yml` need nothing.
- Collections in your workspace (found by `galaxy.yml`) come before locked ones.

dx does not find names built with `{{ }}`, collections only named in inventory, `ansible.cfg` or plugin code, or anything in Vault-encrypted files. Add those to `deps` with `# keep`.

## Lockfiles and dependencies

Add the package to your manifest, such as `Cargo.toml`, `pyproject.toml` or `package.json`, and run `dx generate --apply` (or use [`dx add`](add.md)). It updates the locks and writes the `<set>.license`, `<set>.security` and `<set>.update` targets of each [dependency set](dependency-sets.md).

- A lock step that can't run on your platform is skipped with a `not written` note.
- A lock with merge conflict markers fails the step and names the file and line. Don't edit it by hand. Resolve the manifests, take either side of the lock (for example `git checkout --theirs Cargo.lock`), and run `dx generate --apply`. It re-locks `Cargo.lock`, `uv.lock` and `pnpm-lock.yaml` from your manifests.
- A `pubspec.lock` or `maven_install.json` written by another tool counts as stale until one `--apply`.

For a manifest at the root, `--apply` can write the first lock and add the hub to `MODULE.bazel`:

| Manifest at the root          | Lock                   | Hub                       |
| ----------------------------- | ---------------------- | ------------------------- |
| `Cargo.toml`                  | `Cargo.lock`           | `@crates`                 |
| `pyproject.toml`              | `uv.lock`              | `@pypi`                   |
| `package.json`                | `pnpm-lock.yaml`       | `@npm`                    |
| `gradle/libs.versions.toml`   | `maven_install.json`   | `@maven`                  |
| `composer.json`               | `composer.lock.json`   | `@composer`               |
| `dub.json`                    | `dub.lock.json`        | `@dub`                    |
| `mix.exs`                     | `hex.lock.json`        | `@hex`                    |
| `*.rockspec`                  | `luarocks.lock.json`   | `@rocks`                  |
| `pubspec.yaml`                | `pubspec.lock`         | `@pub_deps`               |
| `build.zig.zon`               | `zig.lock.json`        | `@zig`                    |
| `fpm.toml`                    | `fpm.lock.json`        | `@fpm`                    |
| `PSGallery.requirements.psd1` | `powershell.lock.json` | `@psgallery`              |
| `cabal.project`               | `cabal.lock.json`      | `@hackage`                |
| `*.opam`                      | `opam.lock.json`       | `@opam`                   |
| `Gemfile`                     | `ruby.lock.json`       | `@gems`                   |
| `Package.swift`               | `swiftpm.lock.json`    | `@swiftpkg`               |
| `Directory.Packages.props`    | `nuget.lock.json`      | `@nuget`                  |
| `Project.toml`                | `Manifest.bazel.json`  | `@julia`                  |
| `*.tf`                        | `terraform.lock.json`  | `@dx_terraform_providers` |
| `go.mod`                      | `go.sum`               | one repository per module |

A few limits:

- `package.json` needs a dependency, with `packageManager` set to `pnpm@<version>` or left out, or a `pnpm-workspace.yaml`. `workspaces` need a `packageManager`. npm, Yarn and Bun locks are imported by [`dx init --apply`](init.md#npm-yarn-and-bun-locks), and Poetry or PDM projects by [`dx init --apply`](init.md#import).
- A `go.mod` with requirements and no `go.sum` gets one from `go mod download all`, run with the pinned Go. `go.mod` must already list what you import. A `go.work` module that requires another one needs `go mod tidy` from you.
- A `go.sum` with no line for a version that `go.mod` requires is filled the same way, with `--apply`.
- Other manifests (and a `cpanfile` without a `cpanfile.snapshot`) need you to declare the lock in `MODULE.bazel` first, as the [page for your language](https://devhusdk.github.io/rules_dx/) shows. dx then writes the lock.
- dx writes no root lock when `MODULE.bazel` already uses that extension, and leaves stanzas you wrote alone. A taken repository name is reported.
- Manifests in other directories get their own lock and hub named after the directory, such as `@crates_tools` or `@npm_apps_web`. Members of a Cargo, uv or pnpm workspace use the workspace lock. A `go.mod` elsewhere is wired when `.go` files use it (a `go.work` wires all its modules at once). That needs `--experimental_isolated_extension_usages`, which `dx init` sets.
- For a uv workspace member that another project installs, dx adds a `uv.override_package` tag that targets its `src/<name>` or `<name>` package, or says which member needs one.
- dx skips `testdata`, `fixtures`, `target`, `node_modules`, hidden and `bazel-` directories, excluded ones and other Bazel modules.
- A framework serves its asset folder as it is, so dx writes no `BUILD.bazel` there and lists its files in the package above: `static/` next to a `package.json` that uses SvelteKit, and `public/` next to one that uses Angular, Astro, Next.js, Nuxt or Vite. A folder that already has a `BUILD.bazel` stays a package of its own. Delete that file to keep it out of the site.
- For a wired pnpm lock, dx adds `allowBuilds: {}` to `pnpm-workspace.yaml` if unset, and runs `pnpm install --lockfile-only` for new `package.json` entries.
- A `maven.override` points `protobuf-java` at `@protobuf//java/core` when you use `java_proto_library`.

Cargo workspaces: `--apply` keeps root `[workspace]` `members` in step with the crates in the repo, adding new ones and dropping removed ones (globs stay), then runs `cargo update --workspace`. It runs that too when `Cargo.lock` no longer matches the manifests, such as after you add, remove or bump a dependency. Crates in another workspace or module, vendored crates and excluded directories are left out, and so are crates under `examples/`; list those yourself. A submodule member that isn't checked out stays.

pnpm: `dx generate` runs `pnpm install --lockfile-only --frozen-lockfile --offline` for each lock, and `--apply` re-locks it when that check fails.

uv: `dx generate` runs `uv lock --check` with the pinned uv, and `--apply` re-locks `uv.lock` when that check fails, such as after you add, remove or bump a dependency in `pyproject.toml`.

`--apply` also writes an empty `BUILD.bazel` where a lock or workspace label needs one, and refreshes `MODULE.bazel.lock` (at the root, also `bazel mod tidy`). See [Registries](update.md#registries) if it rejects a `--registry`.

Without `--apply`, each pending change prints a `run dx generate --apply` line and exits `1`, such as `dx: would create <lock>; ...`, `dx: MODULE.bazel.lock is stale: ...` or `dx: Cargo.toml members are out of date: <changes>; ...`.

## Folders that Git ignores

dx creates no `BUILD` file in a folder a `.gitignore` matches, such as `vendor/` or `.venv`. An existing `BUILD` file there stays up to date. To get targets, add an empty `BUILD.bazel` and run `dx generate --apply`.

## Generated targets by language

When you delete all sources of a generated rule, dx removes it. A rule you changed (a comment, or an attribute dx wouldn't write) stays. New libraries are public unless `package()` or the root `REPO.bazel` sets `default_visibility`. dx only adds attributes a rule lacks, and a rule marked `# keep` owns its `srcs`. A `genrule`, `filegroup` or `exports_files` owns nothing, so listed files get targets too.

When you delete the main file of a binary, dx removes the binary, unless you added something (`args`, a comment or `# keep`); then it prints that the target is broken. If a binary's name is taken, dx adds none and prints both targets. Exceptions for names and main detection are below. A binary you wrote for a file stops dx adding another.

### Java, Kotlin and Scala

- Each folder gets a library. Folders that import each other in a circle get one library at the source root, as do sources under `module-info.java`. A subfolder with its own `BUILD.bazel` keeps its targets. Mixed Java and Kotlin/Scala folders get one library per language, or one if they use each other.
- Files named `*Test`, `*Tests` or `*TestCase` (and `Test*` with test methods) get their own test, named in snake case. Scala also takes `*Spec` and `*Suite`, Kotlin `*Spec` with a Kotest spec. A test class others use also joins the library.
- Without a `pom.xml`, any other file with test cases in a test folder or test source set gets its own test too. Abstract classes and helpers stay in the library. With a `pom.xml`, Maven runs none of them, so `dx generate` prints each one.
- JUnit Jupiter and Kotest tests get `runner = "junit_platform"`. Scala tests with another framework than ScalaTest get `runner = "sbt"`. Kotest needs `io.kotest:kotest-runner-junit5-jvm` in your catalog.
- Each `main` gets a `java_binary`, `kotlin_binary` or `scala_binary` with `main_class`. A test-named file with only a `main` is a program.
- `src/{main,test}/resources` become `resource_files` libraries in `runtime_deps`.
- Libraries needed only at run time: list them in a catalog [bundle](https://docs.gradle.org/current/userguide/version_catalogs.html) named `runtime`, or `testRuntime` for tests only (`runtime-app` for the folder `app`). These names are reserved: binaries and tests get the members in `runtime_deps`, and `dx generate` prints what it added. Tests also get them in `deps`, so their sources compile against them, as on a Gradle or Maven test classpath. `dx import` writes both from your Maven, Gradle or sbt build. After that, add a library no source imports to a bundle yourself; [`dx update --outdated`](update.md) lists declared libraries no target uses. Delete an entry from `runtime_deps` yourself after removing it from the bundle. If the library also left the Maven lock file, `dx generate` fails and names the line.
- Annotation processors: list them in the catalog bundles `annotationProcessor` and `testAnnotationProcessor` (`annotationProcessor-app` for the folder `app`). Java and Kotlin libraries, programs and tests with sources get them in `plugins`. A jar that declares no processor, such as `micronaut-serde-processor`, goes into an `annotation_processors` `java_plugin` next to the lock file. As with `runtime`, delete an entry from `plugins` yourself after removing it from the bundle.
- Spring Boot: a program in a folder with `@SpringBootApplication` also gets every library in the folders below it in `runtime_deps`, because Spring finds classes by scanning packages. So do tests with `@SpringBootTest` or another `org.springframework.boot` test annotation. It also gets the libraries of the packages that `scanBasePackages`, `scanBasePackageClasses` or `@ComponentScan` on the application name, wherever they are. No `import` names a starter, so put the ones the application runs with in the `runtime` bundle of your version catalog. `dx generate` tells you when a Spring Boot program has none of the starters the catalog lists.
- Ktor: a test that imports `io.ktor.server.testing` gets every library under `src/main` in `runtime_deps` when `src/main/resources` has an `application.conf` or `application.yaml`, because the test loads the modules that file names.
- Maven excludes in `pom.xml` are honored. Build logic (`buildSrc`, Gradle and sbt plugin projects) gets no targets.
- Kotlin tests under `src/test` use `associates` to reach `internal` code. In a target you edited, move new deps there yourself. Kotlin multiplatform builds the JVM and Android sources only.
- Scala cross projects build for the JVM only, and versioned folders such as `src/main/scala-2.13` only when they match `scala_version`.
- Same-package references count as dependencies, but not operators such as `+`; add those with `# keep`. An `android.*` import sets `platforms = ["android"]`. Android resources, `R` and manifests are yours.

### C, C++ and CUDA

- Each source with a `main` gets a `cc_binary` or `qt_cc_binary` named after the file (`<file>_bin` if the library has the name). `.cu` files get `cuda_binary` with your `dx_cuda_gpu_archs`.
- `*_test` sources get a `cc_test`; `test_*` ones need a `main` or GoogleTest, Catch2 or doctest. `QTEST_MAIN` gets `qt_cc_test`, and `Q_OBJECT` sources with their own `.moc` go in `moc_srcs`. See [C and C++ tests](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#tests).
- Each folder gets a library; circles collapse into the source root. Quoted includes give dependencies. One under `#if` that nothing provides is skipped. Folders that include each other as `folder/header.h` get their parent as include root. For angle brackets see [Headers under `include/`](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#headers-under-include).
- `<capnp/...>` and `<kj/...>` use the schema runtime (`@rules_dx//capnproto:capnp`). Local `.inc` files go to `textual_hdrs`. Android headers (outside `#if`) and JNI entry points set `target_compatible_with`, `linkopts` or `alwayslink`.

### C# and F#

Each main (C# `Main` or top-level statements; F# `[<EntryPoint>]` or top-level code) gets a `csharp_binary` or `fsharp_binary`. The library can't see the main's file, and a `partial` type can't span both. A file with a test attribute gets its own test. dx lists single-file binaries, and tests in the same folder, in `internals_visible_to`; add others yourself.

Tests go in a `tests/` or `test/` folder, or in a `*.Tests` or `*.Test` project. `dx generate` fails on a test next to other code and names the `git mv` to run. A `tests/` folder inside a project is still part of that project, so there you move the test to a sibling `*.Tests` project.

A test in another folder sees `internal` types only when you add its target name to the library's `internals_visible_to`.

### Python

- Each `test_*.py` file in a `tests/` folder gets a `python_test`; no other file does. `dx generate` fails on another file that holds tests, such as `tests.py` or `views_test.py`, and names the `git mv` to run.
- A `__main__.py`, a `main.py` that runs code, an `if __name__` file or a top-level `main()` call gets a `python_binary`. Tests, `conftest.py` and `__init__.py` get none, and a file with a relative import only as `__main__.py` or `main.py` in a package.
- Each `[project.scripts]` and `[project.gui-scripts]` entry of your own modules gets a `python_binary` with that `entry_point`, named after the script. Removing the entry removes the target.
- Binaries, tests and benchmarks get the [dependency group](https://github.com/devhusdk/rules_dx/blob/main/python/README.md#dependency-groups) with all their packages, unless you set `dep_group`.
- `import conftest` resolves to the nearest `conftest.py`; a library that imports it is `testonly`.

### JavaScript and TypeScript

- Targets are named after the file; a clash between languages gives the script a suffix such as `page_js`. A `.js` beside a `.ts` of the same output gets no target.
- `*.test.*` files become tests for Jest, Vitest or `node:test`. `dx generate` fails on a `*_test.*` or `*.spec.*` file, or a Jest `__tests__` file without `.test`, and names the `git mv` to run. A file with no runner, such as one using `bun:test`, gets a line and no test.
- A `main` file, a `#!/usr/bin/env node` script or a `package.json` `bin` entry gets a `<file>_bin` binary. A TypeScript `main` file that also exports something keeps a library, so tests can import it.
- TypeScript sources in a `"type": "module"` package depend on its `package.json`, so they compile to ES modules.
- `tsconfig`, `isolated_typecheck` and `preserve_jsx` follow your `tsconfig.json` unless you set them. When `pnpm-lock.yaml` locks TypeScript 5, a generated `typescript_config` gets `ignore_deprecations = "6.0"`, so options that only TypeScript 6 deprecates still build, and `dx generate` prints which lock turned that on.
- Astro, Next.js and SvelteKit projects get `framework_types` and `types_srcs` targets, so you never run `sync` or `typegen` yourself. `next-env.d.ts` gets no target.
- A `.ts` Qt translation file is ignored. In Symfony importmap and Phoenix apps, imports the framework provides add no dependency.

### Rust

- A `deps` entry that points into a deleted directory is removed, so you can delete a crate and run `dx generate --apply`. Entries marked `# keep` stay.
- With a `Cargo.toml`, targets get its default features in `crate_features`; lists you wrote stay, so update them when features change. A target with unmet `required-features` gets no rule.
- When `[dev-dependencies]` turn on more features of a workspace crate, the crate also gets a `testonly` library named `<name>_dev_features`, and the tests that need those features depend on it. This follows `cargo test --workspace`. Testing one package with `cargo test -p <package>` turns on only that package's own dev-dependencies, so a test that needs another member's can fail to compile there.
- `src/bin/` files become `rust_binary` targets, with a `_bin_test` when they have unit tests.
- Integration tests live in a `tests/` folder, as in Cargo. Each `tests/*.rs` file with a test gets a `rust_test`; put shared test code in `tests/<name>/mod.rs`. `dx generate` fails on a `*_test.rs` test root outside `tests/` and names the `git mv` to run. Unit tests stay in the file they test.

### Other languages

- **Go.** New files join the `go_library` or `<directory>_test` of the folder. Folders with several packages, `import "C"` or only tests work only when your targets list every file.
- **Fortran.** Each folder gets a library. Folders under a `src` folder that use each other's modules in a circle become one library there.
- **Shell.** Scripts with a `bash` or `sh` shebang get a `shell_binary` (`<file>_bin`) or `shell_test` (`*_test.sh`). Every `*.bats` file gets a `shell_test`. Others stay in `shell_files`.
- **Haskell.** `main` modules get `haskell_binary`. `test-suite` `main-is` files and `*Spec.hs`, `*Test.hs` or `*Tests.hs` files with a `main` get `haskell_test`; without a `main`, import them from a test. `ghcopts` follow your `.cabal` file. Test files live in a `test/` or `tests/` folder. `dx generate` fails on one with a `main` elsewhere and names the `git mv` to run, unless a `test-suite` names it in `main-is`.
- **Ruby.** A file comparing `__FILE__` with `$0` gets a binary, `*_spec.rb` a `ruby_test` (needs the `rspec` gem). Specs live in a `spec/` folder and Minitest files (`*_test.rb`) in a `test/` folder. `dx generate` fails on a test elsewhere and names the `git mv` to run.
- **Swift.** `@main` or `main.swift` gets a binary. `Package.swift` targets become one rule each, built in the language mode the package declares (`swiftLanguageModes`, else `swift-tools-version`). Below Swift 6, the targets get `language_mode` and no strict Swift 6 checks. `*Tests.swift` files live in `Tests/<Name>Tests/`. `dx generate` fails on one elsewhere and names the `git mv` to run, unless a `testTarget` with its own `path` holds it.
- **Zig.** `pub fn main` gets a `zig_binary`; `test` blocks get a `zig_test`. A library root is `root.zig`, `lib.zig`, `<name>.zig` or `main.zig` without `pub fn main`. See [Zig](https://github.com/devhusdk/rules_dx/blob/main/zig/README.md).
- **D.** A directory gets a `d_library`, a `d_binary` for a module-scope `main`, and a `d_test` for `unittest` blocks.
- **Dart.** `pubspec.yaml` gets a library, binaries per `bin/*.dart` and tests per `test/**/*_test.dart` (Flutter ones with a `flutter` dependency). Flutter desktop folders get nothing yet.
- **OCaml.** `*_test.ml` gets `ocaml_test`, `main.ml` `ocaml_binary`, others `ocaml_module`. A `dune` file overrides this. `*_test.ml` tests live in a `test/` or `tests/` folder. `dx generate` fails on one elsewhere and names the `git mv` to run, unless a `dune` `test` stanza declares it.
- **Julia.** `Project.toml` with `src/<name>.jl` gets `julia_library`, `test/runtests.jl` a test, `@main` scripts a binary.
- **Perl.** `.pl` files and `bin/` or `script/` Perl scripts get `perl_binary`. Non-module files under `lib/`, `public/`, `templates/` and similar go to `data`. `*.t` files live in a `t/` or `xt/` folder. `dx generate` fails on one elsewhere and names the `git mv` to run.
- **PHP.** Tests go in a `tests/` or `test/` folder. `dx generate` fails on a `*Test.php` next to other code and names the `git mv` to run. dx adds files read through `__DIR__` to `data`.
- **Lua.** dx updates your libraries and tests, not your `lua_binary`.
- **Ansible.** A directory with a playbook, role or `galaxy.yml` gets an `ansible_library` named `ansible`. A YAML syntax error fails the run; skip with `# gazelle:exclude`.
- **PowerShell.** A `*.ps1` with a `pwsh` first line gets `powershell_binary`.
- **Rego.** `*_test.rego` files and files with `test_` rules get `rego_test`.
- **Protobuf.** Files under a `buf.yaml` module or `src/main/proto` get `strip_import_prefix`. dx adds `*_proto_library` and gRPC targets for the languages your `MODULE.bazel` uses. A file with `edition` gets no Rust one.
- **Avro, Thrift, Cap'n Proto, FlatBuffers.** Each folder gets `<folder>_avro`, `_thrift`, `_capnp` or `_fbs`, plus C++ and Java code with `rules_cc` or `rules_java`, and Rust with a `Cargo.toml` (run `dx add --apply bazel:rules_java <version>` to add one). Unknown Avro types fail the run.
- **OpenAPI.** `api_spec_library` lists relative `$ref` files. Importing a generated Python client adds its dependencies.
- **Dockerfile, CMake, Bicep, AsciiDoc.** One rule per directory, such as `dockerfile`. Bicep module references and [locked modules](dependency-sets.md#bicep) become dependencies.
- **Android.** `android_apk` with a custom `manifest` must match it on `package` and `minSdkVersion`.

## Files that are only checked

`dx check`, `dx lint` and `dx format` only read files that a target lists. For these, `dx generate` writes a rule that just lists them:

```starlark
load("@rules_dx//core:defs.bzl", "yaml_library")

yaml_library(
    name = "yaml_files",
    srcs = ["config.yaml"],
)
```

| Rule                        | Target                | Files                                                                                        |
| --------------------------- | --------------------- | -------------------------------------------------------------------------------------------- |
| `css_library`               | `css_files`           | `*.css`, `*.scss`, `*.less`                                                                  |
| `cue_library`               | `cue`                 | `*.cue`                                                                                      |
| `elixir_library`            | `elixir_files`        | `*.ex`, `*.exs` such as `mix.exs` and `config/*.exs`                                         |
| `gherkin_library`           | `gherkin`             | `*.feature`                                                                                  |
| `go_module_library`         | `go_module_files`     | `go.mod`, `go.work`                                                                          |
| `graphql_library`           | `graphql_files`       | `*.graphql`, `*.gql`                                                                         |
| `html_library`              | `html_files`          | `*.html`, `*.htm`, except templates                                                          |
| `html_template_library`     | `html_template_files` | HTML containing `{{`, `{%` or `<%`, `*.gohtml`, `*.hbs`, `*.njk`, `*.html.j2`, `*.html.tmpl` |
| `json_library`              | `json_files`          | `*.json`, `*.jsonc`, `*.json5`                                                               |
| `jsonnet_library`           | `jsonnet`             | `*.jsonnet`, `*.libsonnet`                                                                   |
| `jupyter_library`           | `jupyter`             | `*.ipynb`                                                                                    |
| `latex_library`             | `latex`               | `*.tex`, `*.sty`, `*.cls`                                                                    |
| `markdown_library`          | `markdown_files`      | `*.md`                                                                                       |
| `nix_library`               | `nix`                 | `*.nix`                                                                                      |
| `pkl_library`               | `pkl`                 | `*.pkl`                                                                                      |
| `powershell_source_library` | `powershell_files`    | `*.ps1`, `*.psd1`, `*.psm1`                                                                  |
| `shell_library`             | `shell_files`         | `*.sh`, `*.bash` and shell-shebang files that are not programs or tests                      |
| `starlark_library`          | `starlark_files`      | `BUILD`, `WORKSPACE`, `*.bazel`, `*.bzl`, `*.star`                                           |
| `swift_source_library`      | `swift_files`         | `*.swift` such as `Package.swift`                                                            |
| `toml_library`              | `toml_files`          | `*.toml`                                                                                     |
| `typst_library`             | `typst`               | `*.typ`                                                                                      |
| `xml_library`               | `xml_files`           | `*.xml`, `*.xsd`, `*.xsl`, `*.xslt`, `*.wsdl`, `*.csproj`, `*.fsproj`                        |
| `yaml_library`              | `yaml_files`          | `*.yaml`, `*.yml`                                                                            |

The `elixir_library`, `powershell_source_library` and `swift_source_library` rules come from their language's `defs.bzl`; the rest from `@rules_dx//core:defs.bzl`. `*_files` targets appear only where a `BUILD` file exists, and also list files in subdirectories without one. In a Git repo, dx asks `git` for the file list.

Left out: lockfiles, `.local.` files, ignored files, symlinks, hidden directories (except `.github`), `node_modules`, Elixir `deps` and `_build`, and other modules.

Good to know:

- Files a JSON, TOML or YAML file names as a schema go in `schemas`, through a public `schema_linked_files` filegroup when in another package. See [schemas](quality-tools.md#json-yaml-and-toml-schemas). Non-module files that JavaScript imports go in `data`.
- A `terraform_library` gets `deps` from local `module` paths and `providers` from `terraform.lock.json`. A provider two hubs have is yours to add.
- A Pkl file depends on the modules it imports or amends.
- A file listed in your own rule of the same kind stays there.
- To skip a file entirely, list it in a `filegroup` tagged `no-format`, `no-lint` and `no-typecheck`, or add its directory to `ignore_directories` in `REPO.bazel`. `# gazelle:exclude` alone drops it from the targets, and then [`dx check`](check.md#scopes) fails.
- Template fragments that a tool copies into a new project, such as the `template` folder of `create-vue`, cannot build on their own. Leave them out with `ignore_directories(["template"])` in `REPO.bazel`.
- A page with no template tag skips `djlint`. To keep it, list it in your own `html_template_library`, which also works for names such as `base.jinja`.

### Macros in place of rules

`# gazelle:map_kind cc_library my_cc_library //app:defs.bzl` makes dx write `my_cc_library` for `cc_library` in that directory and below. A line in a subdirectory replaces it there, and existing targets move to the nearest line. The run fails and writes nothing when dx would add a load of a `.bzl` file that Bazel cannot load: the label is malformed, the file does not exist, or its folder has no `BUILD.bazel` or `BUILD` file.

When you remove a line, or change the macro name in it, its old targets keep the old macro while its `.bzl` file exists. Change them yourself.

dx treats a call to your macro like the rule it replaces, so it does not see sources that the macro globs itself.

A macro can declare more targets, such as `cc_test(name = name + "_smoke")`. dx gives no new file a name that the macro builds from `name` and plain text. It prints a notice instead. Change the name in the macro, or rename the file. A Rust library and its test share one file, so there you change the macro. If the same run deletes the target that held the name, run `dx generate` again. dx cannot see names that the macro builds in another way, such as under an `if`, in a loop, from a variable, or from a default in a helper that gets `**kwargs`.

In a directory that maps to a relaxed macro, `# keep` above a target holds it on the strict rule:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_library")

# keep
cc_library(
    name = "strict",
    srcs = ["strict.cc"],
)
```

To keep a target strict beside relaxed ones in the same file, give the relaxed macro its own name, such as `my_cc_library`.

In these directories, dx prints a notice and goes on when your file already has a load of a `.bzl` file that Bazel cannot load.

### Rules you write yourself

dx writes no `text_library`; add one for `*.txt` files you want checked:

```starlark
load("@rules_dx//core:defs.bzl", "text_library")

text_library(
    name = "notes",
    srcs = ["notes.txt"],
)
```

dx fills `links` of the page libraries it writes with the repo files they link to. In libraries you write, list them yourself; a link to a file in neither `srcs` nor `links` is reported broken. A `markdown_library` can't link to a built file. Links starting with `/` need a [site root](quality-tools.md#docs-and-markup). YAML directly in `.github/workflows` is checked as GitHub workflows.

## Output

Text starts with `Running generate for <scope>` (hidden by `--quiet`), then `Created <path>` or `Modified <path>` per file. Without `--apply`, those are the stale files. Files dx did not write go to stderr as `Not applied: <path> (<reason>)`. Other lines explain themselves and say what to do, for example:

- `Ignored import '<import>' in <path> [<language>]: ...`
- `<source> gets no <kind> "<name>": ...` (name taken)
- `<file> is in no target: ...`
- `<kind> "<name>" in <path> is broken: main file <file> does not exist; ...`
- `No BUILD file created in <count> directories: ...` (a parent lists the files)
- `Not checked: <count> files in rules of other projects. ...` (list them in a `@rules_dx` target)
- `<file> is in <kind> targets <names>, and none is named <name>` (keep it in one target)
- `dx cannot read which sources <kind> "<name>" builds` (write `srcs` as a list, constant, `glob` or `select`; without `--apply` it exits `1`)

Reports: none.

With `--output json`: `command_started` (`mode` `check`, or `default` with `--apply`), one `change` per file (`path`, `kind` `create` or `modify`, `edit_count`, `effect` `proposed`, `applied` or `refused` with a `reason`) and `command_finished` with `results_complete`, `exit_code` and `changes`.

`info` notices with a `path`: `ignored_import`, `ancestor_owned`, `name_taken`, `missing_main`, `lost_deps`, `dep_notice` (unneeded, unplaced or cycle dependencies, a target that keeps a macro other than the `map_kind` one, or a load of a `.bzl` file that Bazel cannot load; unplaced dependencies carry `fix`), `skipped_file`, `third_party_file`, `foreign_schema`. Others are `unreadable_sources` and `unused_directive` (`warning` when it fails the run) and the lock steps `wiring`, `wiring_pending` and `wiring_failed`. Errors are `bazel_failed` and one `generation_failed` per extension error, with `language`; an unresolved or ambiguous import also has `kind`, `import` and `fix`.

## Unused directives

A run over the whole repo names each `resolve`, `resolve_regexp`, `exclude` or `ignore` line that no longer does anything, as ``<path>:<line>: `<text>` does nothing; delete the line``. dx does not delete it. An unused `resolve` fails `dx generate` and `dx check` with exit `1` when a dx target of its language is under it; `--apply` only names it. Unused `exclude` and `ignore` lines say `does nothing in this checkout`, since another checkout may need them. A scoped run or a failed extension reports none.

## Exit codes

| Code         | Meaning                                                                                                                                              |
| ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`          | Success.                                                                                                                                             |
| `1`          | Stale files or wiring, an unused `resolve` line, unreadable sources, a failed wiring step or `generate_targets`, a refused file or generation error. |
| `2`          | Usage or scope error.                                                                                                                                |
| `36`         | dx could not create its temporary or profile directory.                                                                                              |
| Bazel's code | Bazel failed.                                                                                                                                        |
