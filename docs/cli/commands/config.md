# Config Reference

Use this page to see which config file each tool reads and to set up the `dx` tags in `MODULE.bazel`, `dx.toml`, `security.toml` and `license.toml`.

All three files live in the workspace root, the directory that holds `MODULE.bazel`. All three are optional. An unknown key fails the run. Dates are `YYYY-MM-DD`. In an `[[exception]]`, `[[uncovered]]` or `[[inventory]]` entry, every key whose default is `none` is required.

## `dx config`

Lists the config file each tool reads and the base dx writes for it under `.cache/dx/config/`.

```sh
dx config
dx config ruff
dx config override ruff
dx config diff ruff
dx config --output json
```

```text
dx config [<tool> | diff <tool> | override <tool>] [--output text|json]
```

`<tool>` is a tool id, such as `ruff` or `hlint`. A tool's root file is its config file in the workspace root, such as `ruff.toml`. The base is the file dx renders for it, such as `.cache/dx/config/ruff/base.toml`.

### Forms

| Form | What it does |
| --- | --- |
| `dx config` | Prints one line per tool your workspace uses. |
| `dx config <tool>` | Prints every file the tool reads, in order: the root file when there is one, then the base. Works for any tool with a base. |
| `dx config diff <tool>` | Prints a unified diff from the base to the root file. The `dx: override of base` header line is ignored. Prints nothing when the copy is unchanged. |
| `dx config override <tool>` | Copies the base to the tool's root file and adds a `dx: override of base <sha>` comment on top. `<sha>` is the git blob sha of the base. The copy for some tools, such as `buildifier`, gets no header, so `dx upgrade` leaves it alone. This is the only form that writes. |

The copy does not refer to the base, so an editor plugin with its own tool binary reads it without dx. `dx config override <tool>` refuses when the root file already exists. Remove it first. It also fails for a tool your workspace does not use, and for a tool whose root config dx does not read, such as `tsc`.

### Output

`dx config` prints one line per tool:

```text
ruff  ruff.toml  override of .cache/dx/config/ruff/base.toml  edited
taplo  -  dx base .cache/dx/config/taplo/base.toml
```

| Column | Meaning |
| --- | --- |
| Tool | The tool id. |
| Root file | The root file, or `-` when the workspace has none. |
| Relation | `override of <base>`: the root file replaces the base. `dx base <base>`: the tool reads the base itself. |
| `edited` | Shown when the root file starts with a `dx: override of base <sha>` comment. |

With `--output json`, dx prints `command_started`, one `config_file` event per file, then `command_finished`. Each `config_file` event has:

| Field | Meaning |
| --- | --- |
| `tool` | The tool id. |
| `file` | The file path. |
| `role` | `root` or `base`. |
| `base` | The relation, such as `override of .cache/dx/config/ruff/base.toml`, or `dx base`. |
| `edited` | `true` when the root file has the override comment. |
| `patch` | `dx config diff` only: the unified diff as one string, empty when unchanged. |

- `dx config` emits each tool's root file, or its base when the tool has no root file.
- `dx config <tool>` emits every file the tool reads.
- `dx config diff <tool>` emits the root file with `patch`.
- `dx config override <tool>` emits the root file it wrote.

A failure emits one `error` with code `config_failed`.

Reports: none.

### Flags

| Flag | What it does |
| --- | --- |
| `-o, --output text\|json` | Choose the output format. Default `text`. |
| `--workspace <dir>` | Run in this workspace. |
| `-q, --quiet` | Hide summaries. |
| `-v, --verbose` | Show more logs. |
| `--color auto\|always\|never` | Set color output. |
| `--bazel-startup-option <token>` | Pass one Bazel startup option. Repeatable. |

Scopes: none. `dx config` takes a tool name, not scopes.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | `override` when the root file already exists, a missing base file, or `dx` tags in `MODULE.bazel` that are not valid. |
| `2` | Usage error: an unknown tool, `diff` on a tool with no root file, `override` for a tool whose root config dx does not read, a missing tool name, or an extra word. |
| `3` | dx could not run git or read a file. |

## MODULE.bazel

Picks the tools of each language. dx and plain `bazel` both read these tags:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.settings(skip_tools = ["typos"])
dx.tools(language = "rust", lint = ["clippy"])
dx.tools(language = "go", disabled = True)
```

Without a tag, every language found in the tree runs its default tools with the shipped config.

- Only the tags of the root module count, also those in a file it includes with `include()`.
- Write each tag as a plain call with literal values. dx rejects a tag in a list comprehension or with a computed value.
- An unknown name fails the run with the file and line of the tag.

### dx.settings

Settings of the whole workspace. Write it at most once.

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `skip_tools` | list of strings | `[]` | Tools dropped from every language, such as `["typos"]`. |

### dx.tools

The tools of one language. Write at most one tag per language. A list you leave out keeps the default tools. [Quality configs](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#default-tools) lists them. A language that is not listed there has none, so nothing checks it until you add its tag.

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `language` | string | required | The language or file type, such as `"python"` or `"toml"`. |
| `lint` | list of strings | default tools | Tools that lint the language. |
| `format` | list of strings | default tools | Tools that format the language. |
| `typecheck` | list of strings | default tools | Tools that typecheck the language. |
| `disabled` | boolean | `False` | Turns the whole language off. |

A plain list replaces the default tools: `lint = ["clippy"]`. A list whose entries all start with `+` or `-` edits the default tools instead, so tools added to the defaults later still reach you: `lint = ["+pydoclint", "-typos"]`. Mixing the two forms fails the run.

Each language supports its own tools for each list. Any other tool fails the run, and the error lists the ones you can use:

```text
MODULE.bazel:9: language `yaml` has no `format` tool `yamllint`; choose from `yamlfmt`
```

A tool that does not run on your platform is still a valid choice.

## dx.toml

Holds the other settings of dx. Start the file with the `#:schema` line below. An editor with a TOML schema plugin then completes every key. The schema is [`dx.schema.json`](https://github.com/devhusdk/rules_dx/releases/latest/download/dx.schema.json), a release asset.

```toml
#:schema https://github.com/devhusdk/rules_dx/releases/latest/download/dx.schema.json

[scope]
exclude = ["//third_party/..."]
```

### dx.toml top level

| Key | Type | Default | Meaning |
|---|---|---|---|
| `scope` | table | empty | What dx leaves out. |
| `large_files` | table | empty | Files the large-file check skips. |
| `check` | table | empty | Extra checks for `dx check`. |
| `generate` | table | empty | Targets that refresh your own generated files. See below. |
| `git` | table | empty | The base branch of the commit subject check, the released patch check and `min_changed_lines`. See below. |
| `coverage` | table | empty | Coverage minimums. See below. |
| `cache` | table | empty | The remote cache every build uses. See below. |

### dx.toml `[scope]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `exclude` | array of strings | `[]` | Bazel label patterns dx leaves out. A target is one thing Bazel builds, and a label names it, such as `//app:server`. `//third_party/...` means every target under `third_party/`. |

### dx.toml `[large_files]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `allow` | array of strings | `[]` | Paths or `dir/` prefixes the large-file check skips. Lock files are always skipped. |

### dx.toml `[check]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `commits` | string | off | `"conventional"` makes `dx check` report each commit subject since the merge base that is not a conventional commit. See [Check](check.md). |

### dx.toml `[generate]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `targets` | array of strings | `[]` | Labels of the targets `dx generate --apply` runs after it wrote the `BUILD` files, in this order. See [Your own generated files](generate.md#your-own-generated-files). |

### dx.toml `[git]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `base` | string | detected | The branch, such as `"origin/develop"`, whose merge base with `HEAD` the commit subject check and the released patch check of `dx check` and `min_changed_lines` start from. Left out, dx uses `origin/HEAD`, else `main` or `master`. |

### dx.toml `[coverage]`

`dx coverage` and the coverage phase of `dx check --coverage` both apply these minimums. A minimum left out is not checked. See [Coverage](coverage.md#coverage-minimums).

| Key | Type | Default | Meaning |
|---|---|---|---|
| `min` | integer | off | Whole percent, 0 to 100, of the eligible lines of the production sources in scope. Below it the run exits `1`. |
| `min_changed_lines` | integer | off | Whole percent, 0 to 100, of the executable lines added since the merge base with `[git] base`, else the default branch. Below it the run exits `1`. It needs that base in the Git history. |

### dx.toml `[cache]`

dx adds the remote cache to every `build`, `test`, `coverage` and `run` in every checkout and worktree slot. See [Use a remote cache](../../remote-cache.md).

| Key | Type | Default | Meaning |
|---|---|---|---|
| `remote` | string | off | The cache URL: `grpcs://`, `grpc://`, `https://` or `http://`. It must not hold a key. |
| `header` | string | none | The HTTP header that carries the key, such as `"x-buildbuddy-api-key"`. Left out, dx sends no key. |
| `upload` | boolean | `true` | Upload local results to the cache. `false` only reads it. |

dx reads the key from `DX_REMOTE_CACHE_KEY`, else from `~/.config/dx/remote-cache/<host>`. For `*.buildbuddy.io`, dx also reads `BUILDBUDDY_API_KEY` and `~/.config/buildbuddy/key`. Never put the key in `dx.toml`. `DX_REMOTE_CACHE=off` turns the cache off for one run.

## security.toml

Sets the policy for `dx security`. dx merges this file over the dx base. The commands are in [`dx security` and `dx license`](audit.md).

`versions` uses the version range syntax of the dependency set's ecosystem.

### security.toml top level

| Key | Type | Default | Meaning |
|---|---|---|---|
| `exception` | array of tables | none | Accepted advisories. |
| `uncovered` | array of tables | none | Accepted dependency sets, hubs and files that dx cannot check. |
| `fail_on` | array of strings | all five kinds | Advisory kinds that fail the run: `vulnerability`, `unsound`, `unmaintained`, `notice`, `yanked`. Other kinds are reported as `info`. A list set here replaces the default. |

### security.toml `[[exception]]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `advisory` | string | none | Advisory id, such as `GHSA-aaaa-bbbb-cccc`. |
| `package` | string | none | Package the advisory hits. |
| `set` | string | none | Dependency set that owns the package. |
| `versions` | string | none | Affected version range. |
| `reason` | string | none | Why you accept the risk. |
| `expires` | string | none | Date the exception ends. |

Three `set` values are not dependency sets:

- `set = "oci"` covers a finding from the `oci_deploy` image scan. `package` is the image package. `versions` is `*` or a range that holds the installed version.
- `set = "trivy_config"` covers a `trivy_config` lint finding. `advisory` is the trivy ID, such as `DS-0002`. `package` is the workspace-relative file, or `*` for every file. `versions` must be `*`. `dx lint` drops covered findings until `expires`.
- `set = "trivy_image_config"` covers a `trivy_image_config` lint finding. `package` is the workspace-relative `BUILD.bazel` of the image, or `*`. The other fields work as for `trivy_config`.

### security.toml `[[uncovered]]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `set` | string | none | Dependency set with no advisory source, a hub without a lock file, or the path of a file without a dependency set. A path can be a pattern, such as `**/testdata/**`. |
| `reason` | string | none | Why you accept the gap. |
| `expires` | string | none | Date the acceptance ends. |

## license.toml

Sets the policy for `dx license`. dx merges this file over the dx base. The commands are in [`dx security` and `dx license`](audit.md).

A list you set here replaces the dx base's list. A list you leave out comes from the dx base. The dx base's `review` lists are empty.

### license.toml top level

| Key | Type | Default | Meaning |
|---|---|---|---|
| `policy` | table | empty | License tiers. |
| `distribution` | table | empty | Which scopes are internal. |
| `exception` | array of tables | none | Accepted license findings. |
| `inventory` | array of tables | none | Licenses you declare by hand. |

### license.toml `[policy]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `blocked` | array of strings | `[]` | License ids that fail every scope. |
| `distributed` | table | empty | Tiers for distributed scopes. |
| `sets` | table of tables | empty | Per-set tiers, keyed by set name. |

### license.toml `[policy.distributed]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `allow` | array of strings | `[]` | License ids that pass. |
| `review` | array of strings | `[]` | License ids that need review. |
| `deny` | array of strings | `[]` | License ids that fail. |

### license.toml `[policy.sets.<set>]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `review` | array of strings | `[]` | Extra ids that need review in this set. |

### license.toml `[distribution]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `internal` | array of strings | `[]` | Label patterns for internal scopes. |

### license.toml `[[exception]]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `package` | string | none | Package the finding names. |
| `set` | string | none | Dependency set that owns the package. |
| `license` | string | none | Exact license string of the finding. |
| `versions` | string | none | Affected version range. |
| `reason` | string | none | Why you accept the license. |
| `expires` | string | none | Date the exception ends. |

### license.toml `[[inventory]]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `package` | string | none | Package the entry covers. |
| `set` | string | none | Dependency set that owns the package. |
| `license` | string | none | License id of the package. |
| `versions` | string | none | Version range the entry covers. |
| `text_present` | boolean | `false` | The license text ships with the package. |
| `copyright` | string list | `[]` | Copyright lines printed before `texts`. Needs `texts`. |
| `texts` | table list | `[]` | License texts as `{ url = "https://...", sha256 = "<hex>" }`, one per line. Implies `text_present`. The release NOTICE downloads them for cargo crates that ship no license text. |
