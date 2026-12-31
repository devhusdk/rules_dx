# Prebuilt rebuild design

This page fixes which tools a publish run builds and where every pinned tool is built again. `prebuilt-releases.md` covers the publish run itself.

## Named tools

`gh workflow run prebuilt.yml --ref main -f branch=<branch> -f tools=<tool>,<tool>` builds, publishes and pins only those tools. An empty `tools` means every tool.

- The `preflight` job asks `release hosts`, of the branch merged into `main`, which hosts build the named tools, and the `build` matrix holds only those. An archive that is the same on every platform has one host, `linux_x86_64`.
- Each named tool still gets two builds on every host that ships it, and they must match.
- `release plan` takes the recipes of the named tools only. `check`, `publish` and `pin` refuse a set that differs from the names in either direction, and files of a tool that was not named.
- `pin` replaces the entries of the named tools and leaves every other entry as the branch has it.
- A pinned tool that was not named may share sources with a named one. `pin` downloads the `.source.tar.gz` of each such release and warns when a file at the same path differs from what this run built from: name that tool too. A download that fails ends the run.
- The warning compares sources only. A change of flags, toolchain or dependency version that changes another tool's bytes shows in the weekly rebuild.

## Unpublished files

`unpublished` in `cli/prebuilt/prebuilt.json` lists, by tool and platform, a file whose inputs changed before a publish run could pin it, with the number of an open issue. It has no `sha256`, so every build takes it from source and no older binary passes as current.

- `<recipe>_pin_test` and `<recipe>_bytes_test` pass for it.
- The rebuild leaves it out.
- `pin` drops the entry once it writes a `sha256` for the file.
- `.github/workflows/switched-off.yml` fails when the issue is closed.

## Full rebuilds

`.github/workflows/prebuilt-rebuild.yml` rebuilds every tool from scratch and publishes nothing. It runs weekly on `main`, and a version release calls it on the commit that it releases.

- Its `prebuilt` job runs both builds of `build.sh` on every host.
- The `prebuilt-verify` job gathers both builds of every host's assets and runs `release verify`. It fails when the builds differ, when an asset is not built, or when a tool's rebuilt sha256 differs from its pin in `cli/prebuilt/prebuilt.json`, naming the tool and both sha256s. It also fails when a pinned release is not public in the repository that `urls` names, lacks a file, or holds a binary with another digest, so a version never ships a pin that a consumer cannot download. A source or licence bundle that differs is reported. Otherwise it writes `dx-prebuilt-sha256sums.txt`, the sha256 of each pinned binary.
- The `attest` job signs `dx-prebuilt-sha256sums.txt` with the release's other manifests, so `gh attestation verify` accepts each prebuilt binary the release pins, though the release does not ship it. `fill_pins` verifies only the version release's own assets.
- The `report` job fails the run unless `prebuilt-verify` passed, so a weekly run whose builds never got a runner fails too.

## Fingerprints

- `<recipe>_fingerprint` is one SHA-256 over the actions that lead to the published file and the content of every file they read. It comes from the build graph, builds none of the recipe and leaves out `__pycache__`, which Python writes while it runs. C++ compile actions count their declared headers, not the ones the compiler reports after it has run, so the value is the same before and after a build. The native launcher of `cli/launcher` counts by path only; the descriptor it reads and the program it starts count by content.
- A publish run computes it in both builds, requires it for every asset and pins it per platform in the `fingerprint` field.
- `<recipe>_pin_test` compares the fingerprint and builds none of the recipe. A changed source, patch, flag, toolchain or dependency version changes it, so the test stays red until a publish run pins the new one, even when the bytes would not change.
- `bazel test //tools/prebuilt:recipes_bytes_tests` builds every recipe of the host and compares the bytes with the pins.
