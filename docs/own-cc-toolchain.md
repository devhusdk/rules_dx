# Use your own C/C++ toolchain

This page helps you build C and C++ with a compiler you choose instead of the ones rules_dx brings. A toolchain is how Bazel finds a compiler, linker and their settings.

rules_dx registers its own LLVM and GCC toolchains. A toolchain you register yourself wins over them, and `dx init` treats it as advisory, not a conflict.

## Register any cc_toolchain

Register it in your root `MODULE.bazel`, the module file at the top of your repo. You need nothing from rules_dx. This works for rules_cc `cc_configure`, `toolchains_llvm` or a hand-written `cc_toolchain`. For example, to use the compiler installed on your machine:

```python
cc_configure = use_extension("@rules_cc//cc:extensions.bzl", "cc_configure_extension")
use_repo(cc_configure, "local_config_cc", "local_config_cc_toolchains")
register_toolchains("@local_config_cc_toolchains//:all")
```

## Use a GCC build from your own URL

rules_dx brings a GCC for Linux. To use your own GCC build in its place, name its URL and its sha256 in your root `MODULE.bazel`:

```python
cc = use_extension("@rules_dx//cc:extensions.bzl", "cc")
cc.gcc(
    url = "https://example.com/gcc-toolchain-15.2.0-x86_64.tar.xz",
    sha256 = "<sha256 of the archive>",
    version = "15.2.0",
)
```

Then choose GCC in `.bazelrc`, or pass the flag to one build:

```text
common --@rules_dx//cc:compiler=gcc
```

The archive must have the layout of the [gcc-builds releases](https://github.com/f0rmiga/gcc-builds/releases): `bin/` with the prefixed tools and a `sysroot/` with glibc.

| Attribute       | What it sets                                                          | Default                 |
| --------------- | --------------------------------------------------------------------- | ----------------------- |
| `url`           | Where to download the archive                                         | required                |
| `sha256`        | The sha256 of the archive                                             | required                |
| `version`       | The GCC version in the archive                                        | required                |
| `platform`      | The platform the compiler builds for: `linux_x86_64` or `linux_arm64` | `linux_x86_64`          |
| `exec_platform` | The platform the compiler runs on, for a cross compiler               | the value of `platform` |
| `glibc`         | The glibc version in the sysroot                                      | `2.28`                  |

Write one `cc.gcc` tag for each platform you replace. The other platforms keep the GCC that rules_dx brings.

### Coverage and sanitizers with GCC

To collect coverage under GCC, pass `--compiler=gcc` (or `--@rules_dx//cc:compiler=gcc`) with `--collect_code_coverage`. Coverage settings follow that flag, not the toolchain Bazel picked. Without it, the build stops with a message that names the flag.

With GCC, `cc_test` sets `ASAN_OPTIONS=verify_asan_link_order=0` for you.

## Which toolchain wins

Bazel picks the first matching toolchain in this order:

1. `--extra_toolchains` on the command line.
2. `register_toolchains` in your root module, first one first.
3. The toolchains rules_dx registers.

`--@rules_dx//cc:compiler` switches between rules_dx's own toolchains, your `cc.gcc` build included. It does not select a toolchain you registered. See [Bazel toolchains](https://bazel.build/extending/toolchains).

## Private download sources

Use a Bazel credential helper, a script Bazel runs to get the login for a host:

```text
common --credential_helper=<host>=<path to helper>
```

`~/.netrc` also works, and `cc.gcc` reads it. Keep secrets out of `MODULE.bazel`.

## Support

A toolchain you bring is your own setup, not a rules_dx backend. You own its correctness and its licences.
