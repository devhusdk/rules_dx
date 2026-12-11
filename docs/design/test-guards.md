# Test guards

The guards check the rules of `docs/design/tests.md`.

## Snapshots

- `@dx_test_tags_sources//:sources.json` snapshots every `BUILD`, `BUILD.bazel` and `.bzl` file. Its repository rule watches every path it reads.
- `@dx_test_tags_sources//:files.json` snapshots `MODULE.bazel`, `<lang>/lang.json`, `<lang>/README.md`, repository `*.BUILD` and `*.BUILD.bazel` files and the `docs/` language and command pages.
- `@dx_consumer_fixtures//:<lang>.json` snapshots the text files under `<lang>/tests/consumer`, and `@dx_consumer_fixtures//:consumer.json` those of every language. Its repository rule walks only those directories, so a fixture edit reruns only the tests that read its language.
- A test that walks the module tree declares the snapshots and sets `DX_SOURCES_JSON`, `DX_FILES_JSON` and `DX_PATHS_JSON`. A Python test writes them into a scratch tree.

## Determinism

- `//tools/testing:determinism_check` builds its patterns twice, each in a fresh output base with no disk or remote cache, and compares the two compact execution logs with `dx_testing_exec_log`.
- With `--kinds` it adds one target per `entry_points` kind of every `<lang>/lang.json`: a `query` lists the non-manual ones, a `cquery` drops those with `IncompatiblePlatformProvider`, and the first label of each kind is kept. The builds pass `--skip_incompatible_explicit_targets`.
- The builds pass `--norun_validations` and `--build_tag_filters=-dx-clippy-lint`, so lint actions are neither run nor compared. Every build action still is.
- Each build deletes its output base after `shutdown`.
- Flags precede `--`, patterns follow, so `-//pkg/...` excludes.
- Outputs match between the logs by path; `<label> <mnemonic>` only names the action. It fails for an output that differs or is in one log only.
- `determinism_check relocated <first> <second>` reads two compact execution logs of the same build in two output bases, both with the cache on. It fails for a spawn of the second build that is not a cache hit, and for an action key that differs between the logs or is in one log only.
- `action_replay_test` in `//tools/testing:action_replay.bzl` collects the spawn actions of its `targets` and their `deps` with an aspect and runs each one twice, in two scratch roots, comparing the output bytes. It is a cached test keyed on those actions and inputs. It lists the actions it does not replay: a tree artifact output, a param file, or two inputs on one runfiles path.

## Prebuilt guards

- `tools/testing/consumer/fixtures.bzl` names the languages of the nested `go_prebuilt_guard_test`, `rust_prebuilt_guard_test` and `java_prebuilt_guard_test` in `GO_GUARD_LANGS`, `RUST_GUARD_LANGS` and `JAVA_GUARD_LANGS`.
- The nested guards pin every registry key of each `//cli/prebuilt:target_tools` tool and write `dx_target_guard`, whose `targets` depend on the hub target of each such tool through a split transition over `@rules_dx//tools/platforms:<key>` for each of its keys. They fail when a target tool does not select its download for each key.
- The compiled binaries are checked against `tools/testing/consumer/prebuilt_guard_allowlist.txt` by the rules of `//tools/testing/consumer:prebuilt_guard`.
- The guards drop each binary of a repo named by a `repo <canonical repo> <lang>...` allowlist line, a `rules_dx++dx_pins+rules_*` upstream rule set, for a consumer of one of its languages; an unused line is stale.
- The guards drop a rules_dx binary whose every rule is a `java_binary` and whose `deps` hold no rules_dx `java_`, `kt_jvm_` or `scala_` rule with `srcs`.
