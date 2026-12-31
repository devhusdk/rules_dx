# Qt

Build and ship Qt apps with a pinned Qt SDK. The
[Qt page](https://devhusdk.github.io/rules_dx/docs/languages/qt.html) lists
setup, every rule and the tools dx runs.

Adding `rules_dx` is all the setup there is: Bazel fetches a Qt module only when
a target needs it.

## Quality

`dx format` formats QML with `qmlformat`, and `dx check` runs `qmllint`. Put a
`.qmlformat.ini` or `.qmllint.ini` in the workspace root, or in the folder it is
for, to change them (see
[configs you copy](../docs/cli/commands/config.md#configs-you-copy)). C++ gets
strict clang-tidy with a Qt profile; a root `.clang-tidy` replaces both.

`.js` and `.mjs` files in `qml_srcs` are checked by the JavaScript tools, except
scripts starting with `.pragma` or `.import`, which get a
`qml-script-directive` info finding.

```sh
dx lint //app:app
```

Turn a check off with the tag `no-format`, `no-lint` or `no-typecheck`. Targets
declare `<name>.format`, `<name>.lint` and `<name>.typecheck`, so don't reuse
those names. Generated `moc`, `uic`, `rcc` and registration code is never
checked.

## Packaging

`qt_bundle` collects what a `qt_cc_binary` needs at run time, and
`qt_consumer_archive` packs it with the app:

```python
load("@rules_dx//deploy:defs.bzl", "qt_bundle_runtime", "qt_consumer_archive")
load("@rules_dx//qt:defs.bzl", "qt_bundle")

qt_bundle(
    name = "runtime",
    binary = ":app",
    plugins = ["imageformats"],
)

qt_bundle_runtime(
    name = "runtime_runtime",
    bundle = ":runtime",
)

qt_consumer_archive(
    name = "app_release",
    app = ":app",
    notice = "NOTICE",
    resources = [":runtime"],
    runtime = [":runtime_runtime"],
)
```

`qt_bundle` collects libraries, plugins, QML modules, fonts and licenses.
Attributes:

- `binary`: the `qt_cc_binary`.
- `qml_modules`: QML modules to ship.
- `display`: `xcb`, `wayland`, or both. On macOS any value ships `cocoa`.
- `plugins`: `imageformats`, `platformthemes`, `tls`. The `tls` backend uses the
  host's OpenSSL 3.
- `licenses`: extra license texts, such as `fmt/LICENSE`.
- `qt`: your own Qt SDK repository.

To use the shipped fonts, point `FONTCONFIG_FILE` at `fonts/fonts.conf`.
`qt_bundle` is skipped where there is no runtime table, such as Windows, where
`qt_bundle_runtime` supplies the DLLs and a `qt.conf`.

`qt_consumer_archive` takes the arguments of
[`consumer_archive`](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#consumer_archive). `min_runtime`
defaults to `glibc-2.34` on Linux x86_64, `glibc-2.39` on Linux arm64 and
`macos-14.4` on macOS arm64. The extracted app runs from any directory with no
environment variables.

## Toolchain

### Mirrors

```python
qt = use_extension("@rules_dx//qt:extensions.bzl", "qt")
qt.toolchain(mirror = "https://mirror.example/qtsdkrepository")
```

`mirror` replaces `download.qt.io/online/qtsdkrepository`, `runtime_mirror`
replaces `vault.almalinux.org`. Only the root module's tags count. Tools start
through a prebuilt launcher; to build it yourself (needs Rust and C toolchains),
add `common --@rules_dx//config:prebuilt=false`.

### Your own cell

A cell is one platform's Qt archives and runtime packages. To change or add one:

```python
qt.cell(
    name = "custom_x86_64",
    constraints = [
        "@platforms//os:linux",
        "@platforms//cpu:x86_64",
        "//platforms:custom",
    ],
    spec = "//third_party/qt:custom_x86_64.json",
)
```

- `name`: lowercase letters, digits and `_`. A pinned name (`linux_x86_64`,
  `linux_arm64`, `macos_arm64`, `windows_arm64`, `windows_x86_64`) is replaced.
- `constraints`: unique platform constraints.
- `spec`: a JSON file with `archives`, `directory`, `release`, `runtime` and
  optionally `needs` (required for `qt_bundle`). Every package needs a sha256.

Start from a pinned spec:

```sh
bazel build @rules_dx//qt:linux_x86_64_cell
cp "$(bazel cquery --output=files @rules_dx//qt:linux_x86_64_cell)" third_party/qt/custom_x86_64.json
```

### Targets

`qt_*` rules take Qt modules by name in `modules`. To depend on the targets
themselves, add the repository to `MODULE.bazel`:

```python
qt = use_extension("@rules_dx//qt:extensions.bzl", "qt")
use_repo(qt, "dx_qt")
```

Then use `@dx_qt//:<name>`:

- Libraries: `core`, `network`, `gui`, `widgets`, `test`, `qml`, `quick`,
  `quick_test`.
- Plugins: `plugins_imageformats`, `plugins_platformthemes`, `plugins_tls`.
- Displays: `display_xcb`, `display_wayland`, `display_cocoa`.
- Tools: `moc`, `rcc`, `uic`, `lrelease`, `qmlformat`, `qmllint`,
  `qmltyperegistrar`.
- Other: `runtime`, `licenses`, `sbom`, `fonts`, `cxx_qt`.

### Gui, Widgets and Quick

A `qt_cc_binary` or `qt_cc_test` linking `gui` gets the pinned fonts and the
`minimal` and `offscreen` platform plugins. Tests run offscreen with software
rendering, so no display or GPU is needed. For `bazel run`:

```sh
QT_QPA_PLATFORM=offscreen bazel run //app:viewer
```

Other platform plugins fail with `Could not find the Qt platform plugin`; ship
`xcb` and `wayland` through `qt_bundle`'s `display`. For image format, TLS or
theme plugins, list them in `plugins`.

Qt Quick Test suites use `quick_test_main`, with the `tst_*.qml` files in `data`:

```python
qt_cc_test(
    name = "tally_quick_test",
    srcs = ["tally_quick_test.cc"],
    data = ["tst_tally.qml"],
    modules = ["quick_test"],
)
```

```cpp
#include <QtQuickTest/quicktest.h>

int main(int argc, char **argv) {
    return quick_test_main(argc, argv, "tally", "app");
}
```

The last argument is the test directory, relative to the workspace root. A test
with `test` or `quick_test` in `modules` fails when it has no test function.

### A test in one source file

For `QTEST_MAIN` with an `#include "tst_sum.moc"`, `dx generate` writes:

```python
load("@rules_dx//qt:defs.bzl", "qt_cc_test")

qt_cc_test(
    name = "tst_sum",
    srcs = ["tst_sum.cpp"],
    moc_srcs = ["tst_sum.cpp"],
)
```

`moc_srcs` also works on `qt_cc_library`, `qt_cc_binary` and `qt_qml_module`.
Sources with the same file name need separate targets. Put `QML_ELEMENT` classes
in headers in `moc_hdrs`, since `moc_srcs` registers no QML types.

### API docs

`dx docs` documents the `hdrs` and `moc_hdrs` of each `qt_cc_library` and
`qt_qml_module`, and the crate of a `qt_rust_library`:

```sh
bazel build //path:lib.docs
```

### Rust

`qt_rust_library` builds a Rust crate with CXX-Qt bridges and the C++ library
generated from them:

```python
load("@rules_dx//qt:rust.bzl", "qt_rust_library")

qt_rust_library(
    name = "model",
    srcs = ["lib.rs"],
    bridges = ["ledger_model.rs"],
    crate_root = "lib.rs",
    uri = "Ledger.Model",
    deps = ["//ledger"],
)
```

Each file in `bridges` holds one `#[cxx_qt::bridge]` module and sits in the
target's package. Include the generated header as `"<package>/<name>.cxxqt.h"`;
a `#[qml_element]` type joins the `uri` module.

- `srcs`, `crate_root`, `crate_name`, `crate_features`, `rustc_flags`, `deps`:
  the Rust crate, built as `<name>_rust`.
- `cxx`, `cxx_qt`, `generator`: use your own versions. The generated code must
  match the `cxx` crate you link, or it fails at link time.
- `cc_deps`: C++ dependencies.
- `uri`, `version`, `qml_srcs`, `qml_depends`, `modules`, `qt`, `copts`: as on
  `qt_qml_module`.

`qt_rust_cc_library` (from `@rules_dx//qt:defs.bzl`) builds only the C++ side for
a Rust static library passed as `rust`. Link one `qt_rust_library` per binary.
`cxx-qt-lib` types such as `QString` are not available; use bool, integer and
float properties, and mark Rust-owned ones `READ, NOTIFY`.

### Linking Qt

Use `@rules_dx//qt:qt_linux_x86_64` or `qt_linux_arm64`, or a platform with the
same `@llvm` constraints. To use a plain `cc_binary`, add `dx_qt` as in
[Targets](#targets), compile with `-fPIC` and link dynamically:

```python
load("@rules_dx//cc:defs.bzl", "cc_binary")

cc_binary(
    name = "app",
    srcs = ["main.cc"],
    copts = ["-fPIC"],
    linkstatic = False,
    deps = ["@dx_qt//:qml"],
)
```

```sh
bazel build //:app --platforms=@rules_dx//qt:qt_linux_x86_64
```

Only glibc comes from the host: 2.34 or newer on x86_64, 2.39 on arm64.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).

`qt_cc_binary`, `qt_cc_test` and `qt_bundle` take one platform in `platforms`,
and default to the host's Qt platform. Other Qt targets on Windows need
`--@rules_dx//cc:compiler=msvc` or are skipped. `dx check`, `format`, `lint` and
`typecheck` use the host's platform, so you need no `--platforms`. A real display
and GPU rendering aren't supported. Windows hosts can't fetch the Linux cells.
