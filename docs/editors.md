# Use JetBrains IDEs and other editors

This page helps you point VS Code, JetBrains IDEs and other editors at the
interpreters, SDKs and tools `dx` manages.

## Steps

1. Write the editor settings. `dx init --apply` writes `.vscode/settings.json`
   and `.vscode/extensions.json` for the languages in the repo:

   ```sh
   dx init --apply
   ```

   It never changes a file that is already there. To get the current dx
   settings, move your file away, run the command and copy your own settings
   back.

2. Fill the files those settings point at:

   ```sh
   dx sync
   ```

   `dx sync` writes the editor files under `.cache/dx/ide/`. It also links
   ruff, biome, shellcheck and clangd into `.cache/dx/bin` from the copies
   Bazel already fetched.

3. Open the repo in your editor. Exclude `bazel-*` and `.cache/dx/ide/` from
   indexing. The VS Code settings already exclude both from the file watcher
   and search.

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

## VS Code settings

The settings use the `.cache/dx/bin` links for `ruff.path`, `biome.lsp.bin`,
`shellcheck.executablePath` and `clangd.path`. ruff, biome and shellcheck are
only set when a selected language runs them. For eslint they set
`eslint.nodePath` and `eslint.runtime`, so the extension runs the ESLint and
Node.js that dx manages.

ruff, biome and eslint find their config themselves: the [root file](cli/commands/config.md#root-files) or
the one in the nearest folder above the source file.

## VS Code extensions

`dx init --apply` recommends one VS Code extension per language with files in
the tree, in `.vscode/extensions.json`. These languages get one too:

| Files                      | Extension                                                     |
| -------------------------- | ------------------------------------------------------------- |
| `.dart`                    | `Dart-Code.dart-code`                                         |
| `.astro`                   | `astro-build.astro-vscode` (also `bradlc.vscode-tailwindcss`) |
| `.hs`                      | `haskell.haskell`                                             |
| `.ex`, `.exs`              | `elixir-lsp.vscode-elixir-ls`                                 |
| `.jl`                      | `julialang.language-julia`                                    |
| `.bicep`, `.bicepparam`    | `ms-azuretools.vscode-bicep`                                  |
| `.cmake`, `CMakeLists.txt` | `ms-vscode.cmake-tools`                                       |
