# Principles

These rules hold for every language, for dx, and for tests, CI and docs. They decide between designs that both work.

## Green main

- Main is green on all six platforms: Linux, macOS and Windows, each on x86_64 and arm64.
- Green means builds, tests and lint. Any red check except coverage is fixed before other work.
- No job is stopped by its time limit, and limits aren't raised to get green.

## Speed

- A CI check job takes under 3 minutes with a warm cache and under 20 with an empty one. No job uses more than half of its time limit.
- A local check or test with nothing changed takes seconds.
- Speed never comes from a check that is dropped, skipped or moved to a nightly run.
- A claim about speed, memory, disk or downloads comes with a measurement.
- Skymeld stays off: a 16,136-target no-op on Windows takes 27 s either way.

## Everything runs once

- An action runs once, and its result is reused. A change reruns only what depends on it.
- No two configurations of an action give the same result. A transition changes only options that something reads.
- No two CI jobs do the same work.

## Bazel decides what to rerun

- dx never predicts what a change affects, or decides that a result is still valid. It may be lazy, and it may narrow the work to what the user names.
- A step that dx itself skips keys on everything the step reads, and a test proves it.

## Correct results

- Two clean builds of one commit give the same action keys and outputs, also from different directories. CI compares them.
- An action declares everything it reads, and a changed input always reruns it.

## Coverage

- Coverage is its own check, red until it reaches the minimum. It doesn't count for a green main.
- The minimum is 100% of lines. It is not lowered, and no source is left out to reach it.
- A report names the source file the user wrote, for every language on every host.
- Coverage markers are judged the same on every host, also in code for another platform.

## The host

- A build needs only Bazel from the machine. A host dependency that can't be avoided is documented with its reason, and a check catches new ones.
- The home directory, locale, time zone, user name and host paths reach no action key and no output.
- A target platform gives the same output from every host, where the tools allow it. Exceptions are listed.
- Actions can run remotely.

## Windows

- Everything works with symlinks off and with symlinks on. Off is the default, and needs no Developer Mode and no admin rights.

## The first run

- `dx init --apply`, `dx check` and `dx test` are green for every language on every host, in an empty repository or an existing one.
- CI tests this from a released version, and in real repositories we didn't write. The docs show exactly the steps that CI tests.
- A failure in the first run says what is wrong and what to do next.

## Memory

- Memory use is measured and has a limit. The default settings work on a machine with 16 GB.
- An action that needs a lot of memory declares it.
- An idle server gives its memory back. Garbage collection takes under 5% of a job.
- Analysis stays small: few configurations, few targets and little kept memory.

## Disk

- Each result is stored once. No rule writes a file that nothing reads, or copies a file that exists.
- Every cache stays under its size without help, also while other Bazel servers run.
- The output base of a deleted worktree is removed automatically.

## Downloads

- A build downloads only what it uses, once. Nothing comes for a language or platform it doesn't need.
- A project that uses nothing from rules_dx downloads no more than an empty project, apart from rules_dx itself.
- Each language has a download limit for its first build, and a test fails above it.
- A second build after `bazel shutdown` downloads nothing.

## Problems in other projects

- A patch removes the cause. It doesn't match on error text or special-case a version.
- A patch is general, has a regression test, and helps people who don't use rules_dx.
- We don't copy or rewrite an upstream rule to change a part of it. We patch that part, or add the missing hook upstream.
- The pull request that adds a patch deletes the workaround it replaces.
- dx doesn't read from error text what Bazel can report as data.

## Free to change

- A better design is never turned down because it breaks the current one.
- A rename changes every use at once.
- An old config, lock, cache or state file gives a clear error or is made again.
- Reading files of other tools, in the versions people really use, is not compatibility code. That stays, and so does `dx upgrade`.

## Solve a problem once

- Look for an existing helper before you write one. When a second place needs it, share it.
- Fix the cause of a bug in one shared place, for every place that has it.
- An abstraction makes the correct way the easy one, and removes more than it adds. Its users don't need to know about Windows paths, symlinks, runfiles, path mapping, exec and target platforms, or the host environment.
- Code that looks alike but changes for different reasons stays separate.
- A new language or tool is mostly data. It gets new code only for what is really different.
- Every file format, version order and protocol has one reader and one writer.

## One correct way

- Each task has one command, flag, attribute or macro. When two overlap, the better one stays.
- Each setting has one place. A second is only for another scope, and the docs say which one wins.
- The default is the correct choice. An option exists only when people need different results.
- Wrong input fails early, with a message that names the right way. It is never quietly corrected.
- Maintainers have one helper per task too, and the docs show one way.

## An API for its users

- Start from what the user wants to write and knows from their language.
- "The rule set does it like this" is no reason for a name, an extra target or a manual step. A real limit of the language, the platform or Bazel is.
- Ask only for what can't be worked out from the sources, project files, lock file or toolchain.
- One target stands for one thing the user has in mind. Helper targets stay hidden.
- Attributes take plain values and have good defaults.
- Normal work, error messages included, needs no knowledge of the rule set below. When the rule set is in the way, patch it.

## The same everywhere

- Things that do the same job look and work the same in every language, command and directory, from names and defaults to errors, tests and docs.
- A difference needs a real reason: the language, the platform or a limit of a tool.
- Move to the best version, not the most common one, and change all uses together.
- Generate the shared part or define it once, so that it can't drift apart again.
- Conventions that users know from their language win over our own consistency.
