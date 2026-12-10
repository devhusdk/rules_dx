# `dx worktree`

Use `dx worktree` to give each AI agent session its own warm checkout, called a slot.
A slot keeps its Bazel server, its output base and its caches between branches. The
Bazel server is the background process that keeps build state in memory. The output
base is the directory where Bazel keeps build outputs.

```sh
dx worktree add feature-x
dx worktree add feature-x --create=origin/main
dx worktree add feature-x --path-only
dx worktree release
dx worktree list --disk
dx worktree prune --apply
```

## Usage

```text
dx worktree add <branch> [--create <ref>] [--force] [--path-only]
dx worktree release [<path>|<slot-number>] [--force]
dx worktree list [--disk]
dx worktree path <branch>
dx worktree prune [--apply] [--bases] [--download-age=<days>]
dx worktree hook create|remove|stop|guard|bazel [-- <bazel-args>]
```

A bare `dx worktree` runs `list`. Slots live in `<cache>/dx/worktrees/<repo>/<n>`.
`<cache>` is `$XDG_CACHE_HOME`, else `$HOME/.cache`, else `%LOCALAPPDATA%`.

## Flags

| Flag | What it does |
| --- | --- |
| `--create <ref>` | Start a new branch from `<ref>`. `add` only. |
| `--force` | `add`: take a slot held by another holder. `release`: discard unpushed work or free another holder's slot. |
| `--path-only` | Print only the path on stdout. `add` only. |
| `--disk` | Measure disk use per slot and mark surplus slots `prunable`. `list` only, slow. |
| `--apply` | Delete what `prune` lists. `prune` only. |
| `--bases` | List every free slot's output base, or delete them with `--apply`. `prune` only. |
| `--download-age=<days>` | List repository cache downloads unused for this many days. Default 30, max 36500. `prune` only. |
| `-o, --output text\|json` | Choose the output format. |
| `--workspace <dir>` | Use this workspace directory. |
| `-q, --quiet` | Hide summaries. |
| `-v, --verbose` | Show more logs. |
| `--color auto\|always\|never` | Set color output. |
| `--build-slots <auto\|n\|off>` | Set build slots: `auto`, a count, or `off`. |
| `--build-slots-wait <duration>` | Give up waiting for a build slot after this long. `0` fails at once. |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. |

A flag on the wrong subcommand exits `2`.

## Scopes

None. `dx worktree` takes a subcommand and its arguments. It writes no reports.

## Subcommands

`add <branch>` leases a slot and checks out `<branch>`. It prints where the
slot is. Files matched by `.worktreeinclude` in the main checkout are copied
in, following links in the main checkout; the copy of `user.bazelrc` leaves out
`startup` lines that set `--output_base`, and `add` fails when that file is
larger than 1 MiB. A `user.bazelrc` that is not a regular file is not copied.
When `.worktreeinclude` copies `user.bazelrc`, the slot's copy starts with the
slot's Bazel settings between two `# dx: worktree slot settings` lines, so plain
`bazel` in the slot runs with the same settings as `dx`. They are the server's
idle timeout and heap, the disk cache and its cleanup, and the worker memory
limit. The remote cache from `dx.toml` is not among them; only `dx` commands
use it. Your own lines follow and win. A setting your lines already make is left
out. Each `add`, including one that returns your own slot, writes the settings
again and keeps your lines, and writes a `user.bazelrc` with only them when
there is none. `add` fails when the file has the begin line without the end
line. Without `--create`, it uses the local `<branch>`, then `origin/<branch>`,
then starts `<branch>` from `origin/HEAD`, `origin/main` or `origin/master`.
It refuses a branch checked out by another holder, except in
[bypass mode](#bypass-mode), or outside the pool. It
returns your own slot for `<branch>` as is, apart from the slot settings. It takes over a held slot only
when its holder is gone, the tree is clean, nothing is unpushed and no `dx`
command runs in it and no process other than `git` has it as its working
directory. If `git fetch origin` fails, it uses local refs and warns.
It reuses a free slot whose commits are on a local branch or a remote, and
keeps a free slot with uncommitted, ignored or unbranched work.
Outside bypass mode it never grows the pool past `DX_WORKTREE_MAX_SLOTS` slots: when no
slot is reusable it exits `1` with `pool_full` and says how many slots are held;
release a slot or raise the limit.
A slot that failed to delete counts until it is gone. A slot directory deleted
by hand is unlocked in git and reused.
It deletes the main checkout's `reference-transaction` git hook when its second
line is `# Written by dx worktree add, which rewrites it.`, and warns with
`git_hook_failed` when it cannot.

`release [<path>|<slot-number>]` frees the slot at `<path>`, the slot numbered
`<slot-number>` when the argument is only digits and no such path exists, or the
slot you are in. It stops the slot's Bazel server and detaches the checkout.
The branch stays. Without `--force` it refuses a checkout that dx would keep
(see below), with `dirty_slot`, `unpushed_commits`, `ignored_files`,
`operation_in_progress` or `not_a_checkout`.
Another holder's slot is freed only when it is reclaimable, with `--force` or in bypass mode. It exits `1` with
`slot_busy` while a `dx` command runs in the slot. On an external worktree of
this repository it removes the checkout and keeps the branch.

Commands that run Bazel inside a slot start its server with
`--max_idle_secs=1800` and a `--host_jvm_args=-Xmx<n>g` heap ceiling, so an idle
slot's server exits after 30 minutes (sooner under memory pressure). A
`startup --max_idle_secs` in a bazelrc file replaces the 1800.

dx sizes lanes, heaps and action memory from one budget, in GiB:

- `T`: machine memory, or the cgroup limit if it is lower.
- `R`: `T/8`, at least 2 and at most 8, kept for the system.
- `N`: 6 when the run selects rules_dx's nested Bazel tests, else 0.
- `U = T - R - N`: memory for Bazel servers and actions.
- `LANE`: `DX_BUILD_SLOT_MEMORY`, default 8.
- Lanes `L = floor(U / LANE)`, at least 1 and at most 16. `--build-slots <n>`
  sets `L = n`. CPUs do not limit lanes.
- Heap `<n> = floor(0.6 * (T - R) / L)`, at least 5 and at most 18, where `L`
  is the lane count without `--build-slots` and with `N` = 0. The heap stays
  the same for every command in a slot.
- Workers `W = 0.2 * (T - R) / L`, in whole MiB, with the same `L`.

| Machine | `U` | Lanes | Heap | Workers |
| --- | --- | --- | --- | --- |
| 16 GiB, 8 cores | 14 (8 with `N`) | 1 (1) | `-Xmx8g` | 2867 MiB |
| 30 GiB, 16 cores | 26.25 (20.25) | 3 (2) | `-Xmx5g` | 1792 MiB |
| 64 GiB, 16 cores | 56 (50) | 7 (6) | `-Xmx5g` | 1638 MiB |

When dx cannot read the machine memory the heap is `-Xmx8g` and dx sets no
worker limit.

With the heap, dx passes `--host_jvm_args=-XX:MinHeapFreeRatio=10`,
`--host_jvm_args=-XX:MaxHeapFreeRatio=15` and
`--host_jvm_args=-XX:G1PeriodicGCInterval=30000`.

dx leaves out each of these heap flags that you set yourself: in a `startup`
line of your bazelrc with `--host_jvm_args`, or in `JAVA_TOOL_OPTIONS`,
`_JAVA_OPTIONS` or `JDK_JAVA_OPTIONS`. Your value is used and dx keeps the
others. The two heap free ratios go together: when you set either one, dx
leaves out both.

`build`, `test`, `coverage` and `run` in a slot pass
`--experimental_total_worker_memory_limit_mb=<W>`. dx leaves it out when you
pass the flag after `--`, or when a bazelrc section that applies to the
command sets it to a value other than the preset's 4096. The sections that
apply are `common`, `build`, the command's own section, and the `--config`
sections the command uses. When you set the limit, `W` is your value.

To admit a run, a busy Bazel server holds its heap ceiling (`-Xmx`, or its
`MaxRAMPercentage` share of `T`, 25% by default), plus `W` when it runs in a
slot. An idle server holds the memory it and its child processes, such as
persistent workers, use, counting swap on Linux. The new server holds one
heap plus `W`.

Each held build slot gets `(U - held) / slots held` of memory for actions, at
least 1 GiB, and all CPUs. Here a slot's own server, and each held build slot
without a running server, holds one heap, and busy servers hold no `W`:
workers take their memory from the slot's action share. A slot uses `/dev/shm` as its sandbox base only when
that share is at least 3 GiB, and then takes 2 GiB of it for the sandbox.

The working-directory check reads `/proc` on Linux only. A process of another
user that it cannot read counts as one that may work in the slot when that
user can enter the slot directory through the execute bit of its owner, group
or other class, or when the process's mounts, such as a container's bind
mounts or the layers of its overlay root, show the slot or a directory inside
it. A mount of a parent directory counts only when it is writable, so a
read-only bind such as a service's `ProtectHome` view of `/home` does not hold
the slot. Mounts that a sandboxed service shares with the host as copies of the
host's own mounts are left out, while a container's bind of the same directory
counts. Your own processes in another mount namespace, such as `docker run
--user`, rootless Podman or `bwrap`, count when their working directory or an
open file maps through their mounts to a path in the slot; a mount of a parent
directory alone, such as a Flatpak app's view of your home, does not hold the
slot. Root
processes count only through their mounts. It cannot tell when `hidepid` hides processes. Run from inside a PID
namespace, such as a container or sandbox, it cannot see the host's processes,
so nothing is released or deleted. It leaves out the `dx` process itself. `add`
also leaves out the shells that started it when it picks a free slot, so a slot
you released and still sit in can be leased again; every other check counts
those shells. Any process whose
working directory is in the slot, such as an idle shell or a Bazel server,
keeps the slot held and blocks a release by another holder until it exits or
`--force` is passed.

`list` prints one line per slot, then a totals line:

```text
1	feature-x	session 7f3a agent a91c pid 4121	held	server	-	/home/me/.cache/dx/worktrees/app/1
2	(detached)	-	free	no server	-	/home/me/.cache/dx/worktrees/app/2
1 bazel server(s) running, 2.1 GiB resident
```

The columns are slot, branch, holder, state, server, disk use and path. State
is `held`, `free`, `reclaimable` (the holder is gone) or `external` (outside
the pool). ` busy` is appended while a `dx` command runs in the slot. ` prunable`
is appended to a slot `add` would delete. Every `list` marks free slots idle
for 30 days. `--disk` also marks the surplus slots described below, fills the
disk column and adds the shared disk cache size to the last line.

After `add` switches its slot it deletes free slots, oldest first, while the pool
holds more than `DX_WORKTREE_MAX_SLOTS` slots (default `24`; `0` turns it off),
and one when the disk is low. A surplus slot is deleted only when it is free, no
process or `dx` command runs in it and dx would not keep it.

dx keeps a checkout, in every delete, release and reuse, when it has no
`.git`, a rebase, merge, cherry-pick, revert or bisect is in progress, the tree
has uncommitted changes, a commit is on no remote (a detached `HEAD` included),
or `git status --ignored` shows an ignored file other than `bazel-*` links,
state in `.dx/local/` that dx rebuilds (what `dx clean` removes and its locks; `fuzz/`, `bench/`, `advisory/`, `timings/` and anything else
there is kept), and files `.worktreeinclude` copies from the main checkout that
still match the main checkout's file, apart from the slot settings in
`user.bazelrc`. `add` checks every free slot this way
before it reuses it. `add` checks the oldest few slots and checks
each again under the pool lock before it deletes it.

`path <branch>` prints the path of the checkout that holds `<branch>`. It exits
`1` when none does.

`prune` lists free slots idle for 30 days or left by a failed delete, held
slots to release, removable external worktrees, output bases of removed worktrees, rebuildable caches in free
slots, and repository cache downloads unused for 30 days, or for `--download-age` days. It releases a held
slot when nothing used it for 8 hours after its holder process exited, or for
24 hours while its holder still runs. Unused means no `dx` command ran in it,
its output base and Bazel server were idle, no process works in it or holds or
maps a file in it, the tree is clean and every commit is on a remote. A release
frees the slot, keeps its checkout and deletes its output base. On Linux it
skips processes of the current user that the kernel hides, such as
`ssh-agent` and `systemd --user`. It counts a process that runs as another user
but was started by the current user, such as `sudo`, as one it cannot read, so
while one runs it releases and deletes no slot. When `prune` cannot read any other process
of the current user, including on Windows, it releases no held slots. With `--apply` it
checks each slot again before it releases it. `--bases` also lists the output base of
every free slot.

`prune` also lists the dx source builds that the shim keeps in
`~/.cache/dx/source/<key>` (or `$XDG_CACHE_HOME/dx/source/<key>`), one per main
checkout. When that checkout is gone, it lists the build and its output base.
`--bases` also lists the output base of a build whose checkout still exists. It
skips a build that the shim is running, and keeps an output base that a Bazel
server still uses. Without `--apply` it deletes nothing and exits `1` when it
found something. With `--apply` it deletes the items, keeps the branches, and
exits `0`. Every delete, by `prune`, `release` or `add`, runs under the pool lock: it
checks that no process works in the checkout and that dx would not keep it,
stops its Bazel server, then checks both again before it deletes. It skips the
slot as `in use`, `dirty`, `unpushed`, `ignored files`, `operation in progress`
or `no checkout`. It keeps an external worktree for those reasons, and when it
is locked, unmerged, on a local branch, runs a Bazel server, or its last
commit, reflog, index or a tracked file changed in the last 24 hours, and prints
`kept external worktree <branch> (<reason>): <path>`.

`prune` also lists the Bazel versions in the bazelisk cache that no checkout
names. It reads the `.bazelversion`, or `USE_BAZEL_VERSION` in `.bazeliskrc`,
of the main checkout, every slot and every external worktree of every pool, and
`USE_BAZEL_VERSION`. A missing file or `latest` keeps the newest release in
the cache, and `8.x` the newest 8 release. It lists nothing when one names a
version it cannot resolve, such as `last_green` or `latest-1`. It keeps a
version downloaded in the last 24 hours. The cache is at `$BAZELISK_HOME`, or `bazelisk` in the user cache
directory: `~/.cache` (or `$XDG_CACHE_HOME`) on Linux, `~/Library/Caches` on
macOS and `%LOCALAPPDATA%` on Windows. Bazelisk downloads a deleted version
again when a checkout asks for it. With `--apply` it checks the names again and
skips a version that a checkout names now as `pinned`.

`prune` also lists stale config directories, such as
`bazel-out/k8-fastbuild-ST-<hash>`, in the output base of every slot, held or
free, whose Bazel server is not running. A config directory is stale when no
file or directory in it changed in the last 3 days and no link in the slot,
such as `bazel-bin` or `bazel-testlogs`, points into it. With `--apply` it
checks the server and the age again and skips the directory as `server`,
`recent`, or `busy` while a `dx` command runs in the slot or the delete fails. The next build
in the slot rebuilds a deleted output or fetches it from the cache.

dx remembers where a Bazel server it sees keeps an output base outside Bazel's
output root, for example after `--output_base=/var/tmp/x`, in
`~/.cache/dx/output-roots`. `prune`, `release` and the low-disk cleanup look
for output bases there too, so a released slot drops them and an output base
of a removed checkout is listed. dx forgets a directory once it is gone.

## Output

Text prints these lines:

- `add`: `dx worktree: <branch> is in slot <n> at <path>`, after
  `dx worktree: started <branch> from <base>` for a new branch.
- `release`: `dx worktree: released slot <n> at <path>`, or
  `dx worktree: removed <path>` for an external worktree. A free slot prints
  `dx worktree: slot <n> is already free` and exits `0`.
- `prune`: one line per item, then `dx worktree: <size> to reclaim; run dx worktree prune --apply`.
  With `--apply`: `dx worktree: pruned <size>` or `dx worktree: nothing to prune`.

When the disk is low, `add`, `release` and `hook create` look for output bases
up to two levels inside Bazel's output root and each slot, and behind each
slot's `bazel-*` links. They drop the ones no Bazel server uses: orphaned output bases,
output bases inside a slot last used 30 or more days ago, the stale config
directories `prune` lists, except in the slot that builds, and free slots' output
bases. They also drop old downloads and the Bazel versions `prune` lists, then
print `dx worktree: low disk at <path>: <free> free; removed <what>; <free> free now`.
If the disk stays full, `add` refuses with `disk_full`. Run
`dx worktree prune --apply --bases`.

`--output=json` streams `command_started`, one `slot` event per slot and
`command_finished`. `add` and `list` add a `summary` event after the slots. A fetch failure adds a
`notice` event with code `fetch_failed`.

`slot` fields: `action` (`add`, `release`, `list`, `path`, `prune`,
`prune_base`, `prune_cache`, `prune_downloads`), `path`, `state`, `server`, and
optional `slot`, `branch`, `holder`, `reason`, `base`, `disk_bytes`, `entries`,
`busy` and `prunable`. `state` is `held`, `free`, `reclaimable`, `external`, `removed`,
`kept`, `orphaned`, `release`, `skipped`, `source`, `stale`, `config`, a stale config directory, or `unpinned`, a Bazel version no checkout names. A `prune` event with
`state` `release` is a held slot that `prune` releases; its `disk_bytes` counts
the output bases the release deletes. `summary` fields: `slots`,
`servers`, `servers_rss_bytes`, `server_rss` (one `pid`, `rss_bytes` and
optional `workspace` per running Bazel server), and, when the host reports
them, `memory_total_bytes`, `memory_available_bytes` (Linux only) and
`cache_free_bytes`, the free disk where the slots live. With `--disk`, `list`
adds `disk_bytes` and `disk_cache_bytes`. These fields only report; `add`
never waits or refuses because of them.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | Operational failure: branch checked out elsewhere, a checkout `release` keeps, `slot_busy`, `busy`, `pool_busy`, `pool_full`, `lease_changed`, `no_home`, `disk_full`, `path` finds no checkout, `prune` found work without `--apply`, or a `hook` failure. |
| `2` | Usage error: unknown subcommand or hook, wrong arguments, `invalid_branch`, `not_a_slot`, `not_a_repository`, `bare_repository`, `no_main_checkout`, a flag on the wrong subcommand, an unknown `--create` ref, `--create` of a branch that exists (`branch_exists`), `release` of another holder's slot without `--force`, or any other `dx` command in a slot leased to another session. |
| `77` | `hook bazel` refused the Bazel call. |
| `128` plus signal | Ctrl-C, `SIGTERM` or `SIGHUP` stopped `list --disk`, `prune` or the memory wait of `hook bazel`. |

## Shared disk cache

The main checkout and every slot share one Bazel disk cache at
`<cache>/dx/disk-cache`. `dx build`, `test`, `coverage`, `run` and `deploy` add
`--disk_cache` unless an rc file sets `--disk_cache` or `--nodisk_cache`. Under
`CI=true` and inside Bazel tests no disk cache is added. Turn it off for one run:

```sh
dx build //... -- --disk_cache=
```

dx also adds `--experimental_disk_cache_gc_max_size=40G` and
`--experimental_disk_cache_gc_max_age=14d` unless an rc file or your arguments
set either flag. Change them in `~/.bazelrc`:

```text
common --experimental_disk_cache_gc_max_size=80G
common --experimental_disk_cache_gc_max_age=30d
```

## Hooks

Agent hooks read one JSON object from stdin: the hook input of Claude Code, Codex,
Cursor or Gemini CLI. They ignore `DX_*` variables and print text.

| Hook | Reads | What it does |
| --- | --- | --- |
| `create` | `name`, `cwd` | Leases a slot on branch `worktree-<name>` and prints the path. |
| `remove` | `worktree_path` | Releases that slot. Paths outside the pool are ignored. |
| `stop` | `agent_id` | Marks the slots that agent holds as held by a gone holder and stops their Bazel servers. |
| `bazel` | nothing; the Bazel arguments follow `--` | Exits `77` for `bazel clean` in a slot. Otherwise waits for [memory admission](#memory-admission). `dx` runs it before its own Bazel calls. |
| `guard` | `tool_input.command` | Exits `2` for `git worktree add`, `remove` or `prune`. Exits `2` for `git checkout`, `switch`, `reset`, `rebase`, `fetch`, `pull`, `stash` or `commit`, `bazel`, and `dx build`, `test` or `check` in a slot another agent holds. For the same commands in the main checkout, lets them run and prints `hookSpecificOutput.additionalContext` set to `tip: dx worktree add <branch> gives you an isolated slot`. Read-only git, `gh` and `dx worktree add`, `release` and `list` stay allowed. |

`create`, `remove` and `stop` exit `1` on any failure, including empty or
invalid stdin, except in bypass mode below. `guard` exits `0` on empty or invalid stdin. For Cursor and
Gemini CLI, `guard` prefixes a `dx` command with
`export DX_WORKTREE_SESSION=<id>`. It also exports `DX_WORKTREE_HOLDER=<agent_id>`
when the input has an `agent_id`.

No hook asks for permission or blocks `dx deploy --apply`.

When the input has `permission_mode` set to `bypassPermissions`, no hook blocks.
`guard` exits `0` for every command and prefixes a `dx` command with
`export DX_AGENT_BYPASS=1`, so the `dx` command runs in [bypass mode](#bypass-mode).
`create` adds a slot past the limit and takes over a held branch, with a warning
on stderr. `remove` and `stop` print failures as warnings and exit `0`.

## Bypass mode

With `DX_AGENT_BYPASS=1`:

- `add` takes over a branch another holder has, live or gone (`branch_taken_over`),
  and adds a slot past `DX_WORKTREE_MAX_SLOTS` (`pool_full`), with a warning.
  The taken-over slot keeps its files.
- `release` frees another holder's slot with a `slot_leased` warning.
- Other `dx` commands run in a slot leased to another session.
- `release` still keeps uncommitted or unpushed work; pass `--force` to discard it.

Commit `.claude/settings.json`. The hooks run `dx`, so it must be on `PATH`:

```json
{
  "hooks": {
    "WorktreeCreate": [{"hooks": [{"type": "command", "command": "dx worktree hook create"}]}],
    "WorktreeRemove": [{"hooks": [{"type": "command", "command": "dx worktree hook remove"}]}],
    "SubagentStop": [{"hooks": [{"type": "command", "command": "dx worktree hook stop"}]}],
    "PreToolUse": [{"matcher": "Bash|Edit|Write|NotebookEdit", "hooks": [{"type": "command", "command": "dx worktree hook guard"}]}]
  },
  "permissions": {
    "allow": [
      "Bash(dx check *)",
      "Bash(dx test *)",
      "Bash(dx build *)",
      "Bash(dx status *)",
      "Bash(export DX_WORKTREE_SESSION=*)",
      "Bash(export DX_WORKTREE_HOLDER=*)"
    ]
  }
}
```

Codex and Gemini CLI get only the guard: `.codex/hooks.json` with event
`PreToolUse` and matcher `Bash`, and `.gemini/settings.json` with event
`BeforeTool` and matcher `run_shell_command|write_file|replace`. Codex runs project hooks after
you trust them with `/hooks`. Gemini CLI runs them in a trusted folder.
GitHub Copilot gets `.github/hooks/dx.json` with version 1 and event
`PreToolUse` (the Claude Code spelling, so Copilot sends the Claude payload)
and matcher `Bash`; a hook that exits 2 denies the command.

| Agent | Hooks file | Session |
| --- | --- | --- |
| Claude Code | `.claude/settings.json` | `CLAUDE_CODE_SESSION_ID` |
| Codex | `.codex/hooks.json` | `CODEX_THREAD_ID` |
| Cursor | `.claude/settings.json` | `DX_WORKTREE_SESSION`, set by `hook guard` |
| Gemini CLI | `.gemini/settings.json` | `DX_WORKTREE_SESSION`, set by `hook guard` |
| GitHub Copilot | `.github/hooks/dx.json` | none |

`dx init --apply --agents <list>` writes the file of each named agent when it
is absent and never overwrites one. If a file exists, it prints the missing
hook entries. It also writes the agent commands block in
`AGENTS.md`; see the [fixed file set](init.md#fixed-file-set). `dx status`
reports the `agents` check as `warn` when a hook is missing or `CLAUDE.md` does
not import `AGENTS.md`.

## Memory admission

Before a Bazel call can start a new Bazel server, `dx worktree hook bazel` and
dx commands that take a [build slot](README.md#build-slots) wait until the
machine has room for it. A workspace whose server runs, `bazel shutdown` and a
call without a command go ahead at once.

A new server starts when all of these hold:

- what the running servers hold, plus one heap and `W`, plus 2 GiB, fits in
  `U`;
- free memory (`MemAvailable` in `/proc/meminfo`) is at least one heap plus
  `W` plus 2 GiB;
- fewer Bazel servers are busy than there are lanes.

A busy server runs a command now. An idle server does not count against the
lanes, and holds only the memory it uses. A busy server in a slot also holds
`W`. A server younger than 3
minutes counts at a full heap plus `W` in `MemAvailable`. A server admitted in the last 3
minutes that has not started yet counts as a busy one. The nested Bazel
servers of rules_dx tests count in `N`, not as running servers. When no other server runs, the server
starts at once. Admissions take turns under a lock. The `MemAvailable` check
applies on Linux only.

Before it waits, and again at each check while it waits, admission stops Bazel
servers of other workspaces that have been idle for at least 2 minutes, least recently used first, as a
[build slot](README.md#build-slots) wait does. It waits at most
`--build-slots-wait` (`DX_BUILD_SLOTS_WAIT` for `dx worktree hook bazel`), or
60 seconds when that is unset. A dx command's wait for its build slot counts
against `--build-slots-wait`. Then the server starts anyway, and dx prints:

```text
dx: starting a Bazel server without waiting longer for memory: <a> GiB free, <n>/<max> servers
```

While it waits, dx prints once to stderr:

```text
dx: waiting for memory to start a Bazel server: <a> GiB free, <n>/<max> servers
```

Ctrl-C ends the wait. `--build-slots off` or `DX_BUILD_SLOTS=off` turns
admission off, and `--build-slots <n>` or `DX_BUILD_SLOTS=<n>` caps the servers
at `n`. Admission follows the build-slot default: on in a slot, off elsewhere.
In CI, `DX_BUILD_SLOTS` is ignored. Bazel runs inside a Bazel test or inside a
build slot dx holds skip admission.

## Agent sessions

When `CLAUDECODE`, `CODEX_THREAD_ID`, `CODEX_SANDBOX`, `CURSOR_AGENT`, `GEMINI_CLI`,
`QWEN_CODE`, `AMP_CURRENT_THREAD_ID`, `AUGMENT_AGENT`, `OPENCODE`, `COPILOT_CLI`,
`AI_AGENT`, `AGENT` or `GOOSE_TERMINAL` is set, the default output is `json` for commands that support it,
and Bazel progress stays off stderr. `--output` and `DX_OUTPUT` still win. In CI
these variables are ignored.

## Leases

A slot belongs to one holder: the agent session, the agent and a process. Two
agents in one session are different holders. Any other `dx` command run in a
slot leased to a different session exits `2` and names the holder. Any `dx`
command run in a free slot, including one that waited while its slot was
released, exits `1` and asks for `dx worktree add <branch>`. A gone
holder keeps its slot for 30 minutes after its last activity. A slot from
`hook create` goes to the first agent of the same session that runs
`dx worktree add` or `release` in it. `dx status` in a slot shows the lease.

While a `dx` command runs in a slot, no `add`, `release` or `hook create`
resets or frees it. While `add` switches a slot, other `dx` commands wait, then
exit `2` after two minutes. `worktree`, `version` and `completion` always run.
