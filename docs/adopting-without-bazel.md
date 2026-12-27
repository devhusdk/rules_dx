# Adopting rules_dx Without Bazel Experience

This page helps you run a Cargo, Python, or JavaScript repo with `dx` when the
repo has no Bazel files yet.

`dx` runs Bazel for you. You keep your manifests and lock files. You run `dx`
in place of `cargo`, `pytest`, `ruff`, `ty`, `tsc` or `biome`.

## Steps

1. Install `dx` as in the [tutorial](tutorial.md#install).

2. From the repo root, run `dx init` and answer its questions. It lists the
   files before it writes them:

   ```sh
   dx init
   ```

3. Fill the editor files:

   ```sh
   dx sync
   ```

4. Build and test:

   ```sh
   dx build
   dx test
   ```

5. Commit the files listed in [What to commit](#what-to-commit).

## What `dx init --apply` writes

- `MODULE.bazel`: the file that makes the directory a Bazel module, the unit
  Bazel builds. It gets one stanza per lock file, which tells Bazel to fetch
  the packages that lock file pins.
- `.bazelversion`: the Bazel version Bazelisk runs.
- `.bazelrc`: Bazel's settings file.

It ends with `dx generate --apply`, which writes the `BUILD.bazel` files from
your manifests. A `BUILD.bazel` file tells Bazel what to build in its
directory. `dx update` reads the lock file stanzas, so your manifest and lock
file stay the source of truth.

## Example

A repo with `Cargo.toml`, `pyproject.toml` and `package.json` at the root:

```sh
dx init --apply
dx check --apply
dx test
dx test //pytools/...
```

`dx check --apply` formats and writes the lint fixes. `dx test` runs every
test. `//pytools/...` is a scope: it limits the run to the `pytools`
directory and everything under it.

## Commands

| You ran                                                  | Run                 |
| -------------------------------------------------------- | ------------------- |
| `cargo build`, `npm run build`                           | `dx build`          |
| `cargo test`, `pytest`, `npm test`                       | `dx test`           |
| `cargo clippy`, `ruff check`, `ty`, `tsc`, `biome check` | `dx check`          |
| `ruff format`, `cargo fmt`, `biome format`               | `dx check --apply`  |
| `cargo update`, `uv lock --upgrade`, `npm update`        | `dx update --apply` |

`dx update` without `--apply` only checks. Python type checking is `ty`. The
JavaScript and TypeScript lint default is `biome`.

## Editors

Run `dx sync`. It fills `.cache/dx/ide/`, which the Python and TypeScript
settings in `.vscode/settings.json` point at. rust-analyzer uses the rules_rust
discover and flycheck launchers that `dx sync` copies to
`.cache/dx/ide/rust_analyzer/`. Other editors are on the
[Editors](editors.md) page.

## What to commit

- `MODULE.bazel`, `MODULE.bazel.lock` and `.bazelversion`
- `.bazelrc`, `REPO.bazel`, `.gitignore`, `.gitattributes` and `.envrc`
- every `BUILD.bazel`, and `.dx/bazelrc`
- `AGENTS.md`, `.vscode/` and `.devcontainer/`
- `.github/workflows/` or `.gitlab-ci.yml`, and the agent files from `--agents`
- root tool configs such as `ruff.toml`, when you write or edit them

Do not commit the paths `dx init` adds to `.gitignore`. The full file list is
in [`dx init`](cli/commands/init.md).
