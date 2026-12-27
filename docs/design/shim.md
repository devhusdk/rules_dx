# Shim design

This page fixes how the global `dx` shim builds dx inside a rules_dx checkout.

## Build contract

- The shim holds no build logic for the rules_dx repo. `dx/launch/shim.json` is the whole contract between the shim and the repo.
- `shim.json` holds `target`, the label the shim builds; `binary`, the workspace-relative path of the built dx without the host's executable suffix; `flags`, the workspace-relative path of the flags file; and `options`, the verb options of a build that has no flags file.
- The flags file holds `{"startup": [...], "options": [...]}`. The shim runs `bazel <startup> build <options> <target>`, then runs `binary`. With a missing or unreadable flags file, the shim runs `options` with the startup options, disk cache and remote cache that dx itself would choose. So the first build in a fresh clone reads the remote cache, and the flags dx records after it are the same. When dx would not use the remote cache, for example because it rejects the key, the shim turns it off in the recorded flags too.
- dx writes the flags file at the end of every run in a workspace that has `shim.json`. It records the startup options, verb options, default build mode, quality set and shared settings that its own `build` uses, so the shim's build reuses dx's Bazel server, fetched repositories and analysis cache.
- The shim skips Bazel while its stamp of the workspace, the build arguments and the binary all match.
- `dx worktree` runs one shared dx in every checkout of the repo, because leasing and releasing slots does not depend on the sources in a slot. The shim copies the main checkout's `HEAD` tree to `<cache>/source/<key>/src`, reads `shim.json` there, builds it as it would without a flags file and with `--max_idle_secs=600`, copies the binary to `<cache>/source/<key>/bin/<tree>/dx`, and then writes the tree id to `<cache>/source/<key>/tree`.
- The main checkout builds the shared dx again when its `HEAD` tree changes. Any other checkout runs the copy as it is, and builds only when there is none. So a `HEAD` that does not build, or a pruned output base, never stops you from releasing a slot.
- Each tree has its own copy, so a new build never replaces a dx that runs, which Windows refuses. The copy a build replaces stays until the next one, for a command that has just read the old tree id.
- `dx --version` in a worktree prints the version in that worktree's `MODULE.bazel` and builds nothing. In the main checkout, and so in a fresh clone, it builds dx from source and runs it.
- A checkout without a main checkout, such as a worktree of a bare repository, builds dx in place for `dx worktree` too.
- A failure of the shim prints the same `error` and `command_finished` events as dx when the caller asks for JSON. A failed build names Bazel's exit code and quotes its errors, never the Bazel command line.
- The contract only grows. A key is never renamed, removed or given a new meaning, and the shim ignores keys it does not know. A change to the target, the binary path or the flags is made in the repo, never in the shim.
- A workspace that uses a released dx never reads `shim.json`. The shim fetches that release and checks its sha256.

## Trust in a released dx

- The expected sha256 never comes from the server that serves the binary. It comes from `MODULE.bazel.lock`, from `DX_SHA256`, or from the shim itself for the version it was released with. A project that asks for that version and whose lock has no sha256 yet gets the shim's own, so dx starts before the project has any dx setup.
- `dx_prebuilt` records the sha256 of each dx binary as a fact in `MODULE.bazel.lock`. It takes them from the pins in the rules_dx source archive, which Bazel verifies against the registry.
- A release publishes dx only inside its archive. The shim and `dx_prebuilt` download the archive, and the pinned sha256 is that of the binary in it.
- With no sha256 to compare, the shim runs dx through Bazel or stops. It never runs an unchecked binary.
- The shim hashes a cached binary only when the file's size, times or file id differ from its stamp, so a warm start reads no binary.
