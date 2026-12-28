# Releasing rules_dx

This page walks you through a release, from the version bump to the Bazel Central Registry (BCR), the public index that Bazel downloads modules from. Do the steps in order. The examples use `0.0.1`; put your version in its place.

You need `gh` on `PATH`, logged in to `devhusdk/rules_dx` with rights to push tags, run workflows and publish releases.

## 1. Rehearse on main

On Windows, the release workflow accepts the [Visual Studio Build Tools license](https://visualstudio.microsoft.com/license-terms/) for its test project, in dry runs too. Read the license first, and run the workflow only if you accept it.

A dry run builds and checks every release file without uploading anything. Run it on `main` before you bump the version:

```sh
gh workflow run release.yml --ref main -f dry_run=true
```

The run summary says `published: **no**`. Fix anything it reports before you go on.

## 2. Bump the version

```sh
bazel run //deploy/private/release:bump_version -- 0.0.1
```

It sets the version in:

- `MODULE.bazel`: `module(version = ...)`
- `cli/prebuilt/pins.bzl`: `DX_VERSION`, and it empties `PINS`, which name the old version's assets
- `cli/adopt/src/version.rs`: `DX_VERSION` and `MODULE_VERSION`
- `cli/shim/src/protocol.rs`: `SHIM_VERSION`
- `<dir>/tests/consumer/consumer.MODULE.bazel`: the `rules_dx` `bazel_dep` that `dx init` writes, where the fixture keeps its own module

It also points these pins at a commit of `main`:

- `cli/adopt/src/scaffold/workflow.rs`: `CONSUMER_WORKFLOW_PIN`, the `reusable-consumer.yml` commit that `dx init` writes
- the workflows in `examples/consumer-ci`, `examples/docs-ci` and `docs/github-ci.md`: the `reusable-consumer.yml` and `reusable-docs.yml` commits
- `reusable-consumer.yml` and `reusable-docs.yml`: the `assert-no-secret`, `remote-cache-helper` and `free-disk-report` action pins

The commit is `origin/main` unless you pass `--workflow-ref <commit>`. If its reusable workflows or GitLab template differ from your checkout, the command changes nothing and names the file. Merge your version to `main` or update your checkout, run `git fetch origin main` (or `git fetch origin <commit>`), then run it again.

Last, it refreshes `MODULE.bazel.lock`.

Open a pull request with the result and merge it to `main`.

## 3. Tag the release commit

First compare the `v*` tags in your clone with those on GitHub:

```sh
git ls-remote --tags origin 'v*'
git tag -l 'v*'
```

Delete each tag that only your clone has with `git tag -d <tag>`. An old local `v0.0.1` makes `git tag` fail, and `git push` would then push the old commit. Any other old `v*` tag changes the release notes, which start at the previous `v*` tag.

Check the merged bump commit, then tag it and push the tag:

```sh
git fetch origin
git switch --detach <commit>
bazel run //deploy/private/release:bump_version -- --check
git tag v0.0.1 <commit>
git push origin v0.0.1
```

The release workflow checks that `MODULE.bazel`, `cli/prebuilt/pins.bzl` and both constants in `cli/adopt/src/version.rs` say `0.0.1`. If one does not, it fails with `land the version bump first`.

It also runs `bump_version -- --check` again. `--check` fails when the reusable workflows or the GitLab template changed on `main` after you ran `bump_version`, and names the file. Run step 2 again on the current `main`, merge the result and repeat this step with the new commit.

If you already pushed the tag, delete it first:

```sh
git push origin --delete v0.0.1
git tag -d v0.0.1
```

Keep the draft from step 4 if you have one: after you push the new tag, go on with step 5.

The `source` job also fails when `MODULE.bazel` overrides a `bazel_dep`, such as a rule-set module like `rules_php`, with `local_path_override` or `git_override`. The error names the module. Depend on its released version in the BCR before you tag.

## 4. Create the draft release

Run these from a checkout of the tag:

```sh
cd "$(dx worktree add release-v0.0.1 --create v0.0.1 --path-only)"
dx deploy //cli/cli:github_tag_draft
GITHUB_PUBLISH_APPROVED=1 dx deploy --apply //cli/cli:github_tag_draft
```

The first deploy is a dry run: it stages the draft and prints what it would do. Check that it prints `tag: v0.0.1`. When no tag points at `HEAD`, it prints `notes: unavailable` and still exits `0`. The second creates a draft release for the tag at `HEAD`, with the release notes and no files. The tag must already be on GitHub.

The notes list the commits since the previous `v*` tag, or every commit when there is none. A list too long for GitHub is cut and ends with the `git log` command that shows the rest. For the first release, write your own notes in a file and put them in the draft:

```sh
gh release edit v0.0.1 --notes-file <file>
```

## 5. Build and upload the release files

```sh
gh workflow run release.yml --ref v0.0.1
```

Run it from the tag: the workflow only attests the files when it runs on the tag. It builds everything and uploads it to the draft:

- the source archive `rules_dx-0.0.1.tar.gz`, with its `.sha256`, its attestation and `source.json`. Its `cli/prebuilt/pins.bzl` names the sha256s of the prebuilt binaries, so consumers download them.
- the docs archive `rules_dx-0.0.1.docs.tar.gz`, which the BCR shows as the module's docs, with its attestation.
- the `dx-*` binaries and archives for each platform, listed with their sha256s in the `dx-*sha256sums.txt` files.

It also rebuilds every prebuilt tool in `cli/prebuilt/prebuilt.json` and checks it against its pin; those tools are not uploaded. The `release-ledger` artifact of the run records what was uploaded.

It fails when:

- there is no draft for the tag: go back to step 4
- the tag does not point at the commit being released
- the draft already holds a different file with the same name: delete that file from the draft
- the draft holds a file the release does not list: delete that file from the draft
- a file does not match its attestation
- a rebuilt prebuilt tool differs from its pin in `cli/prebuilt/prebuilt.json`: the error names the tool and both sha256s; fix the recipe, or re-pin the tool on a branch with `gh workflow run prebuilt.yml --ref main -f branch=<branch>` and merge it, before you release

After you fix the cause, run the workflow again with the same command.

When the files are uploaded, the `pins` job fills `PINS` in `main`'s `cli/prebuilt/pins.bzl` from the attested manifests. It pushes them to the `release/pins-v0.0.1` branch. With the `DX_UPDATE_APP_ID` and `DX_UPDATE_APP_PRIVATE_KEY` secrets it opens the pull request as that App, so CI runs on it. Otherwise the run summary prints the command. Open it and merge it:

```sh
gh pr create --base main --head release/pins-v0.0.1 --fill
```

It skips this when `main` is no longer at `0.0.1`.

CI on that pull request fails when `main` builds a runtimes archive other than the one the tag published, and names its platforms. Find what changed the archive between the tag and `main` before you merge.

## 6. Publish

For a `v0.0.x` release, put the `archive_override` that users need in the notes. Step 7 says why. Take its `integrity`, `strip_prefix` and `url` from `source.json` in the draft:

```sh
gh release download v0.0.1 --pattern source.json --output -
```

Open the draft on GitHub, check the notes and files, and publish it.

Publishing starts `release-consumer.yml`. On each platform it checks the attestations of the published archives, resolves `rules_dx` in a small consumer project, and checks that `dx` prints `0.0.1`, that the tools are the prebuilt downloads, and that the Go packages driver can load a Go file of the project. The project uses the BCR once it lists the version, and until then a local registry made from the release files. To run it again:

```sh
gh workflow run release-consumer.yml -f tag=v0.0.1
```

Wait until every `consumer` job is green.

## 7. Submit to the Bazel Central Registry

Once every `consumer` job is green, the `bcr` job in `release-consumer.yml` opens a draft pull request on the BCR that adds `rules_dx` at the released version. It reads the module root from `.bcr/config.yml`. The `bcr` job skips `v0.0.*` tags, so a `v0.0.x` release ends at step 6. Bazel can't find such a version in the BCR: a project that uses it needs an `archive_override` for `rules_dx`, or a registry that lists it, in addition to the `bazel_dep` that `dx init` writes. The `bcr-ledger` job then records the pull request URL, `failed`, or `not-authorized` when the `bcr` job is skipped, in the run summary and the `bcr-ledger` artifact.

Before the first release, the owner sets up two things once:

- the repository variable `BCR_REGISTRY_FORK`, the owner's fork of the registry, for example `owner/bazel-central-registry`. While it is unset the `bcr` job is skipped.
- the repository secret `BCR_PUBLISH_TOKEN`, a classic personal access token with the `repo` and `workflow` scopes that can push to that fork.

The owner reviews the BCR pull request, waits for BCR CI, and marks it ready for review.

After the BCR pull request merges, run the consumer again. Each `consumer` job then resolves `rules_dx` from the BCR alone:

```sh
gh workflow run release-consumer.yml -f tag=v0.0.1
```

If the `bcr` job fails, fix the cause and rerun the failed jobs:

```sh
gh run rerun <run-id> --failed
```

To check the entry shape without submitting:

```sh
BCR_DRY_RUN=1 bazel run //deploy/private/release:bcr_demo
```

It submits nothing. A failure names the field that is missing or does not match the module. Without `BCR_DRY_RUN=1` it exits with an error naming the `bcr` job.

## Release order with the rule-set modules

The language directories in this repository release with `rules_dx` and need no steps of their own. A rule set that ships as its own module, such as `rules_php`, depends on `rules_dx`, and `rules_dx` depends on it. Release such a module in this order:

1. Release `rules_dx` with the steps above and wait until its BCR pull request is merged. A `v0.0.x` release has no BCR pull request, so the rule sets wait for the first release the BCR lists.
2. In the rule-set repository, set its `bazel_dep` on `rules_dx` to that release, then release the rule set to the BCR from its own `.bcr/` metadata. Its BCR presubmit builds the plain-Bazel fixture, with no `dx` CLI.
3. Once the rule set is in the BCR, the daily `dx-update.yml` run opens the floor-raise pull request. A new `0.x` minor version gets its own pull request on `dx-update/bazel--<rule set>`, such as `dx-update/bazel--rules_php`, which never auto-merges. To open it now, run the `dx-update` workflow by hand. Push changes to `<lang>/` on that branch for any rule-set API change, then merge it before the next `rules_dx` release.

Versions are `0.x` semver. A minor release may change the API before `1.0`.

While you work across both repositories you may point `rules_dx` at a local checkout of a rule set with `local_path_override`, or at an unreleased commit with `git_override`. Remove it before you tag: the `source` job fails and names the module.
