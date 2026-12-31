# rules_dx

`rules_dx` gives you one `dx` command to build, test, lint, typecheck,
format, generate, audit and release code in many languages. It runs on
Bazel, a build tool that caches every step, and it fetches each language's
toolchain for you, so you install nothing per language.

## Quickstart

Install [Bazelisk](https://github.com/bazelbuild/bazelisk) as `bazel`. Download
`dx-shim-<os>-<cpu>` (`dx-shim-windows-<cpu>.exe` on Windows) from
[rules_dx_prebuilts](https://github.com/devhusdk/rules_dx_prebuilts/releases),
in the release with the tag of the
[latest rules_dx release](https://github.com/devhusdk/rules_dx/releases/latest),
and put it on your `PATH` as `dx` (`dx.exe` on Windows). It runs the `dx`
version your project pins, after checking its sha256.

In an empty directory:

```sh
dx init --apply
```

The first run downloads Bazel and can take several minutes. On Windows, read the [Visual Studio Build Tools license](https://visualstudio.microsoft.com/license-terms/) and accept it:

```sh
dx init --apply --accept-license visual-studio-build-tools
```

`dx init --apply` also points `MODULE.bazel` at the `rules_dx` release archive.
Then add your code, and let `dx` write the `BUILD.bazel` files, build and test
(`//...` means everything in the project):

```sh
dx generate --apply
dx build //...
dx test //...
```

`dx --help` lists the other commands.

Commit `.dx/bazelrc` so plain `bazel` builds a fresh clone the same way;
`dx check` fails when it is missing or stale.

Behind a proxy or a company CA? See [Corporate proxy and custom CA](docs/proxy-and-ca.md).

## Next steps

- New project: the [tutorial](docs/tutorial.md), then [Bazel for dx users](docs/bazel-for-dx-users.md).
- Existing Bazel repo: [adopting rules_dx](docs/adopting-existing-bazel.md).
- Existing project without Bazel: [adopting without Bazel experience](docs/adopting-without-bazel.md).
- Everything else: the [docs index](docs/README.md), [command reference](docs/cli/commands/README.md), [examples](examples/README.md), [CI](docs/github-ci.md), [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) and [docs site](https://devhusdk.github.io/rules_dx/).

## What rules_dx replaces

You get:

- One [`dx` CLI](docs/cli/commands/README.md) instead of per-language scripts.
- Pinned toolchains, so nobody installs tools per machine.
- Lint, format, and typecheck locally and in [CI](docs/github-ci.md).
- Security and license audits with `dx security` and `dx license`; see [security and license](docs/cli/commands/audit.md).
- A CI workflow from `dx init --apply`; see [init](docs/cli/commands/init.md).
- It replaces hand-picked rule-set versions, a Makefile or shell wrapper around Bazel, and CI config per language.

It costs:

- Bazel and its learning curve: BUILD files and `MODULE.bazel`.
- The files `dx init` writes: editor, devcontainer, CI and agent files; see [init](docs/cli/commands/init.md).
- Following the pinned rule and tool versions. You move when you run [`dx upgrade`](docs/cli/commands/upgrade.md).

## Which dx binary runs

`@rules_dx//dx/launch:dx` runs the release's `dx` binary for your platform,
checked against its sha256. A version with no release binaries builds `dx`
from source. The global `dx` shim picks the version your `MODULE.bazel` names
([Global Shim](docs/cli/commands/README.md#global-shim)).

To use your own binary, add this to your root `MODULE.bazel`:

```starlark
dx_prebuilt = use_extension("@rules_dx//core:extensions.bzl", "dx_prebuilt")
dx_prebuilt.asset(name = "dx", os = "linux", cpu = "x86_64", url = "https://...", sha256 = "...")
```

Add one `asset` line per tool and platform you replace; `cli/prebuilt/tools.bzl`
lists the names. A jar tool takes `os = "any"` and `cpu = "any"`. If a release
pins no check tools, overriding only `dx` builds them from source, which needs
the Rust and C toolchains. `dx_gazelle.asset(name = "gazelle", ...)` does the
same for the Gazelle binary behind `dx generate`; adding a
`dx_gazelle.language` builds it from source.

To download no prebuilt at all and build every tool from source, add this to
`.bazelrc`:

```text
common --@rules_dx//config:prebuilt=false
```

## C and C++ toolchains

- MSVC (`--@rules_dx//cc:compiler=msvc`): the Visual Studio Build Tools are downloaded, not taken from your machine. Accept the license with `dx_licenses.accept(ids = ["visual-studio-build-tools"])`.
- GCC (`--@rules_dx//cc:compiler=gcc`): on Linux x86_64 and arm64, with no install.

## Contributing

See [Contributing](CONTRIBUTING.md).

## License

`rules_dx` is licensed under [Apache-2.0](LICENSE).
