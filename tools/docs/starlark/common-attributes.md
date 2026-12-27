# Common attributes

Most rules take the attributes on this page, and they mean the same thing everywhere. Each rule's page lists its other attributes. Many rules pass some of them on to a rule from another project, and those are in a table of their own.

A _target_ is one thing Bazel can build, such as a library or a test. A _label_ is its address: `//app:server` is the target `server` in the directory `app`.

```python
load("@rules_dx//rust:defs.bzl", "rust_library")

rust_library(
    name = "parser",
    srcs = ["src/lib.rs"],
    visibility = ["//app:__subpackages__"],
    deps = ["//text:tokens"],
)
```

## name

The name of the target. It must be unique in its `BUILD.bazel` file. You build the target above with `dx build //<directory>:parser`.

## srcs

The source files to build, as paths from the directory of the `BUILD.bazel` file. An entry can also be the label of a target that generates files.

## deps

The libraries the code uses, as labels. List each library that your sources import directly. Bazel adds the libraries those need.

## data

Files the program or test reads while it runs. Bazel only makes the files you list available, so a missing entry shows up as a file that does not exist.

## visibility

Which packages may depend on the target. Without it, the `default_visibility` of the package applies, or else that of `repo()` in `REPO.bazel`. If neither is set, only the same `BUILD.bazel` file can use the target.

| Value                       | Who can use the target                       |
| --------------------------- | -------------------------------------------- |
| `["//visibility:public"]`   | Everyone                                     |
| `["//visibility:private"]`  | The same package                             |
| `["//app:__pkg__"]`         | The package `app`                            |
| `["//app:__subpackages__"]` | The package `app` and every package below it |

## tags

Words that select targets or change how Bazel runs them. For example, `tags = ["manual"]` leaves a target out of patterns such as `//...`, so it only builds when you name it.

## testonly

Set it to `True` for test helpers. Only tests and other `testonly` targets can then depend on the target.

## target_compatible_with

The platforms the target can build for, as constraint labels such as `@platforms//os:linux`. Bazel skips the target on other platforms when you build a pattern such as `//...`.

## build_mode

How [`dx deploy`](https://devhusdk.github.io/rules_dx/docs/cli/commands/deploy.html) builds the target when you pass neither `--debug` nor `--release`: `"debug"`, `"dev"` or `"release"`.

## size_budget

The largest total size of the files you deploy, such as `"25MB"`. Use the units `B`, `KB`, `MB` or `GB`.

## sbom

Options for the SBOM (software bill of materials) of what you ship, such as `{"supplier": "Example Org"}`. An SBOM lists the packages inside your files. `dx deploy` writes one as `<name>.sbom` and stages it with the deployment. The [options](https://github.com/devhusdk/rules_dx/blob/main/deploy/README.md#sbom) name your lock files.
