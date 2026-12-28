# `dx clean`

Use `dx clean` to throw away local state dx can rebuild when it looks stale or broken, or to [free disk space](#free-disk-space).

```sh
dx clean
dx clean --bazel
dx clean --expunge
dx clean --disk
```

Run `dx sync` afterwards so your editor gets its tool links back.

## Usage

```text
dx clean [--bazel | --expunge]
dx clean --disk [--apply] [--bases] [--download-age=<days>]
```

Without `--disk`, `dx clean` acts at once.

## Flags

| Flag                    | What it does                                                                     |
| ----------------------- | -------------------------------------------------------------------------------- |
| `--bazel`               | Also run `bazel clean`.                                                          |
| `--expunge`             | Also run `bazel clean --expunge`.                                                |
| `--disk`                | [Free disk space](#free-disk-space) instead.                                     |
| `--apply`               | Delete what `--disk` lists.                                                      |
| `--bases`               | With `--disk`, add every free slot's output base.                                |
| `--download-age=<days>` | With `--disk`, delete downloads unused this long. Default `30`, at most `36500`. |

The [global flags](README.md) work too. There are no scopes and no reports.

In a [`dx worktree`](worktree.md) slot, `--bazel` and `--expunge` are refused. Rerun with `--noremote_accept_cached`, or release the slot and take a fresh one. Elsewhere, both use your `--bazel-startup-option` values, such as `--output_base`.

## What it removes

Only rebuildable entries of `.cache/dx/`: generated setups, tool configs, binaries, docs, IDE state, results and caches. Committed files under `.dx/` stay; don't `rm -rf .dx`.

Your own data stays: `fuzz/` (crash reproducers), `bench/` (baselines), `advisory/` (for `dx security --offline`), `timings/`, `launcher/` and `remote_cache.bazelrc`.

If your workspace is your home directory, `.cache/dx/` is the shared dx cache and nothing is removed; set `DX_CACHE_DIR` elsewhere. `dx clean` exits `1` if another dx command holds the commit lock for over 10 seconds.

## Free disk space

```sh
dx clean --disk
dx clean --disk --apply
```

This looks outside the workspace. Without `--apply` it lists what it found and exits `1`. It never deletes branches or `.cache/dx/`.

It can delete:

- free worktree slots idle for 30 days, over the limit or given up with `release --force`;
- abandoned held slots (the checkout stays, its output base goes), and merged external worktrees;
- output bases of removed checkouts, caches in free slots and stale `bazel-out` config directories (`--bases` adds the output bases of free slots);
- repository cache downloads, unused Bazel versions and installs, and dx source builds whose checkout is gone.

Anything deleted is downloaded or rebuilt when needed. It never deletes a checkout that a process works in, or one with [work to keep](worktree.md#work-dx-keeps) unless you gave that work up with `release --force`. It keeps whatever it can't verify and prints why.

| Reason             | The output base or item                                        |
| ------------------ | -------------------------------------------------------------- |
| `server`           | has a Bazel server.                                            |
| `link`             | is a link to another directory.                                |
| `custom path`      | was set by `--output_base`.                                    |
| `hidden processes` | may be in use by a process dx can't see, as on macOS, Windows. |

Other reasons are `held`, `locked`, `in use`, `dirty`, `unpushed`, `ignored files`, `operation in progress`, `no checkout`, `missing`, `recent`, `busy`, `pinned` and `unreadable`. Delete those yourself when nothing uses them.

A held slot that dx fails to release is skipped, with the error as the reason. A download it can't delete prints `skipped repository cache downloads (cannot delete), <n> entries: <cache>`, and the next `dx clean --disk` lists it again, as for a Bazel version it can't delete.

With the `.dx/bazelrc` preset of `dx init`, Bazel already deletes installs unused for 7 days.

## Output

```text
removed .cache/dx/bin (1024 bytes)
dx clean: removed 1 paths (1024 bytes)
next: dx sync
```

With `--disk`, you get a line per item, then `dx clean: <size> to reclaim; run dx clean --disk --apply`, `dx clean: pruned <size>` or `dx clean: nothing to prune`.

JSON emits a `clean_removed` notice per path and one for the total, or `clean_failed` / `bazel_failed`. With `--disk`, it streams `command_started`, a `slot` event per item and `command_finished`. The `action` is `prune`, `prune_base`, `prune_cache` or `prune_downloads`, and `state` is `free`, `external`, `release`, `orphaned`, `source`, `config`, `unused`, `unpinned`, `stale`, `kept` or `skipped`.

## Exit codes

| Code | Meaning                                                                                                               |
| ---- | --------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success.                                                                                                              |
| `1`  | `--disk` found something to delete without `--apply`.                                                                 |
| `1`  | `.cache/dx/` is the shared cache, the lock stayed busy, a path vanished while being deleted, or `bazel clean` failed. |
| `2`  | Usage error, including a scope or `--apply` without `--disk`.                                                         |
| `36` | A delete failed on an I/O error such as permission denied.                                                            |
