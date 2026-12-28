# Documentation

Find the page for what you want to do with `dx`.

## New here

Read these in order:

1. [Quickstart](https://github.com/devhusdk/rules_dx#quickstart): add `rules_dx` to an empty
   directory and run `dx init --apply`.
2. [Tutorial](tutorial.md): write two small Python packages and get
   `dx test` to pass.
3. [Bazel for dx users](bazel-for-dx-users.md): the Bazel words and messages
   you will meet, and what to do about each.
4. [Command reference](cli/commands/README.md): every `dx` command and flag.

## By task

- Start a project: [Tutorial](tutorial.md), [`dx init`](cli/commands/init.md).
- Move a Cargo, npm, uv or other existing project to dx: [Adopting rules_dx without Bazel experience](adopting-without-bazel.md).
- Adopt an existing Bazel repo: [Adopting rules_dx in an existing Bazel repo](adopting-existing-bazel.md).
- Build, test and run: [Build](cli/commands/build.md), [Test](cli/commands/test.md), [Coverage](cli/commands/coverage.md), [Run](cli/commands/run.md).
- Run and test shell scripts: [Shell scripts](shell.md).
- Format, lint and typecheck: [Quality](cli/commands/quality.md), [Quality tools](cli/commands/quality-tools.md).
- Add or remove a dependency: [Add](cli/commands/add.md), [Remove](cli/commands/remove.md), [Generate](cli/commands/generate.md), [Sync](cli/commands/sync.md).
- Update dependencies: [Update](cli/commands/update.md).
- Check for security problems and licenses: [Security and license](cli/commands/audit.md).
- Set up CI: [GitHub CI](github-ci.md).
- Publish a package: [Deploy](cli/commands/deploy.md).
- Upgrade dx: [Upgrade](cli/commands/upgrade.md).
- Use with an AI agent: [Init](cli/commands/init.md), [Agent sessions](cli/commands/worktree.md#agent-sessions).

## All pages

- [Tutorial](tutorial.md)
- [Bazel for dx users](bazel-for-dx-users.md)
- [Adopting rules_dx in an existing Bazel repo](adopting-existing-bazel.md)
- [Adopting rules_dx without Bazel experience](adopting-without-bazel.md)
- [Use a remote cache](remote-cache.md)
- [Use your own C/C++ toolchain](own-cc-toolchain.md)
- [Use JetBrains IDEs and other editors](editors.md)
- [Corporate proxy and custom CA](proxy-and-ca.md)
- [GitHub CI](github-ci.md)
- [Support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html)
- [Supported surface](https://devhusdk.github.io/rules_dx/docs/supported-surface.html)
- [Quality configs](https://devhusdk.github.io/rules_dx/docs/quality-configs.html)
- [Shell scripts](shell.md)
- [Block lint suppressions](ast-grep.md)
- [Bazel preset](https://devhusdk.github.io/rules_dx/docs/bazel-preset.html)
- [Command reference](cli/commands/README.md)
- [Command flags](https://devhusdk.github.io/rules_dx/docs/command-flags.html)
- [Error codes](https://devhusdk.github.io/rules_dx/docs/error-codes.html)
- [Scope defaults](cli/commands/scope-defaults.md)
- [Build](cli/commands/build.md)
- [Test](cli/commands/test.md)
- [Coverage](cli/commands/coverage.md)
- [Run](cli/commands/run.md)
- [Deploy](cli/commands/deploy.md)
- [Bench](cli/commands/bench.md)
- [Quality](cli/commands/quality.md)
- [Quality tools](cli/commands/quality-tools.md)
- [Check](cli/commands/check.md)
- [Clean](cli/commands/clean.md)
- [Lock](cli/commands/lock.md)
- [Fetch](cli/commands/fetch.md)
- [Generate](cli/commands/generate.md)
- [Docs](cli/commands/docs.md)
- [Sync](cli/commands/sync.md)
- [Security and license](cli/commands/audit.md)
- [Add a dependency](cli/commands/add.md)
- [Remove a dependency](cli/commands/remove.md)
- [Update dependencies](cli/commands/update.md)
- [Dependency sets](cli/commands/dependency-sets.md)
- [Config reference](cli/commands/config.md)
- [Fuzz](cli/commands/fuzz.md)
- [Init](cli/commands/init.md)
- [Status](cli/commands/status.md)
- [Completion](cli/commands/completion.md)
- [Explain](cli/commands/explain.md)
- [Upgrade](cli/commands/upgrade.md)
- [Offline bundle](cli/commands/offline-bundle.md)
- [Watch](cli/commands/watch.md)
- [Worktree](cli/commands/worktree.md)
- [Windows](cli/commands/windows.md)
- [Platforms](https://github.com/devhusdk/rules_dx/blob/main/platforms/README.md)
- [Examples](https://github.com/devhusdk/rules_dx/blob/main/examples/README.md)
- [Docs site](https://devhusdk.github.io/rules_dx/)

## Languages

Per-language guides in the repository:

- [Android](https://github.com/devhusdk/rules_dx/blob/main/android/README.md)
- [AppImage](https://github.com/devhusdk/rules_dx/blob/main/appimage/README.md)
- [Apple](https://github.com/devhusdk/rules_dx/blob/main/apple/README.md)
- [C#](https://github.com/devhusdk/rules_dx/blob/main/csharp/README.md)
- [C/C++](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md)
- [CUDA](https://github.com/devhusdk/rules_dx/blob/main/cuda/README.md)
- [D](https://github.com/devhusdk/rules_dx/blob/main/d/README.md)
- [Dart](https://github.com/devhusdk/rules_dx/blob/main/dart/README.md)
- [Elixir](https://github.com/devhusdk/rules_dx/blob/main/elixir/README.md)
- [Erlang](https://github.com/devhusdk/rules_dx/blob/main/erlang/README.md)
- [Flutter](https://github.com/devhusdk/rules_dx/blob/main/flutter/README.md)
- [Fortran](https://github.com/devhusdk/rules_dx/blob/main/fortran/README.md)
- [F#](https://github.com/devhusdk/rules_dx/blob/main/fsharp/README.md)
- [Go](https://github.com/devhusdk/rules_dx/blob/main/go/README.md)
- [Haskell](https://github.com/devhusdk/rules_dx/blob/main/haskell/README.md)
- [Helm](https://github.com/devhusdk/rules_dx/blob/main/helm/README.md)
- [Java](https://github.com/devhusdk/rules_dx/blob/main/java/README.md)
- [JavaScript](https://github.com/devhusdk/rules_dx/blob/main/javascript/README.md)
- [Julia](https://github.com/devhusdk/rules_dx/blob/main/julia/README.md)
- [Kotlin](https://github.com/devhusdk/rules_dx/blob/main/kotlin/README.md)
- [Kubernetes](https://github.com/devhusdk/rules_dx/blob/main/kubernetes/README.md)
- [Lua](https://github.com/devhusdk/rules_dx/blob/main/lua/README.md)
- [MSIX](https://github.com/devhusdk/rules_dx/blob/main/msix/README.md)
- [OCaml](https://github.com/devhusdk/rules_dx/blob/main/ocaml/README.md)
- [Perl](https://github.com/devhusdk/rules_dx/blob/main/perl/README.md)
- [PHP](https://github.com/devhusdk/rules_dx/blob/main/php/README.md)
- [PowerShell](https://github.com/devhusdk/rules_dx/blob/main/powershell/README.md)
- [Protocol Buffers](https://github.com/devhusdk/rules_dx/blob/main/protobuf/README.md)
- [Python](https://github.com/devhusdk/rules_dx/blob/main/python/README.md)
- [Qt](https://github.com/devhusdk/rules_dx/blob/main/qt/README.md)
- [Ruby](https://github.com/devhusdk/rules_dx/blob/main/ruby/README.md)
- [Rust](https://github.com/devhusdk/rules_dx/blob/main/rust/README.md)
- [Scala](https://github.com/devhusdk/rules_dx/blob/main/scala/README.md)
- [Swift](https://github.com/devhusdk/rules_dx/blob/main/swift/README.md)
- [Terraform](https://github.com/devhusdk/rules_dx/blob/main/terraform/README.md)
- [TypeScript](https://github.com/devhusdk/rules_dx/blob/main/typescript/README.md)
- [Zig](https://github.com/devhusdk/rules_dx/blob/main/zig/README.md)
