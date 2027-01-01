# Swift

Build, run and test Swift code with rules_dx.
The [Swift page](https://devhusdk.github.io/rules_dx/docs/languages/swift.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Swift packages

List packages in `Package.swift`, then declare the lock in `MODULE.bazel`:

```starlark
swiftpm = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")
swiftpm.lock(
    name = "swiftpkg",
    lock = "//:swiftpm.lock.json",
)
use_repo(swiftpm, "swiftpkg")
```

```sh
dx update --apply swiftpkg    # Linux or macOS; writes swiftpm.lock.json and Package.resolved
dx add --apply swiftpkg:github.com/apple/swift-collections
```

`@swiftpkg` is a hub: a Bazel repository with a target per locked package. Depend
on a product as `@swiftpkg//<package>:<product>`, such as
`@swiftpkg//swift-argument-parser:ArgumentParser`. Without a lock,
`dx init --apply` and `dx generate --apply` add the block and write both files.

Packages must be on github.com. Products that need a macro, plugin or binary
target are left out. Each package builds with the Swift settings and traits its
`Package.swift` declares.

## Writing targets

`swift_library`, `swift_binary` and `swift_test` build for Linux without extra
flags. For other platforms, list [platform names](../platforms/README.md) in
`platforms`:

```starlark
swift_binary(
    name = "tool",
    srcs = ["main.swift"],
    platforms = ["linux_arm64"],
)
```

Each target is its own module, so `dx generate` puts `main.swift` in a
`swift_binary` and the rest of the folder in a `swift_library`. `import` it and
mark what you use `public`.

A library's module name is its target name, with other characters as `_`
(`2fast` is `_2fast`, `default` is `_default`). A `swift_binary` or `swift_test`
puts its package first (`//app/cli:tool` is `app_cli_tool`). `dx generate` sets
`module_name` to the SwiftPM target name where they differ. Set `module_name`
for another. Two targets linked together can't share one. A `swift_test` can `@testable import` a
`swift_binary`; a library can't:

```starlark
swift_binary(
    name = "app",
    srcs = ["main.swift"],
    module_name = "App",
)

swift_test(
    name = "app_tests",
    srcs = ["Tests/AppTests/AppTests.swift"],
    deps = [":app"],
)
```

Each file under `Snippets/` beside a `Package.swift` is its own
`swift_binary`, as in SwiftPM. One with top-level code has
`features = ["swift.top_level_code"]`.

A nested `Package.swift`, such as `Benchmarks/Package.swift`, gets targets only
when the root `Package.swift` also declares its dependencies, or when it has its
own `swiftpm.lock.json`.

A test can also start the program. `programs` puts each listed executable in the
folder of the test executable, where SwiftPM puts it, under its target name:

```starlark
swift_test(
    name = "app_tests",
    srcs = ["Tests/AppTests/AppTests.swift"],
    programs = [":app"],
)
```

In a `Package.swift` package, `dx generate` lists every executable target of the
package in `programs` of each test target.

A library that needs UIKit sets `target_compatible_with = ["@platforms//os:ios"]`
(not inside a `select`). On a Mac `dx check` then checks it on the arm64 iOS
simulator; set `min_os` if it needs a newer iOS.

### Use Swift from Rust or C++

Export a function with `@_cdecl`, then list the `swift_library` in `link_deps` of
a Rust target or `deps` of a C++ target:

```swift
@_cdecl("swift_add")
public func swiftAdd(_ a: Int32, _ b: Int32) -> Int32 { a + b }
```

```starlark
rust_binary(
    name = "tool",
    srcs = ["main.rs"],
    allow_unsafe_code = True,
    link_deps = [":add"],
)
```

The Swift runtime links statically on Linux. On Windows, list the Swift DLLs in
`runtime_dlls`.

Rust and C++ targets link against glibc 2.28. On Linux, a `swift_library` that
imports `Foundation` needs glibc 2.29 or newer, or the link fails with
`undefined symbol: posix_spawn_file_actions_addchdir_np`. Build for your machine
with glibc 2.35:

```starlark
cc_test(
    name = "tool_test",
    srcs = ["test.cc"],
    platforms = ["@rules_dx//swift:linux_host"],
    deps = [":add"],
)
```

`rust_binary`, `rust_test` and `cc_binary` take the same `platforms`. To build
everything this way, add `--platforms=@rules_dx//swift:linux_host` to your
`.bazelrc` on Linux.

### Resources

List the files a target reads in `resources`, then open them with `Bundle.module`:

```starlark
swift_library(
    name = "greeting",
    srcs = ["Greeting.swift"],
    resources = glob(["Data/**", "Kept/**"]),
    copied_resources = ["Kept"],
)
```

```swift
let url = Bundle.module.url(forResource: "processed", withExtension: "txt")
let kept = Bundle.module.url(forResource: "kept", withExtension: "txt", subdirectory: "Kept")
```

Each file lands at the top of the bundle. A `.lproj` folder stays, and so does
the tree below a file or folder named in `copied_resources`. Two files that land
on the same path are an error. Resources are copied as they are: nothing compiles
asset catalogs or storyboards.

`swift_binary` and `swift_test` take the same attributes. `dx generate` writes
them from the `.process` and `.copy` entries of `Package.swift`. The Swift
targets of locked `@swiftpkg` packages get their resources too.

## Compiler defaults

Your targets use Swift 6 with `-warnings-as-errors`,
`-strict-concurrency=complete`, `-strict-memory-safety` and several upcoming
features such as `ExistentialAny` and `InternalImportsByDefault`.

To keep one warning group from failing the build, set
`copts = ["-Wwarning", "DeprecatedDeclaration"]`. This only turns the error back
into a warning: the build still prints it, and `dx typecheck` still fails on it.
Swift can't turn off one group for a target. To let all warnings of a target pass,
set `copts = ["-no-warnings-as-errors"]`.

Loosen one target:

```python
swift_library(
    name = "legacy",
    srcs = ["legacy.swift"],
    features = [
        "-swift.enable_v6",
        "-swift.upcoming.ExistentialAny",
    ],
)
```

A target that a `Package.swift` declares gets `language_mode`, set by
`dx generate`. It then compiles with that Swift version and without the upcoming
features, as SwiftPM builds it.

A new target also gets `copts` for the `.define`, `.enableUpcomingFeature` and
`.enableExperimentalFeature` entries of its `swiftSettings`. `dx generate` names
any other setting, so you can add it yourself.

A target declared inside `#if os(...)` is built only on those systems.
`dx generate` writes a `select` in `target_compatible_with`, so `bazel build
//...` skips it, and everything that depends on it, elsewhere. Write a plain
list there to set your own.

To silence one warning, use the group name after `#` in the message:

```swift
@diagnose(ExplicitSendable, as: ignored, reason: "stays on the main actor")
public struct Point {}
```

Swift 6 errors such as `MutableGlobalVariable` or `SendingRisksDataRace` can't be
silenced.

## Tests

A `swift_test` that exits before its XCTest and Swift Testing tests have run
fails, even with `exit(0)`, unless it has its own `main`
(`discover_tests = False`).

Put `*Tests.swift` files under `Tests/<Name>Tests/`, as SwiftPM does.
`dx generate` and `dx check` fail on one elsewhere and print the `git mv` to run.
A `testTarget` with its own `path` in `Package.swift` keeps that folder.

## Quality

`swift-format` (every rule on) formats and lints, and `swiftlint` lints too.
`swiftc` typechecks. `dx generate` adds a `swift_files` target so
`Package.swift` and plugin files are checked. For your own rules, put
`.swift-format` or `.swiftlint.yml` at the root
([configs you copy](../docs/cli/commands/config.md#configs-you-copy)). To turn
tools off:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(
    language = "swift",
    format = ["-swift_format"],
    lint = ["-swift_lint", "-swiftlint"],
)
```

### Run or turn off one check

`dx lint //app:greet` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved (`<name>_bin.*` for
`swift_fuzz_test` and `swift_bench`).

## Bench and fuzz

`swift_fuzz_test` is a libFuzzer target for
[`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md). Export
`LLVMFuzzerTestOneInput` with `@_cdecl`. AddressSanitizer checks it on Linux
and macOS, not Windows. `swift_bench` times a loop with
`dxBench` from `import DxBench` for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md):

```python
load("@rules_dx//swift:defs.bzl", "swift_bench", "swift_fuzz_test")

swift_fuzz_test(
    name = "parse_fuzz",
    srcs = ["parse.swift"],
)

swift_bench(
    name = "parse_bench",
    srcs = ["main.swift"],
)
```

## API docs

`dx docs` documents the public declarations of every `swift_library` (not
extensions on other modules' types). Set `docs_package` to rename it.

```sh
bazel build :shapes.docs
```

## Toolchain

Builds write no index store; add `--features=swift.index_while_building` for your
editor. rules_dx uses Swift 6.4.2 from swift.org, pinned by sha256. LLDB,
`sourcekit-lsp` and the REPL are not included.

- **Linux** needs glibc 2.35 or newer and builds for `x86_64` and `aarch64`.
  Binaries link the Swift runtime statically.
- **macOS arm64** (13 or newer) needs Xcode installed. The first build downloads
  about 1.6 GB. Tests need a deployment target of macOS 14 or newer. With Xcode
  16, binaries using `Span` need macOS or iOS 26. It also cross-builds for Linux
  (needs macOS 15, and Foundation macros such as `#Predicate` don't compile).
- **Windows** (x86_64 and arm64) downloads the 2 GB installer and installs nothing
  on the host. Targets link with MSVC, so
  [accept the Build Tools license](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#msvc).

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
