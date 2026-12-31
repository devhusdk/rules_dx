# Documentation

Find the page for what you want to do with `dx`.

## New here

Read these in order:

1. [Quickstart](https://github.com/devhusdk/rules_dx#quickstart): install `dx` and run `dx init --apply`.
2. [Tutorial](tutorial.md): write two small Python packages and get `dx test` to pass.
3. [Bazel for dx users](bazel-for-dx-users.md): the Bazel words and messages you will meet.
4. [Command reference](cli/commands/README.md): every `dx` command and flag.

## By task

- Start a project: [`dx init`](cli/commands/init.md), [Set up Windows](cli/commands/windows.md).
- Move an existing project to dx: [without Bazel](adopting-without-bazel.md) (Cargo, npm, uv and so on) or [with Bazel](adopting-existing-bazel.md).
- Build, test and run: [build](cli/commands/build.md), [test](cli/commands/test.md), [coverage](cli/commands/coverage.md), [run](cli/commands/run.md), [shell scripts](shell.md), [platforms](https://github.com/devhusdk/rules_dx/blob/main/platforms/README.md).
- Format, lint and typecheck: [check](cli/commands/check.md), [quality](cli/commands/quality.md), [quality tools](cli/commands/quality-tools.md), [lint suppressions](ast-grep.md), [relax warnings and checks](relaxing-checks.md).
- Manage dependencies: [add](cli/commands/add.md), [remove](cli/commands/remove.md), [update](cli/commands/update.md), [generate](cli/commands/generate.md), [sync](cli/commands/sync.md).
- Check security and licenses: [security and license](cli/commands/audit.md).
- Set up CI and share a cache: [GitHub CI](github-ci.md), [remote cache](remote-cache.md).
- Publish a package: [deploy](cli/commands/deploy.md).
- Set up your machine: [editors](editors.md), [proxy and custom CA](proxy-and-ca.md), [your own C/C++ toolchain](own-cc-toolchain.md).
- Upgrade dx: [upgrade](cli/commands/upgrade.md).
- Work with AI agents: [init](cli/commands/init.md), [agent sessions](cli/commands/worktree.md#agent-sessions).

## Reference

- [Settings](https://devhusdk.github.io/rules_dx/docs/settings.html), [command flags](https://devhusdk.github.io/rules_dx/docs/command-flags.html) and [error codes](https://devhusdk.github.io/rules_dx/docs/error-codes.html)
- [Support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html), [supported surface](https://devhusdk.github.io/rules_dx/docs/supported-surface.html), [quality configs](https://devhusdk.github.io/rules_dx/docs/quality-configs.html) and [Bazel preset](https://devhusdk.github.io/rules_dx/docs/bazel-preset.html)
- [Examples](https://github.com/devhusdk/rules_dx/blob/main/examples/README.md)
- [Docs site](https://devhusdk.github.io/rules_dx/)

Each language has its own guide in a `README.md` in its
[folder](https://github.com/devhusdk/rules_dx), such as
[Rust](https://github.com/devhusdk/rules_dx/blob/main/rust/README.md) or
[Python](https://github.com/devhusdk/rules_dx/blob/main/python/README.md).
