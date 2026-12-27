# Import design

This page fixes how `dx init` moves the packages of an existing project into the one manifest of `locks.md`.

## Terms

- An old format is a file that lists packages and is not the manifest of its ecosystem, such as `pom.xml`, `requirements.txt` or `yarn.lock`.
- A code manifest is a file with the name of the manifest that dx's strict reader refuses, such as a `Gemfile` with a loop. It counts as an old format.
- An adapter is the program that turns the old formats of one ecosystem into its manifest.

## Flow

- `dx init` finds the old formats of every registered adapter. It skips an ecosystem whose manifest exists at the root, unless that file is a code manifest or holds only the settings of tools. An ecosystem whose adapter imports locks is skipped when its dx lock exists there instead.
- A manifest with only settings goes to the adapter as a base. The adapter keeps its text and adds the packages.
- With `together`, a plain manifest below the root owns its folder and everything below. The adapter gets no file from there.
- An adapter that finds no package returns an empty manifest and no `extra`, and dx writes nothing.
- C and C++ packages have no manifest of their own. They become `bazel_dep` lines, and dx adds only the modules the root `MODULE.bazel` does not have. So every `dx init` with old files present reads them, and changes nothing when no module is missing.
- Before it runs an adapter, and again after it adds those lines, dx runs `bazel mod graph` and writes the version Bazel chose in each `bazel_dep` line where it differs, because the preset makes a difference an error. When that fails, `MODULE.bazel` gets its old text back.
- Without `--apply` it names each file it would import and the manifest it would write. It starts no adapter.
- With `--apply` it writes its own files and the patches a tool needs to build, runs the adapters, writes the manifests, and then runs `dx generate --apply`, which makes the locks.
- An adapter reads all projects of the repository in one run, so they share one manifest.
- Every other import happens once. Afterwards no dx command reads, compares or mentions the old file, except that Gazelle takes the folders, SDK and packages of a C# or F# project from its `.csproj` or `.fsproj`, and dx never changes or deletes it.
- The one exception is a file whose name the new manifest takes: a code manifest, a manifest with only settings, or a root manifest that an imported lock changes. `--apply` renames it to `<file>.old`. When that name is taken, the import fails before the tool starts.
- When the only errors of that `dx generate --apply` are imports it can't place, unresolved or ambiguous, it still writes the BUILD files and lists those imports. Every other error fails it. A later `dx generate` fails on the same imports.
- A failed adapter writes no manifest. Other ecosystems still import, and `dx init` exits non-zero with the reason of the tool.

## Registry

- An adapter is the `import` field of a hub in `<lang>/lang.json`, or of `setup` for packages that go to `MODULE.bazel`: `files`, the names of the old formats, and `tool`, a runnable rules_dx target.
- `files` lists files in order of preference. In one folder dx passes only the matches of the first name that matches, and a root manifest that `files` names and dx can't read. With `together`, it passes the matches of every name.
- A name can hold a folder, such as `requirements/*.txt`.
- The tool is a `dx_subcommand` target named `import`, built like the lock tool in `locks.md`: the crate `<lang>_import` in `<lang>/private/tools/import`.
- `locks` marks an adapter whose old formats are locks beside a manifest that dx already reads, such as `yarn.lock` beside `package.json`. A lock without that manifest in its folder is skipped.
- `unlocked` lets a manifest in `files` count without a lock: only where it has `key`, and `not_beside` is not in its folder. Below another file that is imported, it is skipped.
- Nothing else names an adapter. `dx init` and the docs read the field.

## Adapter

- dx runs `bazel run <tool> -- --root <workspace> --out <file> --file <path>...`, with one `--file` for each old file, sorted, relative to the workspace.
- The adapter writes one JSON object to the `--out` file: `manifest`, the full text of the new file, and `unmoved`, a sorted list of `file`, optional `line`, `what` and `next`. It writes nothing in the workspace.
- `extra`, an optional map from name to text, holds further files that belong to the manifest, such as a lock with the old versions. dx writes them beside the manifest and never over an existing file.
- When the manifest is a pattern such as `*.opam` and the old format has no such name, the adapter names each manifest: it puts them in `extra` and leaves `manifest` empty.
- `modules`, an optional map from name to version, holds the `bazel_dep` lines. dx adds them to the root `MODULE.bazel`, and names each module that is there at an older version.
- The crate `dx_import` holds the flags, the output and the errors. An adapter is one function from the found files to that result.
- Every adapter runs with stdin closed. dx shows its log only when the adapter fails.

## What moves

- Every direct package moves, test and build-time packages included. Packages that only the old tool brings in, and packages of the repository itself, do not.
- A version stays what the old tool chose. When two projects ask for different versions, the newest one moves, and `unmoved` names each project that had another.
- A list of versions the project imports, such as a Maven BOM, moves as that ecosystem writes it.
- Private registries move without their credentials.
- What the manifest can't hold is in `unmoved`: plugins, local files, build steps, a package without a version.
- An adapter never guesses. A package it can't place is in `unmoved`, and a project the tool can't read fails the import.

## Tool

- An adapter asks the old format's own tool, because only the tool knows what parents, properties and scripts add up to. It parses the old file itself only when that file is plain data without inheritance, variables or includes.
- The tool is the one rules_dx pins. When its result depends on the version that the project chose, the adapter uses the project's own wrapper, such as `gradlew`.
- The tool runs project code. Therefore it runs only with `--apply`.
- The tool keeps its home and cache in a scratch directory, and gets the user's proxy and registry settings.

## Build scripts

- A project with a Makefile, CMake or its own scripts is not converted. `dx init` leaves those files and names the guide for them.

## Code manifests

- The ecosystems whose manifest is a script are the ones in `cli/code_manifests`. dx asks the format there whether a file is plain.
- Their adapters use `dx_import::code`: it runs one process for each project in the folder of that project, merges the results, and checks the new text with the strict reader.
- A setting of the project other than its packages is in `unmoved`.

## Tests

- Each adapter has fixture projects under `<lang>/tests/fixtures/`. A table test compares the manifest and `unmoved` for each. It reads a recorded output of the tool, or runs the pinned tool against a registry fixture.
- One table test in `cli/exec_adopt` runs `dx init` with a fake adapter: it covers the plan, the written files, `unmoved` and a failure.
- Every parser has a test with broken input.
