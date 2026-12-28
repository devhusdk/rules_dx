# `dx worktree`

Use `dx worktree` to give each AI agent session its own warm checkout, called a slot. A slot keeps its build state between branches, so a new branch builds quickly.

```sh
cd "$(dx worktree add feature-x --path-only)"
dx check
git push -u origin feature-x
dx worktree release
```

[Hooks](#hooks) lease and release slots for your agent. A cloud session or container already has its own checkout and needs no slot; see [Cloud sessions](#cloud-sessions).

Each slot has its own Bazel server (the background process that keeps build state in memory) and output base (where Bazel writes its outputs).

```sh
dx worktree add feature-x --create=origin/main
dx worktree list --disk
dx clean --disk
```

The last one [lists old slots and caches to delete](clean.md#free-disk-space).

## Usage

```text
dx worktree add <branch> [--create <ref>] [--force] [--path-only]
dx worktree release [<path>|<slot-number>] [--force]
dx worktree list [--disk]
dx worktree path <branch>
dx worktree hook create|remove|stop|guard|bazel [-- <bazel-args>]
```

A bare `dx worktree` runs `list`. Slots live in `<cache>/dx/worktrees/<repo>/<n>`, where `<cache>` is `$XDG_CACHE_HOME`, else `$HOME/.cache`, else `%LOCALAPPDATA%`.

## Flags

| Flag             | What it does                                                                                               |
| ---------------- | ---------------------------------------------------------------------------------------------------------- |
| `--create <ref>` | `add`: start a new branch from `<ref>`.                                                                    |
| `--force`        | `add`: take a slot held by another holder. `release`: give up unpushed work or free another holder's slot. |
| `--path-only`    | `add`: print only the path.                                                                                |
| `--disk`         | `list`: measure disk use per slot and mark surplus slots `prunable`. Slow.                                 |

The [global flags](README.md) work too. A flag on the wrong subcommand exits `2`. There are no scopes and no reports.

## Subcommands

### `add <branch>`

Leases a slot, checks out `<branch>` in it and prints where the slot is. The branch is the first of: a new one from `--create <ref>`, the local branch, `origin/<branch>`, or a new one from the default branch of `origin`. If `git fetch` fails, dx warns and uses local refs.

You get your own slot for that branch if you have one (`slot_busy` while another `add` still sets it up). Otherwise dx reuses a free or `reclaimable` slot with no [work to keep](#work-dx-keeps), preferring the quickest to switch, or makes a new one up to `DX_WORKTREE_MAX_SLOTS` (default `24`, `0` for no limit). At the limit it exits `1` with `pool_full`: release a slot, run `dx clean --disk` or raise the limit.

`add` refuses a branch checked out outside the pool, or in a slot another holder has; `--force` or [bypass mode](#bypass-mode) takes such a slot over with its files. If the directory holding the branch is missing, move it back or run `dx worktree release --force <path>`.

### `release [<path>|<slot-number>]`

Frees that slot, or the one you are in. It stops the slot's Bazel server and detaches the checkout; the branch stays.

- A slot with [work to keep](#work-dx-keeps) needs `--force`. The files stay until `dx clean --disk --apply` deletes the slot. Changes you make afterwards are kept again.
- Another holder's slot needs `--force` or bypass mode, unless it is `reclaimable`.
- It exits `1` with `slot_busy` while a `dx` command runs in the slot.
- For a worktree outside the pool, it removes the checkout and keeps the branch.

### `list`

```text
1	feature-x	session 7f3a agent a91c pid 4121	held	server	-	/home/me/.cache/dx/worktrees/app/1
2	(detached)	-	free	no server	-	/home/me/.cache/dx/worktrees/app/2
1 bazel server(s) running, 2.1 GiB resident
```

The columns are slot, branch, holder, state, server, disk use (with `--disk`) and path.

| State         | Meaning                                                                                                        |
| ------------- | -------------------------------------------------------------------------------------------------------------- |
| `held`        | A holder leases it.                                                                                            |
| `free`        | `add` can reuse it. With a reason, such as `free (dirty)`, it holds work you gave up and `add` passes over it. |
| `reclaimable` | Its holder is gone, so others can take or release it.                                                          |
| `external`    | A worktree outside the pool.                                                                                   |

`busy` after the state means a `dx` command is running there. `prunable` means `dx clean --disk` can delete it. The reason `missing` means the directory is gone, and `record unreadable` that dx cannot read the [lease](#leases).

### `path <branch>`

Prints the path of the checkout that holds `<branch>`, or exits `1`.

## Work dx keeps

`add`, `release` and `dx clean --disk` never throw work away. `release` exits `1` with one of these codes, and only `--force` gives the work up:

| Code                    | The checkout has                                                                                              |
| ----------------------- | ------------------------------------------------------------------------------------------------------------- |
| `dirty_slot`            | uncommitted changes, also in a submodule or in files marked `--assume-unchanged` or `--skip-worktree`.        |
| `unpushed_commits`      | a commit on no remote, or a submodule stash or unpushed commit (a commit only a tag holds counts).            |
| `ignored_files`         | ignored files that dx cannot restore (`release` names them), or files in a submodule that is not checked out. |
| `operation_in_progress` | a rebase, merge, cherry-pick, revert or bisect.                                                               |
| `not_a_checkout`        | no `.git`, or a missing directory while git still holds work from it.                                         |

Ignored files that don't count: `bazel-*` links, unchanged files that `add` or dx made (such as `ruff.toml`), and `.cache/dx/` apart from your data in `advisory/`, `bench/`, `fuzz/`, `launcher/`, `timings/` and `remote_cache.bazelrc`.

## When a slot is in use

Any process working in a slot, even an idle shell, stops others from taking, releasing or deleting it. Close it, or pass `--force`.

dx only cleans up what it can tell is unused. From inside a container or sandbox it cannot see the host's processes, so run `dx clean --disk --apply` on the host. Don't share Bazel's output root with a virtual machine such as Docker Desktop's.

## Files copied into a slot

`add` copies `user.bazelrc` from the main checkout, plus the ignored files that match your `.worktreeinclude`. It also writes the slot's Bazel settings (idle timeout, heap, disk cache, worker memory) into the slot's `user.bazelrc`, so plain `bazel` behaves like `dx`. Your own lines and settings win.

Because `user.bazelrc` can hold a key, this needs it listed in `.gitignore`; otherwise the slot gets neither the file nor the settings.

## Leases

A slot belongs to one holder: an agent session, agent and process. Other `dx` commands in a slot leased to another session exit `2` and name the holder. In a free slot they exit `1` and ask for `dx worktree add <branch>`. A holder that is gone keeps its slot for 30 minutes. `dx status --all` in a slot shows the lease.

Leases are stored in `<n>.json`. If dx cannot read one, the slot counts as in use and you get `record_unreadable` with the path. Repair the file, or save your work and run `dx worktree release --force <path>`.

## Output

`add` prints `dx worktree: <branch> is in slot <n> at <path>`, and `release` prints `dx worktree: released slot <n> at <path>` (or `removed <path>` for an external worktree).

`--output=json` streams `command_started`, one `slot` event per slot and `command_finished`; `add` and `list` add a `summary` event. Warnings are `notice` events such as `fetch_failed`, `record_unreadable` and `bazel_unused`.

- `slot`: `action`, `path`, `state` (a `list` state, or `removed`, `kept`, `skipped`), `server`, and optionally `slot`, `branch`, `holder`, `reason`, `base`, `disk_bytes`, `entries`, `busy`, `prunable`.
- `summary`: `slots`, `servers`, `servers_rss_bytes`, `server_rss`, when the host reports them `memory_total_bytes`, `memory_available_bytes` and `cache_free_bytes`, and with `--disk` `disk_bytes` and `disk_cache_bytes`.

## Exit codes

| Code              | Meaning                                                                                                                                                                                                                                                               |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`               | Success.                                                                                                                                                                                                                                                              |
| `1`               | Branch checked out elsewhere, work to keep, `slot_busy`, `busy`, `pool_busy`, `pool_full`, `lease_changed`, `record_unreadable`, `no_home`, `disk_full`, `path` found nothing, or a hook failed.                                                                      |
| `2`               | Usage error such as `invalid_branch`, `not_a_slot`, `not_a_repository`, `bare_repository`, `no_main_checkout`, `branch_exists`, an unknown `--create` ref, a flag on the wrong subcommand, another holder's slot without `--force`, or a `dx` command in such a slot. |
| `36`              | dx could not create its temporary or profile directory.                                                                                                                                                                                                               |
| `77`              | `hook bazel` refused the Bazel call.                                                                                                                                                                                                                                  |
| `128` plus signal | Ctrl-C, `SIGTERM` or `SIGHUP` stopped `add`, `release`, `list --disk` or `hook create`.                                                                                                                                                                               |

## Cloud sessions

Build once in your environment's setup script, so new sessions start warm. For Claude Code on the web, install Bazelisk and `dx`, then add:

```sh
cd /home/user/<repo>
timeout 270 dx build //app/... || true
```

The script starts in `/home/user` without the environment's variables. Claude Code saves the result only if it ends within about five minutes, hence `timeout`. Build just what you work on, because `//...` of a large repo can fill the disk. The saved result lasts about two days.

## Hooks

With hooks, your agent leases and releases slots by itself. Write them, then commit them:

```sh
dx init --apply --agents claude,codex
```

`dx` must be on `PATH`. Existing entries are kept; see [Agent files](init.md#agent-files). `dx status` shows `agents` as `warn` when a hook is missing or `CLAUDE.md` does not import `AGENTS.md`.

| Agent          | Hooks file              | Hooks                                  |
| -------------- | ----------------------- | -------------------------------------- |
| Claude Code    | `.claude/settings.json` | `create`, `remove`, `stop` and `guard` |
| Cursor         | `.claude/settings.json` | `guard`                                |
| Codex          | `.codex/hooks.json`     | `guard` (trust it with `/hooks`)       |
| Gemini CLI     | `.gemini/settings.json` | `guard` (in a trusted folder)          |
| GitHub Copilot | `.github/hooks/dx.json` | `guard`                                |

- `create` leases a slot on branch `worktree-<name>`, `remove` releases it, and `stop` marks an agent's slots `reclaimable` and stops their Bazel servers. They exit `1` with a `next:` line on failure.
- `guard` exits `2` to block `git worktree add`, `remove` and `prune`, and, in a slot another agent holds, `git checkout`, `switch`, `reset`, `rebase`, `fetch`, `pull`, `stash`, `commit`, `bazel` and `dx build`, `test` or `check`. In the main checkout it only tips you to use `dx worktree add`. In a Claude Code cloud session `add` warns `cloud_slot`.
- `bazel` is run by `dx` itself and refuses `bazel clean` in a slot.

No hook asks for permission or blocks `dx deploy --apply`.

## Bypass mode

`DX_AGENT_BYPASS=1`, or an agent running with `bypassPermissions`, turns refusals into warnings: `add` takes over another holder's branch (`branch_taken_over`) or goes past the slot limit (`pool_full`), `release` frees another holder's slot (`slot_leased`), and `dx` commands run in leased slots. Only `bypassPermissions` stops `guard` from blocking; `guard` ignores `DX_AGENT_BYPASS`. `release` still needs `--force` for unpushed work.

## Agent sessions

dx recognizes agents such as Claude Code, Codex, Cursor and Gemini CLI from their environment variables and then defaults to `json` output with no Bazel progress. `--output` and `DX_OUTPUT` win, and CI ignores this.

## Memory

A slot's Bazel server gets a 3 hour idle limit, a heap limit and a worker memory limit sized from your machine (or cgroup), so several slots fit at once. Set `DX_BUILD_SLOT_MEMORY` (GiB per build, default `8`) higher to plan for fewer, larger builds. The heap is 8 to 18 GiB.

Your own values win: a `startup` line in a bazelrc for the idle limit and heap (also `JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS`, `JDK_JAVA_OPTIONS`), and `--experimental_total_worker_memory_limit_mb` for workers.

## Low disk

When less than 10 percent and less than 20 GiB is free, or less than 1 GiB, `add`, `release` and `hook create` delete unused output bases and downloads, and say what they removed. Leases, checkouts and your files stay; the next build just starts cold. Below 1 GiB `add` exits `1` with `disk_full`: run `dx clean --disk --apply --bases`.

Once a day they also remove Bazel installs and versions unused for 7 days, downloads unused for 30, output bases of free slots, and output bases unused for 7 days whose workspace is gone. dx keeps anything it cannot check, and never empties an output base that `--output_base` put elsewhere.

## Remote cache

Slots read the remote cache but don't upload, since they share the local disk cache. Set `DX_REMOTE_CACHE_READ_ONLY=0` to upload from a slot.

## Shared disk cache

The main checkout and every slot share a disk cache at `<cache>/dx/disk-cache`, unless your rc files set `--disk_cache`, or in CI. Turn it off for one run:

```sh
dx build //... -- --disk_cache=
```

It is trimmed to 40 GB and 14 days. Change that in `~/.bazelrc`:

```text
common --disk_cache_gc_max_size=80G
common --disk_cache_gc_max_age=30d
```
