# `dx clean`

Use `dx clean` to throw away the local state dx can rebuild, when that state looks stale or broken.

```sh
dx clean
dx clean --bazel
dx clean --expunge --bazel-startup-option=--output_base=/path/to/base
```

Run `dx sync` afterwards. Editors lose their tool links until you do, so the output ends with `next: dx sync`.

## Usage

```text
dx clean [--bazel | --expunge]
```

`dx clean` acts at once. There is no check mode and no `--apply`.

## Flags

| Flag                             | What it does                                          |
| -------------------------------- | ----------------------------------------------------- |
| `--bazel`                        | Also run `bazel clean`. Not with `--expunge`.         |
| `--expunge`                      | Also run `bazel clean --expunge`. Not with `--bazel`. |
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
- `quality_set`, the languages whose tools dx fetches;
- the caches `generate_clean`, `dx_build`, `digest_stat_cache`, `input_stat_cache`, `stamp_stat_cache` and `override_stat_caches`;
- the entries in `leases` that no running process holds.

It keeps:

- `fuzz/`: your crash reproducers.
- `bench/`: your benchmark baselines.
- `advisory/`: it keeps `dx security --offline` working. Delete it by hand if you want it gone.
- `launcher/`: the running `dx` may be using it.
- `remote_cache.bazelrc`: your remote cache settings.
- `timings/`: your build traces.

When the workspace is your home directory, `.cache/dx/` is also the cache that every workspace shares, with the downloaded `dx` binaries. `dx clean` then stops and removes nothing. Set `DX_CACHE_DIR` to another directory in every shell, then run it again.

dx waits up to 10 seconds for the commit lock, `.cache/dx/.commit.lock`. If another dx command still holds it, `dx clean` exits `1` and names that command. With `--bazel` or `--expunge`, dx runs Bazel after it removes the local entries.

## Output

Text prints:

```text
removed .cache/dx/bin (1024 bytes)
dx clean: removed 1 paths (1024 bytes)
next: dx sync
```

JSON emits one `notice` with code `clean_removed` per path, with `path` set and the byte size in `message`. Then it emits one more `clean_removed` notice with the total. A failure emits a `clean_failed` error, or `bazel_failed` when `bazel clean` fails.

`dx clean` writes no reports.

## Exit codes

| Code | Meaning                                                                                                                              |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `0`  | Success.                                                                                                                             |
| `1`  | `.cache/dx/` is also the shared dx cache, the commit lock stayed busy, a path vanished while dx deleted it, or `bazel clean` failed. |
| `2`  | Usage error, including any scope or `--apply`.                                                                                       |
| `36` | A delete failed on an I/O error such as permission denied.                                                                           |
