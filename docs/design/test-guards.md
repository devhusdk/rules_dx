# Test guards

These guards check `docs/design/tests.md`.

## Snapshots

- `@dx_test_tags_sources//:sources.json` holds every `BUILD`, `BUILD.bazel` and `.bzl` file. Its repository rule links the files, so a BUILD edit reruns only the snapshot action. Where Bazel copies files instead, as on Windows without symlinks, a BUILD edit fetches the rule again.
- `@dx_test_tags_sources//:files.json` snapshots `MODULE.bazel`, `.dx/.gitattributes`, `.dx/bazelrc`, `<lang>/lang.json`, `<lang>/README.md` and repository `*.BUILD` and `*.BUILD.bazel` files.
- `BUILD_FILES` in `@dx_test_tags_sources//:packages.bzl` holds the label of every package's BUILD file, for a `genquery` over the module. Only a package that consumers never load may load it.
- `@dx_consumer_fixtures//:<lang>.json` snapshots the text files under `<lang>/tests/consumer`, and `:consumer.json` those of every language. A fixture edit reruns only its language's tests.
- A test that walks the module tree declares the snapshots and sets `DX_SOURCES_JSON`, `DX_FILES_JSON` and `DX_PATHS_JSON`. A Python test writes them into a scratch tree.

## Determinism

- `determinism_check relocated <first> <second>` reads two compact execution logs of one build in two output bases, cache on. It fails when a spawn of the second build is no cache hit, an action key differs, only the first build has a spawn, or the logs share no spawn.
- `determinism_check relocated --bazel <bazel> --out <dir> <patterns>` builds the patterns twice, each in a fresh output base under `<dir>`, cache on, and compares the logs likewise.
- The builds pass `--norun_validations` and `--build_tag_filters=-dx-clippy-lint` to skip lint actions, and delete their output base after `shutdown`.
- Flags go before `--` and patterns after it, so `-//pkg/...` excludes.
- The evidence workflow with `relocate` runs its scope twice, the second time in another output base and with other values of `USER`, `HOME`, `LANG`, `TZ`, `TMPDIR` and `JAVA_HOME`. The second `PATH` reaches the same directories through a link to the root, or another drive letter on Windows. The comparison fails for an action that takes one of these from the host. It misses a host tool found without `PATH`, such as the bash of `BAZEL_SH` or a tool with a fixed absolute path. The second run uses no local or remote repository contents cache, so its repository rules run again.
- `action_replay_test` in `//tools/testing:action_replay.bzl` collects the spawn actions of its `targets` and their `deps` with an aspect, runs each once in a scratch root with copies of the workspace sources, and fails when an output differs from the one Bazel wrote, remote cache hits included. On macOS it selects the Xcode that the action's `XCODE_VERSION_OVERRIDE` names. It is a cached test keyed on those actions and inputs. It lists the actions it does not replay: those that read the runfiles of a tool that no attribute of their rule names.
- `rebuilt_identical_test` in `//tools/testing:rebuilt_identical.bzl` builds its `targets` in the configuration of the test, which other targets share, and in one with another `TZ`, so another output tree. `//tools/testing:rebuilt_identical_behaviour_test` shows each failure.
  - It fails when an output of an action behind the default outputs or runfiles differs, an action can neither be built twice nor replayed, no action it sees writes a file that the outputs need, or both builds use one file, except an exec tool that is no output or runfile.
  - When path mapping gives both builds one action key, it compares one replay instead.
  - It follows every attribute, but no toolchain. `given_toolchains` names the toolchains whose files it takes as given, and `tools` the toolchain executables whose runfiles its replays need.
  - `compiles` names mnemonics that must be compared. A test without a compared spawn action needs a reason in `compiles_nothing`. With an issue in `pending` it fails when it finds no problem.
  - `unstable_mnemonics` names actions whose outputs may differ because a later action, such as the Zig link on macOS, removes the difference. None may write a default output or a runfile, or have one action key in both builds.
  - Actions that Bazel runs itself, such as file writes and symlinks, are compared only as default outputs or runfiles, unresolved symlinks never.
  - It sees the aspects that generate C++ and Java from schemas through `SchemaCcInfo` and `SchemaJavaInfo` of `//core/codegen:schema.bzl`. Another rule passes on the actions of its own aspect in `AspectReplayInfo`. For a third-party rule, `rebuilt_identical_rule` makes a test that sees them, such as `android_rebuilt_identical_test` for APK dexing.
  - `//d/tests:d_compile_rebuilt_identical_test` compiles all modules of a library in one command, where the official LDC can write other bytes each time and ours must not.
  - `//zig/tests:opt_identical_test` skips Windows hosts, where the PE header still differs between builds.
- `//tools/testing:action_replay_tests` holds one replay test per release language.
- `action_replay_test` with `relocated` replays each action twice, the second time with its external repositories in another directory, and compares both, tree artifacts included. `//tools/testing:ruby_install_relocated_test` does this for the gem install, not comparing with Bazel's output, because the install compiles with the host's `cc`.

## Prebuilt guards

- `tools/testing/consumer/fixtures.bzl` names the languages of the nested `prebuilt_guard_consumer_test` consumer, from `GO_GUARD_LANGS`, `RUST_GUARD_LANGS` and `JAVA_GUARD_LANGS`.
- The nested guards pin every registry key of each `//cli/prebuilt:target_tools` tool and write `dx_target_guard`, whose `targets` depend on each tool's hub target through a split transition over every `@rules_dx//tools/platforms:<key>`. They fail when a tool does not select its download for each key.
- `//tools/testing/consumer:guard_consumer` writes the rules with the check and docs aspects of the consumer's languages. The nested guard loads them from `core/quality/testdata/prebuilt_guard.bzl`, in a package that the `visibility()` of every aspect file names. It is checked in for nested consumers on Windows, which use the source checkout. Refresh it with `bazel run //core/quality/testdata:update_prebuilt_guard` when its diff test fails.
- `//tools/testing/consumer:prebuilt_guard` checks the compiled binaries against `tools/testing/consumer/prebuilt_guard_allowlist.txt`.
- For a consumer of a language in a `repo <canonical repo> <lang>...` allowlist line, the guards drop each binary of that repo, a `rules_dx++dx_pins+rules_*` upstream rule set. An unused line is stale.
- The guards drop a rules_dx binary whose every rule is a `java_binary` and whose `deps` hold no rules_dx `java_`, `kt_jvm_` or `scala_` rule with `srcs`.

## Fetch limits

- `//tools/testing/consumer:cold_start_test` fails when a scope loads a repository of another language that `tools/testing/consumer/cold_start/limits.txt` does not list for it. An unused entry passes. Each scope follows `load` statements:
  - `build`: `<lang>/defs.bzl`.
  - `check` and `docs`: the `quality.bzl` and `docs.bzl` files that `<lang>/lang.json` names.
  - The label of a target that dx adds to a command (`COMMAND_TARGETS`): its BUILD file.
  - `reset`: packages with a setting that llvm runtime transitions reset in every C++ build.
  - `toolchains`: packages with the types and settings of toolchains that `<lang>/lang.json` registers.
- A repository belongs to the language whose module extension or pin file declares it, else to the one its name holds.
- A setting in `RUNTIME_RESET_SETTINGS` and a toolchain type live in a package that loads no rule set, because every build loads it.
- `prebuilt_guard_consumer_test` measures for its languages, against `lazy_repos.txt`, what the test does not see: a repository that only a toolchain, a label or another module's BUILD file fetches.
- It first analyses, each in an empty output base, only the format, lint and typecheck targets of the Java, Rust and Go rules. It fails when that fetched a linter whose adapters check no file class of the language, so a check reaches only the tools of its own files. `e2e_prebuilt_test` checks the same of `dx format`, `dx lint` and `dx typecheck` on one Lua target in a repository that also holds TOML, CSS and a GitHub workflow.
- It then analyses the Go package and its check targets alone, without those of the Markdown and YAML files, whose linters are Node.js and Python programs. It fails when that fetched a repository that Rust owns, or when loading the package reads `core/quality_pins_data.bzl`, the pins of every tool. With the Markdown and YAML checks added it allows what `lazy_repos.txt` lets a JavaScript or Python consumer fetch, which includes `rules_rs`: the package of the Node.js linters loads the JavaScript rules, and those load the Rust ones. It then expunges the output base, because the Go checks fetch linters.
- It also queries the `deps` of a rule with the check aspects of its languages and no sources, and fails when that fetches a repository that loading the rule does not.
- It also analyses `bazel build //...` before any check, and fails when that, or `bazel query 'deps(//...)'` in an empty output base, fetched a repository whose name holds a linter's name, except a Rust crate that only shares the name. The linters are the registry tools that format, lint or have a `//config:tool_*` flag (`core/quality/linters_gen.bzl`). The check turn proves the names: each `@dx_tools` linter it reaches must have such a repository. It misses a linter in a shared repository, such as clang-format in the LLVM tools.
