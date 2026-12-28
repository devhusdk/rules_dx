# Use JetBrains IDEs and other editors

This page helps you point your editor at the interpreters, SDKs and tools `dx`
manages.

## Steps

1. Run `dx sync`. It writes editor files under `.cache/dx/ide/` and links ruff,
   biome, shellcheck and clangd into `.cache/dx/bin`.

2. For VS Code, `dx init --apply` writes `.vscode/settings.json` and
   `.vscode/extensions.json`. It never changes existing files: to refresh them,
   move yours away, run it again and copy your settings back.

3. Open the repo. Exclude `bazel-*` and `.cache/dx/ide/` from indexing (the VS
   Code settings already do for search and file watching).

## Example: IntelliJ IDEA, GoLand, PyCharm

1. Run `dx sync`.
2. Install the JetBrains Bazel plugin and import the repo.
3. Set the Project SDK to `.cache/dx/ide/jdk/home`.
4. Set the Python interpreter to `.cache/dx/ide/python/python`.

## CLion

Use Bazel for CLion. Or open `.cache/dx/ide/cc/compile_commands.json` as a
compilation database.

## Other editors

- clangd: run it with `--compile-commands-dir=.cache/dx/ide/cc`.
- pyright: set the interpreter to `.cache/dx/ide/python/python` and add
  `.cache/dx/ide/python/site-packages` to `extraPaths`.
- Go: set `GOPACKAGESDRIVER` to the absolute path of
  `.cache/dx/ide/go/gopackagesdriver` (`gopackagesdriver.cmd` on Windows). In
  VS Code, set it in `go.toolsEnvVars`.

## Paths

| Path                                                                    | Used for                                                                                                                                                                        |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `.cache/dx/ide/python/python`                                           | Python interpreter                                                                                                                                                              |
| `.cache/dx/ide/python/site-packages`                                    | Packages of your project dependencies and dependency groups (from the `@pypi` hub and the `@pypi_…` hubs of folders with their own `uv.lock`), for `python.analysis.extraPaths` |
| `.cache/dx/ide/jdk/home`                                                | Java JDK                                                                                                                                                                        |
| `.cache/dx/ide/dotnet/root`                                             | .NET SDK, for C# and F#                                                                                                                                                         |
| `.cache/dx/ide/typescript/lib`                                          | TypeScript library                                                                                                                                                              |
| `.cache/dx/config/eslint/node_modules`                                  | ESLint and the plugins of the shipped config, when a language uses eslint                                                                                                       |
| `.cache/dx/ide/cc/compile_commands.json`                                | C and C++ compilation database                                                                                                                                                  |
| `.cache/dx/ide/go/gopackagesdriver` (`gopackagesdriver.cmd` on Windows) | Go packages driver                                                                                                                                                              |
| `.cache/dx/ide/rust_analyzer/`                                          | rust-analyzer discover and flycheck launchers                                                                                                                                   |

The `@pypi` hub is the Bazel repository that holds the Python packages from
`uv.lock`. When two hubs hold the same package, your editor sees the one from
`@pypi`.

## VS Code

The settings point ruff, biome, shellcheck and clangd at the `.cache/dx/bin`
links, and ESLint at the ESLint and Node.js dx manages. Tools find their config
themselves: the [root file](cli/commands/config.md#root-files) or the one in the
nearest folder above the source file.

`dx init --apply` recommends an extension for each language in your repo.
