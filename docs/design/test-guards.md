# Test guards

The guards check the rules of `docs/design/tests.md`.

## Snapshots

- `@dx_test_tags_sources//:sources.json` snapshots every `BUILD`, `BUILD.bazel` and `.bzl` file. Its repository rule links the files and lists the directories, so a BUILD edit reruns only the snapshot action. Where Bazel copies files instead of linking them, as on Windows without symlinks, the rule watches them all in one call and a BUILD edit fetches it again.
- `@dx_test_tags_sources//:files.json` snapshots `MODULE.bazel`, `.dx/bazelrc`, `<lang>/lang.json`, `<lang>/README.md` and repository `*.BUILD` and `*.BUILD.bazel` files.
- `@dx_consumer_fixtures//:<lang>.json` snapshots the text files under `<lang>/tests/consumer`, and `@dx_consumer_fixtures//:consumer.json` those of every language. Its repository rule walks only those directories, so a fixture edit reruns only the tests that read its language.
- A test that walks the module tree declares the snapshots and sets `DX_SOURCES_JSON`, `DX_FILES_JSON` and `DX_PATHS_JSON`. A Python test writes them into a scratch tree.

## Determinism

- `determinism_check relocated <first> <second>` reads two compact execution logs of the same build in two output bases, both with the cache on. It fails for a spawn of the second build that is not a cache hit, for an action key that differs between the logs, for a spawn that only the first build has, and when the logs have no spawn in common.
- `determinism_check relocated --bazel <bazel> --out <dir> <patterns>` builds the patterns twice, each in a fresh output base under `<dir>` with the cache on, then compares the two logs the same way.
- The builds pass `--norun_validations` and `--build_tag_filters=-dx-clippy-lint`, so lint actions are not built. Each build deletes its output base after `shutdown`.
- Flags precede `--`, patterns follow, so `-//pkg/...` excludes.
- The evidence workflow with `relocate` runs its scope twice, the second time in another output base and with other values of `USER`, `HOME`, `LANG`, `TZ`, `TMPDIR` and `JAVA_HOME`. The second `PATH` reaches the same directories through a link to the file system root, or through another drive letter on Windows, so a host tool that is found through `PATH` has another path. The same comparison then fails for an action that takes one of these values or paths from the host. It does not see a host tool that is found without `PATH`, such as the bash that `BAZEL_SH` names or a tool with a fixed absolute path, because its path stays the same. The second run uses no repository contents cache, local or remote, so each repository rule it needs runs again.
- `action_replay_test` in `//tools/testing:action_replay.bzl` collects the spawn actions of its `targets` and their `deps` with an aspect and runs each one once in a scratch root, with copies of the workspace sources, comparing the output bytes with the outputs Bazel wrote, so a replay that differs from the build, its remote cache hits included, fails. On macOS it selects the Xcode that the action's `XCODE_VERSION_OVERRIDE` names, as Bazel does. It is a cached test keyed on those actions and inputs. It lists the actions it does not replay, which read the runfiles tree of a tool that no attribute of their rule names. `//tools/testing/action_replay` holds the replay code.
- `rebuilt_identical_test` in `//tools/testing:rebuilt_identical.bzl` builds its `targets` in the configuration of the test, which other targets share, and in one that adds a `TZ`, so each build has its own output tree, and fails when an output of an action behind the default outputs differs. Path mapping can give both builds one action key, and then the second build is a cache hit: the test replays such an action once and compares that instead. It also fails when an action can neither be built twice nor replayed, or when no action it sees writes an output of `targets` or an input that a visited target owns. It does not check the inputs that come from targets behind other attributes, such as the packages of `node_modules`. A rule that applies an aspect of its own passes the actions of that aspect on in `AspectReplayInfo`. `//tools/testing:rebuilt_identical_behaviour_test` shows each failure. With `in_exec`, the exec configuration of the second build has that `TZ` too, and only the default outputs are compared. `prebuilt_reproducible_test` in `//tools/prebuilt:reproducible.bzl` is one with `in_exec`, and `//tools/prebuilt:recipes_reproducible` holds one per prebuilt recipe.
- `action_replay_test` with `mnemonics` replays only the actions with one of those mnemonics and builds only their inputs and outputs, as `//tools/testing:android_manifest_action_replay_test` does for the manifest merge of an APK.
- `//tools/testing:action_replay_tests` holds one replay test per release language: C++, Go, Haskell, Java, Kotlin, Python, Rust and Scala.
- `action_replay_test` with `relocated` replays each action twice, the second time with its external repositories copied to another directory, and compares the two replays, tree artifact outputs included. `//tools/testing:ruby_install_relocated_test` does this for the gem install, whose toolchain sits wherever the repository cache is. It does not compare with the output Bazel wrote because the install compiles with the `cc` of the host.

## Prebuilt guards

- `tools/testing/consumer/fixtures.bzl` names the languages of the nested `prebuilt_guard_consumer_test` consumer, joined from `GO_GUARD_LANGS`, `RUST_GUARD_LANGS` and `JAVA_GUARD_LANGS`.
- The nested guards pin every registry key of each `//cli/prebuilt:target_tools` tool and write `dx_target_guard`, whose `targets` depend on the hub target of each such tool through a split transition over `@rules_dx//tools/platforms:<key>` for each of its keys. They fail when a target tool does not select its download for each key.
- `//tools/testing/consumer:guard_consumer` writes the rules that carry the check and docs aspects of the consumer's languages. The nested guard loads them from `//core/quality/testdata`, a package that the `visibility()` of every aspect file names.
- The compiled binaries are checked against `tools/testing/consumer/prebuilt_guard_allowlist.txt` by the rules of `//tools/testing/consumer:prebuilt_guard`.
- The guards drop each binary of a repo named by a `repo <canonical repo> <lang>...` allowlist line, a `rules_dx++dx_pins+rules_*` upstream rule set, for a consumer of one of its languages; an unused line is stale.
- The guards drop a rules_dx binary whose every rule is a `java_binary` and whose `deps` hold no rules_dx `java_`, `kt_jvm_` or `scala_` rule with `srcs`.

## Fetch limits

- `//tools/testing/consumer:cold_start_test` follows the `load` statements of `<lang>/defs.bzl` (the `build` scope) and of the `quality.bzl` and `docs.bzl` files that `<lang>/lang.json` names (`check` and `docs`), and of the BUILD files of the targets that dx adds to a command (`COMMAND_TARGETS`). It fails when a scope loads a repository of another language that `tools/testing/consumer/cold_start/limits.txt` does not list for it. An unused entry passes.
- A repository belongs to the language whose module extension or pin file declares it in `MODULE.bazel`, else to the language its name holds.
- The test does not see a repository that only a toolchain or a label fetches. `prebuilt_guard_consumer_test` measures those for its languages against `lazy_repos.txt`.
