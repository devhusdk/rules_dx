# `dx worktree`

Use `dx worktree` to give each AI agent session its own warm checkout, called a slot.
A slot keeps its build state between branches, so a new branch builds quickly.
A cloud session or container already has a checkout of its own, so it needs no slot.
To start one warm, see [Cloud sessions](#cloud-sessions).

Lease a slot for a branch, work in it, then give it back:

```sh
cd "$(dx worktree add feature-x --path-only)"
dx check
git push -u origin feature-x
dx worktree release
```

To lease slots for an agent without typing this, set up the [hooks](#hooks).

Two Bazel terms on this page: the Bazel server is the background process that keeps
build state in memory, and the output base is the directory where Bazel keeps build
outputs. Each slot has its own server and output base.

More examples:

```sh
dx worktree add feature-x --create=origin/main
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

| Flag                             | What it does                                                                                               |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `--create <ref>`                 | Start a new branch from `<ref>`. `add` only.                                                               |
| `--force`                        | `add`: take a slot held by another holder. `release`: give up unpushed work or free another holder's slot. |
| `--path-only`                    | Print only the path on stdout. `add` only.                                                                 |
| `--disk`                         | Measure disk use per slot and mark surplus slots `prunable`. `list` only, slow.                            |
| `--apply`                        | Delete what `prune` lists. `prune` only.                                                                   |
| `--bases`                        | List every free slot's output base that Bazel placed, or delete them with `--apply`. `prune` only.         |
| `--download-age=<days>`          | List repository cache downloads unused for this many days. Default 30, max 36500. `prune` only.            |
| `-o, --output text\|json`        | Choose the output format.                                                                                  |
| `--workspace <dir>`              | Use this workspace directory.                                                                              |
| `-q, --quiet`                    | Hide summaries.                                                                                            |
| `-v, --verbose`                  | Show more logs.                                                                                            |
| `--color auto\|always\|never`    | Set color output.                                                                                          |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable.                                                                 |

A flag on the wrong subcommand exits `2`.

## Scopes

None. `dx worktree` takes a subcommand and its arguments. It writes no reports.

## Subcommands

### `add <branch>`

Leases a slot, checks out `<branch>` in it and prints where the slot is.

`add` picks the branch in this order:

1. With `--create <ref>`, a new branch from `<ref>`.
2. The local `<branch>`.
3. `origin/<branch>`.
4. A new `<branch>` from `origin/HEAD`, `origin/main` or `origin/master`.

If `git fetch origin` fails, it uses local refs and warns.

It picks the slot in this order:

1. Your own slot for `<branch>`. It is returned as is, apart from the
   [slot settings](#files-copied-into-a-slot). While another `add` still sets that slot up, it exits
   `1` with `slot_busy`; run it again.
2. A free slot with no [work to keep](#work-dx-keeps). Here, unpushed commits on a local branch do
   not count, because the branch keeps them. Of several, it takes the one that last had `<branch>`,
   then one with the same `MODULE.bazel.lock`, then the one with the fewest files to change.
3. A `reclaimable` slot: its holder is gone, it has no work to keep and nothing runs in it.
4. A new slot, while the pool holds fewer than `DX_WORKTREE_MAX_SLOTS` slots (default
   `24`, `0` for no limit). At the limit it exits `1` with `pool_full`: release a slot, delete the
   slots that `prune` lists, or raise the limit.

It refuses a branch that is checked out outside the pool. It also refuses a branch in a slot another
holder has, unless that slot is `reclaimable`. To take that slot over with its files as they are,
pass `--force` or use [bypass mode](#bypass-mode). When the directory with the branch is missing, `add` always
refuses: move the directory back, or give up what git still has of it with `dx worktree release --force <path>`.

After it switches the slot, `add` deletes free slots, oldest first, while the pool
is over the limit. It skips a slot with work to keep or with a process, `dx` command or Bazel server in it.

### `release [<path>|<slot-number>]`

Frees the slot at `<path>`, the slot with that number, or the slot you are in. It stops the
slot's Bazel server and detaches the checkout. The branch stays.

- It refuses a slot with [work to keep](#work-dx-keeps). Pass `--force` to give the work up. The files then
  stay, and `add` passes over the slot, until `dx worktree prune --apply` deletes it. This covers only the work
  that is there now: when you commit or change something in the slot afterwards, `prune` keeps all of it until
  you run `release --force` again.
- It refuses another holder's slot, unless the slot is `reclaimable`, you pass `--force` or you
  are in [bypass mode](#bypass-mode).
- It exits `1` with `slot_busy` while a `dx` command runs in the slot.
- For a worktree of this repository outside the pool, it removes the checkout and keeps the
  branch.

An argument of only digits is a slot number, unless a path with that name exists.

### `list`

Prints one line per slot, then a totals line:

```text
1	feature-x	session 7f3a agent a91c pid 4121	held	server	-	/home/me/.cache/dx/worktrees/app/1
2	(detached)	-	free	no server	-	/home/me/.cache/dx/worktrees/app/2
1 bazel server(s) running, 2.1 GiB resident
```

The columns are slot, branch, holder, state, server, disk use and path.

| State         | Meaning                                                                                                                                     |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `held`        | A holder leases it.                                                                                                                         |
| `free`        | `add` can reuse it. With a reason after it, such as `free (dirty)`, it holds work that `release --force` gave up, and `add` passes over it. |
| `reclaimable` | Its holder is gone, so others can take or release it.                                                                                       |
| `external`    | A worktree outside the pool.                                                                                                                |

The reason `record unreadable` means that dx cannot read the file with the slot's [lease](#leases).

The reason `missing` means that the slot's directory is not there. `list` only reads, so it never forgets such a
slot. `add`, `release` and `prune --apply` forget it when git holds no [work](#work-dx-keeps) of it. A slot
removed with `git worktree remove` is not listed.

` busy` follows the state while a `dx` command runs in the slot. ` prunable` follows it
when the slot is free and idle for 30 days, or when `release --force` gave up its work and nothing changed since. `--disk`
also marks the slots over the limit, fills the disk column and adds the size of the shared disk cache to the last line.

### `path <branch>`

Prints the path of the checkout that holds `<branch>`. It exits `1` when none does.

### `prune`

Lists what can be deleted, and exits `1` when it found something. `--apply` deletes it and exits
`0`. Branches are always kept.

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

`prune` never deletes a checkout that a process works in, or one with [work to keep](#work-dx-keeps) unless
`release --force` gave exactly that work up. The line of such a slot says
``with work that `release --force` gave up (<reason>)``, and its JSON event has a `reason`. `prune` checks
each item again right before it deletes it. A kept item prints its reason:
`in use`, `dirty`, `unpushed`, `ignored files`, `operation in progress`, `no checkout` or `missing` for a slot,
`server`, `recent` or `busy` for a config directory, `pinned` or `busy` for a Bazel version, `busy` for a dx source
build that is used again, and `unreadable` for one whose `checkout` file it cannot read. A kept external worktree prints
`kept external worktree <branch> (<reason>): <path>`. While dx cannot read a file of
Bazelisk's download list, it deletes no Bazel version and prints `kept every Bazel version (unreadable): <path>`.
An unused Bazel install that a process dx cannot see may
use prints `kept install base (hidden processes): <path>`. On macOS and Windows that is every unused install: a
container runs there in a virtual machine, where dx cannot see its Bazel server. With the `.dx/bazelrc` preset of
`dx init`, Bazel itself deletes installs unused for 7 days.

dx looks for Bazel installs only in Bazel's default output user root, in one that a `.bazelrc` names with
`--output_user_root`, and in one that a running server uses. It deletes only what Bazel or dx named: 32 hex
digits, or the name of a [halfway deleted install](#low-disk).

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
- `prune` releases no held slot when it cannot read one of your processes. That is always so on
  Windows, and on Linux while a command you started with `sudo` runs.
- `prune` lists no Bazel version while a checkout names one it cannot resolve, such as
  `last_green` or `latest-1`, or has a version file it cannot read. It reads `.bazelversion`,
  `USE_BAZEL_VERSION` in `.bazeliskrc` and the `USE_BAZEL_VERSION` variable.
- `prune` looks for downloads in Bazel's own repository cache and in each `--repository_cache` that the
  `.bazelrc` of a workspace names. It looks for output bases in Bazel's output root and in each
  `--output_base` it has seen a server use.

## Work dx keeps

`add`, `release` and `prune` keep a checkout when one of these is true. Only
`release --force` gives the work up. `release` exits `1` with the code in the table.

| Code                    | The checkout                                                                                                                                                                                          |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dirty_slot`            | has uncommitted changes, here or in a submodule, or a file marked `--assume-unchanged` or `--skip-worktree`, whose changes git hides. `git ls-files -v` marks such a file with a small letter or `S`. |
| `unpushed_commits`      | has a commit on no remote, also with a detached `HEAD`, or a submodule with a stash or a commit on no remote branch.                                                                                  |
| `ignored_files`         | has ignored files that dx cannot restore, here or in a submodule, or files in a submodule directory that is not checked out.                                                                          |
| `operation_in_progress` | is in a rebase, merge, cherry-pick, revert or bisect.                                                                                                                                                 |
| `not_a_checkout`        | has no `.git`. Or its directory is missing, and git still holds staged changes, an operation in progress, a commit on no branch, tag or remote, or work in a submodule.                               |

A submodule commit that only a tag holds counts as unpushed, because git does not record which tags the
remote has. So a submodule whose remote has a tag outside its branches always keeps the slot. A commit
that no branch holds counts as pushed only when the last `git fetch` in the submodule got it from `origin`.

With `ignored_files`, `release` names the files that block it.

These ignored files do not count:

- `bazel-*` links.
- Files that `add` copied into the slot and you did not change. `add` records the digest of each one. A copy
  without that record must match the file in the main checkout.
- Root config files that dx made and you did not change, such as `ruff.toml` and `biome.json`.
- `.cache/dx/`, except your data in `advisory/`, `bench/`, `fuzz/`, `launcher/`, `timings/` and
  `remote_cache.bazelrc`.

A copy counts again when its original in the main checkout is gone.

## When a slot is in use

A process whose working directory is in the slot, such as an idle shell, keeps the slot in use. Then
no other holder can take, release or delete it. Close the process, or pass `--force` to `add` or `release`. `git` processes
do not count, and for `add` the shells that started it do not either.

- On Linux, containers and sandboxes that mount the slot count too.
- When dx cannot read the process list, it treats the holder as alive.
- When `/proc` is mounted with `hidepid`, dx does not see the hidden processes and cannot warn you.
- From inside a container or sandbox, dx cannot see the host's processes, so it releases and
  deletes no slot of another holder.
- From inside a container or sandbox, dx keeps every output base whose Bazel server still runs or was
  killed. To delete the base of a killed server, run `dx worktree prune --apply` on the host.
- From inside a container or sandbox, a workspace that is not mounted there counts as gone. A cleanup
  there empties its output base when no Bazel server runs on it and it was unused for a day.
- From inside a container or sandbox, dx deletes no Bazel install.
- On macOS and Windows, dx cannot see a Bazel server in a container. On Windows it keeps every output base whose
  server it cannot see and that did not shut down cleanly, also after a reboot. On macOS it does so for the output
  bases of removed checkouts, and for each output base that a server in a Linux container used last.
- On Linux, dx cannot see a Bazel server in a virtual machine, such as that of Docker Desktop. Don't share
  Bazel's output root with one.
- A WSL 2 distribution counts as a container: Docker containers that run outside it can mount its files.

## Files copied into a slot

`add` copies `user.bazelrc` from the main checkout, and the files that Git ignores and an optional
`.worktreeinclude` there matches. It follows links, and skips a `user.bazelrc` that is not a regular file.

`user.bazelrc` can hold a key, so `add` writes it only when Git ignores it in the slot. Without that line in
`.gitignore`, the slot gets neither the copy nor the settings below. The copy is
never open to more users than the original; `add` also corrects a copy that is.

`add` also writes the slot's Bazel settings into the slot's `user.bazelrc`, between two
`# dx: worktree slot settings` lines, so plain `bazel` runs with the same settings as `dx`: the server's idle
timeout and heap, the disk cache and its cleanup, and the worker memory limit.
The key of the remote cache is not among them; only `dx` commands use it.

- Your own lines follow and win. A setting you already make is left out.
- Each `add` writes the settings again and keeps your lines.
- `startup` lines that set `--output_base` are not copied.
- `add` fails when your `user.bazelrc` is larger than 1 MiB, or when the copy in the slot has the begin line
  without the end line.

When `add` cannot copy or write these files, it takes the slot off the branch again. It deletes the branch only when
this `add` created it and it has no new commits.

## Leases

A slot belongs to one holder: the agent session, the agent and a process. Two
agents in one session are different holders. Any other `dx` command run in a
slot leased to a different session exits `2` and names the holder. Any `dx`
command run in a free slot, including one that waited while its slot was
released, exits `1` and asks for `dx worktree add <branch>`. A gone
holder keeps its slot for 30 minutes after its last activity. A slot from
`hook create` goes to the first agent of the same session that runs
`dx worktree add` or `release` in it. `dx status --all` in a slot shows the lease.

dx keeps each lease in a file, `<n>.json`. When it cannot read one, for example because the file is cut off,
the slot counts as in use: `add` and `prune` leave it alone, and they and `list` print a `record_unreadable`
warning with the path of the file. `release` exits `1` with that code. Repair the file, or save what you need
from the slot and run `dx worktree release --force <path>`.

While a `dx` command runs in a slot, no `add`, `release` or `hook create`
resets or frees it. While `add` switches a slot, other `dx` commands wait, then
exit `1` after two minutes. `worktree`, `completion`, `explain` and
`dx --version` always run.

## Output

Text prints these lines:

- `add`: `dx worktree: <branch> is in slot <n> at <path>`, after
  `dx worktree: started <branch> from <base>` for a new branch.
- `release`: `dx worktree: released slot <n> at <path>`, or
  `dx worktree: removed <path>` for an external worktree. A free slot prints
  `dx worktree: slot <n> is already free` and exits `0`.
- `prune`: one line per item, then `dx worktree: <size> to reclaim; run dx worktree prune --apply`.
  With `--apply`: `dx worktree: pruned <size>` or `dx worktree: nothing to prune`.

`--output=json` streams `command_started`, one `slot` event per slot and
`command_finished`. `add` and `list` add a `summary` event after the slots. Warnings are `notice`
events, such as `fetch_failed` when `git fetch` failed, `record_unreadable` for a [lease](#leases) that dx cannot
read and `bazel_unused` for the daily cleanup.

`slot` fields:

- `action`: `add`, `release`, `list`, `path`, `prune`, `prune_base`, `prune_cache` or `prune_downloads`.
- `path`, `state` and `server`.
- Optional: `slot`, `branch`, `holder`, `reason`, `base`, `disk_bytes`, `entries`, `busy` and `prunable`.

`state` is one of the `list` states, or for a deleted or listed item:

| State                        | Meaning                                                                             |
| ---------------------------- | ----------------------------------------------------------------------------------- |
| `removed`, `kept`, `skipped` | What happened to the item.                                                          |
| `release`                    | A held slot that `prune` releases. `disk_bytes` counts the output bases it deletes. |
| `orphaned`, `stale`          | Left over from a removed or old checkout.                                           |
| `source`                     | A dx source build.                                                                  |
| `config`                     | A stale config directory.                                                           |
| `unpinned`                   | A Bazel version no checkout names.                                                  |

`summary` fields:

- `slots`, `servers`, `servers_rss_bytes` and `server_rss`, with one `pid`, `rss_bytes` and optional
  `workspace` per running Bazel server.
- When the host reports them: `memory_total_bytes`, `memory_available_bytes` (Linux only) and
  `cache_free_bytes`, the free disk where the slots live.
- With `list --disk`: `disk_bytes` and `disk_cache_bytes`.

## Exit codes

| Code              | Meaning                                                                                                                                                                                                                                                                                                                                                                                    |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `0`               | Success.                                                                                                                                                                                                                                                                                                                                                                                   |
| `1`               | Operational failure: branch checked out elsewhere, a checkout `release` keeps, `slot_busy`, `busy`, `pool_busy`, `pool_full`, `lease_changed`, `record_unreadable`, `no_home`, `disk_full`, `path` finds no checkout, `prune` found work without `--apply`, or a `hook` failure.                                                                                                           |
| `2`               | Usage error: unknown subcommand or hook, wrong arguments, `invalid_branch`, `not_a_slot`, `not_a_repository`, `bare_repository`, `no_main_checkout`, a flag on the wrong subcommand, an unknown `--create` ref, `--create` of a branch that exists (`branch_exists`), `release` of another holder's slot without `--force`, or any other `dx` command in a slot leased to another session. |
| `36`              | dx could not create its temporary or profile directory.                                                                                                                                                                                                                                                                                                                                    |
| `77`              | `hook bazel` refused the Bazel call.                                                                                                                                                                                                                                                                                                                                                       |
| `128` plus signal | Ctrl-C, `SIGTERM` or `SIGHUP` stopped `add`, `release`, `list --disk`, `prune` or `hook create`.                                                                                                                                                                                                                                                                                           |

## Cloud sessions

Build once in your environment's setup script, so new sessions start with a warm cache. For Claude
Code on the web, install Bazelisk and `dx`, then add:

```sh
cd /home/user/<repo>
timeout 270 dx build //app/... || true
```

- The script starts in `/home/user`, not in your repository.
- It does not see the environment's variables. Set what the build needs in the script.
- Claude Code saves the result only if the script ends within about five minutes. `timeout` stops the
  build before that, and `|| true` keeps the script passing. A later build keeps what was finished.
- Build the parts you work on. A large repository's `//...` can fill the session's disk.
- The saved result lasts about two days. Then the script runs again.

## Hooks

With hooks, your agent leases and releases slots by itself. Write the hook files:

```sh
dx init --apply --agents claude,codex
```

Then commit them. The hooks run `dx`, so it must be on `PATH`. When a file exists, `dx init` adds the
missing entries and keeps yours. See [Agent files](init.md#agent-files) for what else it writes.
`dx status` reports the `agents` check as `warn` when a hook is missing or `CLAUDE.md` does not
import `AGENTS.md`.

| Agent          | Hooks file              | Session                                    |
| -------------- | ----------------------- | ------------------------------------------ |
| Claude Code    | `.claude/settings.json` | `CLAUDE_CODE_SESSION_ID`                   |
| Codex          | `.codex/hooks.json`     | `CODEX_THREAD_ID`                          |
| Cursor         | `.claude/settings.json` | `DX_WORKTREE_SESSION`, set by `hook guard` |
| Gemini CLI     | `.gemini/settings.json` | `DX_WORKTREE_SESSION`, set by `hook guard` |
| GitHub Copilot | `.github/hooks/dx.json` | none                                       |

Claude Code gets all four hooks in `.claude/settings.json`:

```json
{
  "hooks": {
    "WorktreeCreate": [
      { "hooks": [{ "type": "command", "command": "dx worktree hook create" }] }
    ],
    "WorktreeRemove": [
      { "hooks": [{ "type": "command", "command": "dx worktree hook remove" }] }
    ],
    "SubagentStop": [
      { "hooks": [{ "type": "command", "command": "dx worktree hook stop" }] }
    ],
    "PreToolUse": [
      {
        "matcher": "Bash|Edit|Write|NotebookEdit",
        "hooks": [{ "type": "command", "command": "dx worktree hook guard" }]
      }
    ]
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

The other agents get only the guard:

- Codex: event `PreToolUse`, matcher `Bash`. Codex runs project hooks after you trust them with `/hooks`.
- Gemini CLI: event `BeforeTool`, matcher `run_shell_command|write_file|replace`. It runs hooks in a
  trusted folder.
- GitHub Copilot: version 1, event `PreToolUse` with that exact spelling, matcher `Bash`.

### What each hook does

A hook reads one JSON object from stdin: the hook input of the agent. Hooks ignore `DX_*`
variables and print text. No hook asks for permission or blocks `dx deploy --apply`.

| Hook     | Reads                                    | What it does                                                                             |
| -------- | ---------------------------------------- | ---------------------------------------------------------------------------------------- |
| `create` | `name`, `cwd`                            | Leases a slot on branch `worktree-<name>` and prints the path.                           |
| `remove` | `worktree_path`                          | Releases that slot. Paths outside the pool are ignored.                                  |
| `stop`   | `agent_id`                               | Marks the slots that agent holds as held by a gone holder and stops their Bazel servers. |
| `guard`  | `tool_input.command`                     | Blocks commands that would disturb another agent, as listed below.                       |
| `bazel`  | nothing; the Bazel arguments follow `--` | Exits `77` for `bazel clean` in a slot. `dx` runs it before its own Bazel calls.         |

`create`, `remove` and `stop` exit `1` on any failure, including empty or invalid stdin. They print
the error code, what went wrong and a `next:` line.
`guard` exits `0` on empty or invalid stdin.

`guard` exits `2`, which blocks the command, for:

- `git worktree add`, `remove` or `prune`;
- in a slot another agent holds: `git checkout`, `switch`, `reset`, `rebase`, `fetch`, `pull`, `stash` or
  `commit`, `bazel`, and `dx build`, `test` or `check`.

In the main checkout it lets that second group run and prints
`hookSpecificOutput.additionalContext` set to `tip: dx worktree add <branch> gives you an isolated slot`.
In a Claude Code cloud session (`CLAUDE_CODE_REMOTE=true`) the checkout is yours alone, so `guard` prints no tip,
and `add` leases the slot but warns `cloud_slot`.

Read-only git, `gh` and `dx worktree add`, `release` and `list` stay allowed.

For Cursor and Gemini CLI, `guard` prefixes a `dx` command with `export DX_WORKTREE_SESSION=<id>`.
It also exports `DX_WORKTREE_HOLDER=<agent_id>` when the input has an `agent_id`.

## Bypass mode

`DX_AGENT_BYPASS=1` turns these refusals into warnings:

- `add` takes over a branch another holder has, live or gone (`branch_taken_over`). The slot keeps its files.
- `add` makes a slot past `DX_WORKTREE_MAX_SLOTS` (`pool_full`).
- `release` frees another holder's slot (`slot_leased`).
- Other `dx` commands run in a slot leased to another session.

`release` still keeps uncommitted or unpushed work; pass `--force` to give it up.

Hooks do the same when their input has `permission_mode` set to `bypassPermissions`: `guard`
exits `0` for every command and prefixes a `dx` command with `export DX_AGENT_BYPASS=1`, and
`remove` and `stop` print failures as warnings and exit `0`.

## Agent sessions

When `CLAUDECODE`, `CODEX_THREAD_ID`, `CODEX_SANDBOX`, `CURSOR_AGENT`, `GEMINI_CLI`,
`QWEN_CODE`, `AMP_CURRENT_THREAD_ID`, `AUGMENT_AGENT`, `OPENCODE`, `COPILOT_CLI`,
`AI_AGENT`, `AGENT` or `GOOSE_TERMINAL` is set, the default output is `json` for commands that support it,
and Bazel progress stays off stderr. `--output` and `DX_OUTPUT` still win. In CI
these variables are ignored.

## Memory

dx starts a slot's Bazel server with an idle limit of 3 hours, a heap limit and a worker memory limit,
so several slots fit on one machine. It works them out from:

- `T`: machine memory, or the cgroup limit if it is lower.
- `R`: `T/8`, at least 2 and at most 8, kept for the system.
- `U = T - R`: memory for Bazel servers and actions.
- `LANE`: `DX_BUILD_SLOT_MEMORY`, default 8. Raise it to plan for fewer, larger builds.
- Lanes `L = floor(U / LANE)`, at least 1 and at most 16: how many builds to plan for.
- Heap `floor(0.6 * U / L)`, at least 8 and at most 18.
- Workers `W = 0.2 * U / L`, in whole MiB.

All values except `W` are in GiB.

| Machine           | `U`   | Lanes | Heap     | Workers  |
| ----------------- | ----- | ----- | -------- | -------- |
| 16 GiB, 8 cores   | 14    | 1     | `-Xmx8g` | 2867 MiB |
| 30 GiB, 16 cores  | 26.25 | 3     | `-Xmx8g` | 1792 MiB |
| 64 GiB, 16 cores  | 56    | 7     | `-Xmx8g` | 1638 MiB |
| 128 GiB, 32 cores | 120   | 15    | `-Xmx8g` | 1638 MiB |

When dx cannot read the machine memory, the heap is `-Xmx8g` and there is no worker limit.

To set a value yourself:

| Setting                                                 | How dx sets it                                                                                                       | Your value wins when it is in                                                                                          |
| ------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Idle limit                                              | `--max_idle_secs=10800`                                                                                              | a `startup` line of a bazelrc file.                                                                                    |
| Heap                                                    | `--host_jvm_args=-Xmx<n>g`                                                                                           | a `startup --host_jvm_args` line, `JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS` or `JDK_JAVA_OPTIONS`.                          |
| Heap shrinking                                          | `-XX:MinHeapFreeRatio=10`, `-XX:MaxHeapFreeRatio=15` and `-XX:G1PeriodicGCInterval=30000`, each in `--host_jvm_args` | the same places. When you set one of the two ratios, dx leaves out both.                                               |
| Worker limit, for `build`, `test`, `coverage` and `run` | `--experimental_total_worker_memory_limit_mb=<W>`                                                                    | the arguments after `--`, or a bazelrc section that applies to the command, with a value other than the preset's 4096. |

## Low disk

The disk is low when less than 10 percent and less than 20 GiB is free, or less than 1 GiB. Then `add`,
`release` and `hook create` delete, where no Bazel server uses them:

- output bases of free slots;
- output bases of removed checkouts, last used 24 or more hours ago;
- output bases of leased slots that nothing used for 8 hours, the longest unused first, until the disk is
  no longer low. The lease, the checkout and its files stay. The next build in the slot starts from
  an empty output base;
- output bases kept inside a slot and last used 30 or more days ago;
- the config directories, downloads, Bazel versions and Bazel installs `prune` lists.

They print `dx worktree: low disk at <path>: <free> free; removed <what>; <free> free now`.
When less than 1 GiB is still free, `add` exits `1` with `disk_full`. Run
`dx worktree prune --apply --bases`.

Each output base is emptied under Bazel's own lock on it, also by `release` and `prune`. A Bazel
command that starts meanwhile waits and then builds from an empty output base. The directory and
its `lock` file stay. dx never empties an output base that is a link or that `--output_base` puts outside
its workspace and slot: the [reasons](#prune) `link` and `custom path`. On Linux and macOS, an output base that
another process uses stays as it is. On Linux that includes a container that mounts it at another path, and
the same holds for a Bazel install.

dx renames a Bazel install to `<name>.<time>-<process ID>.moved` and checks again that nothing uses it. Then it
changes the ending to `.deleted` and deletes it, so a cleanup that stops halfway leaves no broken install. The next
cleanup checks and deletes what is left.

At most once a day, whatever the free space, the same commands also delete Bazel installs and
versions unused for 7 days, downloads unused for 30 days, output bases of free slots, and output
bases unused for 7 days whose workspace is gone. They print what they removed. Only one such cleanup runs at a time.

They delete a Bazel install already after a day without use when its output user root has a more
recently used install of the same version. A build in any output base dx knows counts as use of the
install it ran with.

The daily cleanup counts the time since the last one as at most one day, so a clock that jumps ahead does not
make everything look unused. When the clock is still wrong a day later, the next cleanup does count the jump.

While dx cannot tell which Bazel version a checkout, `USE_BAZEL_VERSION` or another repository's pool needs, the
daily cleanup keeps the versions and installs unused for 7 days and prints what it could not read or resolve. It
also keeps and prints an install whose `build-label.txt` it cannot read. When such an install, or one
without a label, was used in the last 7 days, it may belong to any Bazel version, so the daily cleanup keeps them all.

When dx cannot read one of your processes, both cleanups do less: low disk deletes no output base
of a leased slot, and the daily cleanup deletes no output base at all. That is always so on Windows and
inside a container, and on Linux while a command you started with `sudo` runs. Both cleanups and
`prune` then also keep every Bazel install.

## Remote cache

`dx build`, `test`, `coverage` and `run` in a slot read the remote cache but do not
upload to it. The slots share the local disk cache, so uploads add little. The main
checkout and `CI=true` runs are unchanged. To upload from a slot, set
`DX_REMOTE_CACHE_READ_ONLY=0` for the run.

## Shared disk cache

The main checkout and every slot share one Bazel disk cache at
`<cache>/dx/disk-cache`. `dx build`, `test`, `coverage`, `run` and `deploy` add
`--disk_cache` unless an rc file sets `--disk_cache` or `--nodisk_cache`, or a
`--config` you enable does (`--config=ci` turns the disk cache off). Under
`CI=true` and inside Bazel tests no disk cache is added. Turn it off for one run:

```sh
dx build //... -- --disk_cache=
```

dx also adds `--disk_cache_gc_max_size=40G` and
`--disk_cache_gc_max_age=14d` unless an rc file or your arguments
set either flag. Change them in `~/.bazelrc`:

```text
common --disk_cache_gc_max_size=80G
common --disk_cache_gc_max_age=30d
```
