# Shim design

This page fixes how the global `dx` shim builds dx inside a rules_dx checkout.

## Build contract

- The shim holds no build logic for the rules_dx repo. `dx/launch/shim.json` is the whole contract between the shim and the repo.
- `shim.json` holds three strings: `target`, the label the shim builds; `binary`, the workspace-relative path of the built dx without the host's executable suffix; and `flags`, the workspace-relative path of the flags file.
- The flags file holds `{"startup": [...], "options": [...]}`. The shim runs `bazel <startup> build <options> <target>`, then runs `binary`. A missing or unreadable flags file counts as two empty lists.
- dx writes the flags file at the end of every run in a workspace that has `shim.json`. It records the startup options, verb options, default build mode, quality set and shared settings that its own `build` uses, so the shim's build reuses dx's Bazel server, fetched repositories and analysis cache.
- The shim skips Bazel while its stamp of the workspace, the build arguments and the binary all match.
- `dx worktree` in the main checkout reads `shim.json` from the copied `HEAD` tree and runs `bazel --max_idle_secs=600 build <target>` there, without a flags file.
- The contract only grows. A key is never renamed, removed or given a new meaning, and the shim ignores keys it does not know. A change to the target, the binary path or the flags is made in the repo, never in the shim.
- A workspace that uses a released dx never reads `shim.json`. The shim fetches that release and checks its sha256.
