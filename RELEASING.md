# Releasing rules_dx

This page walks you through a release, from the version bump to the Bazel Central Registry (BCR), where Bazel downloads modules from. Do the steps in order, with your version in place of `0.0.1`.

You need `gh` logged in to `devhusdk/rules_dx` with rights to push tags, run workflows and publish releases.

## 1. Rehearse on main

The release workflow accepts the [Visual Studio Build Tools license](https://visualstudio.microsoft.com/license-terms/) for its Windows test project, dry runs included. Read it first, and run the workflow only if you accept it.

The Windows release cells run with symlinks off (`--nowindows_enable_symlinks`), Bazel's default, so they need no Developer Mode or admin rights.

A dry run builds and checks every release file without uploading:

```sh
gh workflow run release.yml --ref main -f dry_run=true
```

The run summary says `published: **no**`. Fix what it reports.

A release covers every host platform in `platforms/platforms.json` that has no `unreleased` reason. To leave more out, name them, separated by commas:

```sh
gh workflow run release.yml --ref main -f dry_run=true -f exclude_platforms=windows_arm64
```

No job runs for a platform that is left out, and no `dx` binary, tool or checksum for it is released. Pass the same value in step 5. `release-consumer.yml` reads the platforms from the published release.

## 2. Bump the version

```sh
bazel run //deploy/private/release:bump_version -- 0.0.1
```

This sets the version everywhere it is written, points the workflow and action pins at `origin/main` (or `--workflow-ref <commit>`) and refreshes `MODULE.bazel.lock`. If the reusable workflows or GitLab template at that commit differ from your checkout, it changes nothing and names the file. Merge or update, `git fetch origin main`, and run it again.

Open a pull request with the result and merge it.

## 3. Tag the release commit

Compare your local `v*` tags with GitHub's, and delete any that exist only locally with `git tag -d <tag>`. A stray tag makes tagging fail or changes the release notes.

```sh
git ls-remote --tags origin 'v*'
git tag -l 'v*'
```

Check the merged bump commit, then tag and push:

```sh
git fetch origin
git switch --detach <commit>
bazel run //deploy/private/release:bump_version -- --check
git tag v0.0.1 <commit>
git push origin v0.0.1
```

`--check`, which the release workflow runs too, fails when the reusable workflows or the GitLab template changed on `main` after the bump. The workflow also fails with `land the version bump first` when the versions don't say `0.0.1`, and when `MODULE.bazel` overrides a `bazel_dep` with `local_path_override` or `git_override`.

To retag, delete the tag, fix `main` (rerun step 2 if needed) and repeat this step:

```sh
git push origin --delete v0.0.1
git tag -d v0.0.1
```

If you already have the draft from step 4, keep it and go on with step 5.

## 4. Create the draft release

```sh
cd "$(dx worktree add release-v0.0.1 --create v0.0.1 --path-only)"
dx deploy //cli/cli:github_tag_draft
GITHUB_PUBLISH_APPROVED=1 dx deploy --apply //cli/cli:github_tag_draft
```

The first `deploy` is a dry run; check that it prints `tag: v0.0.1`. The second creates the draft with release notes and no files.

The notes list the commits since the previous `v*` tag. For the first release, write your own:

```sh
gh release edit v0.0.1 --notes-file <file>
```

## 5. Build and upload the release files

Run from the tag, or the files are not attested:

```sh
gh workflow run release.yml --ref v0.0.1
```

It rebuilds every prebuilt tool to check it against `cli/prebuilt/prebuilt.json`, then uploads:

- To the draft: the source and docs archives, their attestations and `source.json`.
- To release `v0.0.1` of `devhusdk/rules_dx_prebuilts`: the `dx` binaries and tools for each platform, with their checksums and attestations. This release is public at once, and a new run replaces it until you publish the draft. The update App needs write access to that repository, and immutable releases must be off there.

If it fails, fix the cause and run it again:

- No draft for the tag: go back to step 4.
- The tag doesn't point at the commit being released: retag.
- The draft holds an unlisted file, or a different file under the same name: delete it from the draft.
- A rebuilt tool differs from its pin: fix the recipe, or re-pin on a branch with `gh workflow run prebuilt.yml --ref main -f branch=<branch>` and merge it.

Then the `pins` job checks the pins inside the release archive against the attested checksums. `main` keeps `PINS = {}`, so a `git_override` of `rules_dx` builds `dx` from source.

## 6. Publish

Check the notes and files of the draft on GitHub and publish it. That starts `release-consumer.yml`, which checks the published release from a small consumer project on each platform. Wait until every `consumer` job is green. To run it again:

```sh
gh workflow run release-consumer.yml -f tag=v0.0.1
```

## 7. Submit to the Bazel Central Registry

A `v0.0.x` release ends at step 6: `dx init` writes an `archive_override` from its `source.json`. For others, the `bcr` job opens a draft pull request on the BCR once the `consumer` jobs pass. Review it, wait for BCR CI and mark it ready.

Set these up once, before the first release:

- The repository variable `BCR_REGISTRY_FORK`, your fork of the registry, such as `owner/bazel-central-registry`. Without it the `bcr` job is skipped.
- The repository secret `BCR_PUBLISH_TOKEN`, a classic token with `repo` and `workflow` scopes that can push to the fork.

After the BCR pull request merges, run the consumer again, which now resolves from the BCR alone:

```sh
gh workflow run release-consumer.yml -f tag=v0.0.1
```

If the `bcr` job fails, fix the cause and run `gh run rerun <run-id> --failed`. To check the registry entry without submitting:

```sh
BCR_DRY_RUN=1 bazel run //deploy/private/release:bcr_demo
```

## Release order with rule-set modules

The language directories here release with `rules_dx`. A rule set that ships as its own module, such as `rules_php`, depends on `rules_dx` and the other way round, so:

1. Release `rules_dx` and wait for its BCR pull request to merge. A `v0.0.x` release has none, so rule sets wait for the first release the BCR lists.
2. In the rule-set repository, set its `bazel_dep` on `rules_dx` to that release, and release it to the BCR from its own `.bcr/`.
3. The daily `dx-update.yml` run then opens the floor-raise pull request (or run it by hand). A new `0.x` minor gets its own branch, such as `dx-update/bazel--rules_php`, which never auto-merges. Push any `<lang>/` changes there and merge it before the next `rules_dx` release.

Versions are `0.x` semver, and a minor release may change the API before `1.0`.

While working across both repositories you can use `local_path_override` or `git_override`. Remove them before you tag.
