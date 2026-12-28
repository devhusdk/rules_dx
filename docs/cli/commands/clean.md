# `dx clean`

Use `dx clean` to throw away the local state dx can rebuild, when that state looks stale or broken, or to
[free disk space](#free-disk-space).

```sh
dx clean
dx clean --bazel
dx clean --expunge --bazel-startup-option=--output_base=/path/to/base
```

Run `dx sync` afterwards. Editors lose their tool links until you do, so the output ends with `next: dx sync`.

## Usage

```text
dx clean [--bazel | --expunge]
dx clean --disk [--apply] [--bases] [--download-age=<days>]
```

Without `--disk`, `dx clean` acts at once.

## Flags

| Flag                             | What it does                                          |
| -------------------------------- | ----------------------------------------------------- |
| `--bazel`                        | Also run `bazel clean`. Not with `--expunge`.         |
| `--expunge`                      | Also run `bazel clean --expunge`. Not with `--bazel`. |
| `--disk`                         | [Free disk space](#free-disk-space) instead.          |
| `--apply`                        | Delete what `--disk` lists.                           |
| `--bases`                        | Add every free slot's output base. Needs `--disk`.    |
| `--download-age=<days>`          | Downloads unused this long. Needs `--disk`.           |
| `-o, --output text\|json`        | Choose the output format.                             |
| `--workspace <dir>`              | Use this workspace directory.                         |
| `-q, --quiet`                    | Hide summaries.                                       |
| `-v, --verbose`                  | Show more logs.                                       |
| `--color auto\|always\|never`    | Set color output.                                     |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.            |

`--bazel` and `--expunge` use your `--bazel-startup-option` values. Bazel keeps its build outputs in an _output base_ directory. In a `dx worktree` slot, pass the slot's `--output_base`, and only that slot's output base is cleaned.

In a slot, `dx clean --bazel`, `dx clean --expunge` and `dx worktree hook bazel` refuse a Bazel `clean`, and nothing is removed. Rerun with `--noremote_accept_cached`, or release the slot and add a fresh one.

## Scopes

None. A scope is a usage error.

## What it removes

`dx clean` only touches `.cache/dx/`. Committed files under `.dx/` stay. Do not `rm -rf .dx`.

It deletes these entries of `.cache/dx/`:

- `setups`, `environments`, `generated`;
- `config`, the tool configs dx generates;
- `bin`, `bin.next`, `bin.prev`;
- `ide`, `docs`, `profile`;
- `results.json`, `remote_cache_last_run.json`, `sync.targets`;
- the caches `generate_clean`, `dx_build`, `digest_stat_cache`, `input_stat_cache`, `stamp_stat_cache` and `override_stat_caches`;
- the entries in `leases` that no running process holds.

It keeps:

- `fuzz/`: your crash reproducers.
- `bench/`: your benchmark baselines.
- `advisory/`: it keeps `dx security --offline` working. Delete it by hand if you want it gone.
- `launcher/`: the running `dx` may be using it.
- `remote_cache.bazelrc`: dx does not read it. Put its lines in `user.bazelrc`.
- `timings/`: your build traces.

When the workspace is your home directory, `.cache/dx/` is also the cache that every workspace shares, with the downloaded `dx` binaries. `dx clean` then stops and removes nothing. Set `DX_CACHE_DIR` to another directory in every shell, then run it again.

dx waits up to 10 seconds for the commit lock, `.cache/dx/.commit.lock`. If another dx command still holds it, `dx clean` exits `1` and names that command. With `--bazel` or `--expunge`, dx runs Bazel after it removes the local entries.

## Free disk space

`dx clean --disk` lists what can be deleted outside the workspace: old [`dx worktree`](worktree.md) slots, Bazel
output bases and downloads. It exits `1` when it found something. `--apply` deletes it and exits `0`. Branches are
always kept. It leaves `.cache/dx/` as it is, and it runs from any slot.

```sh
dx clean --disk
dx clean --disk --apply
```

| Listed                                                               | When                                                                                                                                       |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Free slots                                                           | Idle for 30 days, over the slot limit, left by a failed delete, or with work that `release --force` gave up and that did not change since. |
| Held slots, to release                                               | Unused for 8 hours after the holder exited, or for 24 hours while it still runs. The checkout stays and its output base is deleted.        |
| External worktrees                                                   | Merged, not locked, not on a local branch, no Bazel server, and not changed in the last 24 hours.                                          |
| Output bases                                                         | Their checkout is gone, and they were last used 24 or more hours ago. `--bases` adds the output base of every free slot.                   |
| Caches in free slots                                                 | They can be rebuilt.                                                                                                                       |
| Stale config directories, such as `bazel-out/k8-fastbuild-ST-<hash>` | Nothing in them changed for 3 days, no link in the slot points to them, and the slot's Bazel server is not running.                        |
| Repository cache downloads                                           | Unused for 30 days, or for `--download-age` days.                                                                                          |
| Bazel versions that Bazelisk downloaded                              | No checkout names them, and they are more than 24 hours old.                                                                               |
| Bazel installs in `install/` of an output user root                  | No Bazel server or other process uses them, and for an hour neither did a build in an output base dx knows. Linux only.                    |
| dx source builds in `<cache>/dx/source`                              | Their main checkout is gone, and nothing used them in the last 24 hours. `--bases` adds the output bases of the others.                    |

Bazel and Bazelisk download or rebuild a deleted item when a build needs it. Deleting a dx source build leaves its
directory with an empty `lock` file, so a build that starts meanwhile waits and then starts from nothing.

`dx clean --disk` never deletes a checkout that a process works in, or one with [work to keep](worktree.md#work-dx-keeps) unless
`release --force` gave exactly that work up. The line of such a slot says
``with work that `release --force` gave up (<reason>)``, and its JSON event has a `reason`. `dx clean --disk` checks
each item again right before it deletes it. A kept item prints its reason:
`in use`, `dirty`, `unpushed`, `ignored files`, `operation in progress`, `no checkout` or `missing` for a slot,
`server`, `recent` or `busy` for a config directory, `pinned` or `busy` for a Bazel version, `busy` for a dx source
build that is used again, and `unreadable` for one whose `checkout` file it cannot read. A kept external worktree prints
`kept external worktree <branch> (<reason>): <path>`. While dx cannot read a file of
Bazelisk's download list, it deletes no Bazel version and prints `kept every Bazel version (unreadable): <path>`.
A held slot that dx fails to release is skipped, and its reason is the error. A download that dx cannot delete
prints `skipped repository cache downloads (cannot delete), <n> entries: <cache>`. The next `dx clean --disk` lists
it again, as it does a Bazel version that dx cannot delete. An unused Bazel install that a process dx cannot see
may use prints `kept install base (hidden processes): <path>`. On macOS and Windows that is every unused install: a
container runs there in a virtual machine, where dx cannot see its Bazel server. With the `.dx/bazelrc` preset of
`dx init`, Bazel itself deletes installs unused for 7 days.

dx looks for Bazel installs only in Bazel's default output user root, in one that a `.bazelrc` names with
`--output_user_root`, and in one that a running server uses. It deletes only what Bazel or dx named: 32 hex
digits, or the name of a [halfway deleted install](worktree.md#low-disk).

dx empties an output base only when Bazel chose its directory, or when it is inside its own workspace or in the
same slot as its workspace. It keeps the others and prints one of these reasons. For the output base of a free
slot, it does so only with `--bases`.

| Reason             | The output base                                                                              |
| ------------------ | -------------------------------------------------------------------------------------------- |
| `server`           | has a Bazel server.                                                                          |
| `link`             | is a link to another directory.                                                              |
| `custom path`      | is in a directory that `--output_base` names. Bazel does not record whether that was a link. |
| `hidden processes` | may have a Bazel server that dx cannot see.                                                  |

Delete such a directory yourself when nothing uses it.

- A held slot counts as unused only when no `dx` command ran in it, its Bazel server was idle, no
  process works in it or has a file in it open, the tree is clean and every commit is on a remote.
- `dx clean --disk` releases no held slot when it cannot read one of your processes. That is always so on
  Windows, and on Linux while a command you started with `sudo` runs.
- `dx clean --disk` lists no Bazel version while a checkout names one it cannot resolve, such as
  `last_green` or `latest-1`, or has a version file it cannot read. It reads `.bazelversion`,
  `USE_BAZEL_VERSION` in `.bazeliskrc` and the `USE_BAZEL_VERSION` variable.
- `dx clean --disk` looks for downloads in Bazel's own repository cache and in each `--repository_cache` that the
  `.bazelrc` of a workspace names. It looks for output bases in Bazel's output root and in each
  `--output_base` it has seen a server use.

`--download-age` defaults to 30 days and takes at most 36500. `--bases` lists the output bases that Bazel placed.

## Output

Text prints:

```text
removed .cache/dx/bin (1024 bytes)
dx clean: removed 1 paths (1024 bytes)
next: dx sync
```

JSON emits one `notice` with code `clean_removed` per path, with `path` set and the byte size in `message`. Then it emits one more `clean_removed` notice with the total. A failure emits a `clean_failed` error, or `bazel_failed` when `bazel clean` fails.

With `--disk`, text prints one line per item, then `dx clean: <size> to reclaim; run dx clean --disk --apply`.
With `--apply` it ends with `dx clean: pruned <size>`. When there is nothing, it prints `dx clean: nothing to prune`.
`--output=json` streams `command_started`, one `slot` event per item and `command_finished`, and `notice` events for
warnings. The `action` of a `slot` event is `prune`, `prune_base`, `prune_cache` or `prune_downloads`, and `state` is:

| State              | Meaning                                                                  |
| ------------------ | ------------------------------------------------------------------------ |
| `free`             | A slot, output base or cache in a free slot.                             |
| `external`         | A worktree outside the pool.                                             |
| `release`          | A held slot to release. `disk_bytes` counts the output bases it deletes. |
| `orphaned`         | The output base of a removed checkout.                                   |
| `source`, `config` | A dx source build, or a stale config directory.                          |
| `unused`           | A Bazel install no server uses.                                          |
| `unpinned`         | A Bazel version no checkout names.                                       |
| `stale`            | Old downloads in a repository cache.                                     |
| `kept`, `skipped`  | An item dx leaves, with a `reason`.                                      |

`dx clean` writes no reports.

## Exit codes

| Code | Meaning                                                                                                                              |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `0`  | Success.                                                                                                                             |
| `1`  | `--disk` found something to delete and `--apply` was not given.                                                                      |
| `1`  | `.cache/dx/` is also the shared dx cache, the commit lock stayed busy, a path vanished while dx deleted it, or `bazel clean` failed. |
| `2`  | Usage error, including any scope, or `--apply` without `--disk`.                                                                     |
| `36` | A delete failed on an I/O error such as permission denied.                                                                           |
