# Prebuilt release design

This page fixes how the builds of `prebuilt-builds.md` are published and pinned. `prebuilt-rebuilds.md` covers a run that names tools and the full rebuilds.

## Changing an input

- A pull request that changes an input of a prebuilt archive, such as a patch or a toolchain version, runs `prebuilt.yml` on its own branch and merges the input and its pins together.
- `preflight` fails before any build when `main` changed an input of an archive the run would build. Merge `main` into the branch and dispatch again.

## Releases

The releases live in `devhusdk/rules_dx_prebuilts`, so the version releases of `rules_dx` stay a short list. `.github/workflows/prebuilt.yml` builds the recipes of a branch, publishes their assets there and pushes the pins to the branch: `gh workflow run prebuilt.yml --ref main -f branch=<branch>`. The run uses the workflow of `main`, and `//tools/prebuilt:release` does each step.

- `resolve` turns the branch into one commit, which every later job uses. It refuses a run on another ref than `main`, and `main` as the branch: pins reach `main` through a pull request. It reads the name of the release repository from `urls` in `main`'s `cli/prebuilt/prebuilt.json`.
- `app` stops the run before any build when the update App cannot write the prebuilt repository. The error tells a wrong key, a missing installation and a missing permission apart and names the page and setting for each.
- `build` runs the branch's code: two jobs on every CI host each build the host's recipes with `build.sh` and stage their assets.
- `gather` runs `release plan` of the branch, built without the remote cache. It compares both builds of every file. It refuses the assets when a tool lacks one or its `.SOURCE` has an `unlicensed` line. The plan names each asset's tool, platform and release, `prebuilt-<tool>-<digest>` from the sha256 of each asset, and lists the sha256 of every file.
- `check` runs only code of `main`, built without the remote cache, and holds no secret. `release check` compares both builds again, checks the plan against the files and lists the sha256 of every file as it computed them.
- `attest` signs the sha256 of every file that `check` listed, sources and licence texts included, in two attestations stored in `rules_dx`: the build provenance, which names the workflow run on `main`, and one of type `https://github.com/devhusdk/rules_dx/prebuilt-source/v1` with the branch and the commit that were built. It checks out nothing and runs before `publish`. It takes the list by the artifact ID that `check` returned, so an artifact that branch code uploads cannot replace it. A signature proves that both build jobs of this run, which run the code of that commit, handed over the same bytes. It does not prove that the commit was reviewed or what its code did to make them.
- `landing` runs `tools/prebuilt/landing.sh` of `main` and holds no secret. It merges the branch into the present `main` in a new worktree and builds `//tools/prebuilt:archive_inputs` there, the key of each prebuilt archive once the branch is merged. A conflict fails the job: merge `main` into the branch, then re-run the failed jobs, or dispatch again when `prebuilt.json` changed since the build. The error names which.
- `publish` is the only job that writes releases and pins. It runs only code of `main`, built without the remote cache that branch jobs can write, and it treats the plan and the assets as untrusted: `release publish` compares both builds again, since the branch can change the comparison that `gather` runs, computes every hash and release name again and stops at the first difference. It also takes the list that `attest` signed, by the same artifact ID, and refuses a file that the list lacks or names with another sha256, and a list that names a file it lacks, so it uploads no unsigned file.
  - A public release never changes. When it holds the built bytes, nothing happens. A different binary, or a missing file, fails the run before anything is created. A different source or licence bundle is kept and reported.
  - A missing release is created as a draft with all its files and becomes public only when GitHub reports the expected digest of each. A run that stops halfway leaves whole public releases and at most a draft, which the next run replaces. When GitHub limits the writes and names a time, the tool waits that long, 30 minutes in all, and sends the same request again. Any other refusal ends the run.
  - `release pin` then writes the pins on top of the branch, which may have moved since, with the update App token, so the push starts CI. If the branch changed the pins in the meantime, the job fails and pushes nothing: dispatch again. An archive built from another key than `landing` computed, or one that `landing` does not list, keeps the pin it has, and the job warns about it, because either branch can change the archives while the run builds. An archive without a key that `landing` lists with one fails the job.
- Every job that downloads the two sets names the artifact of each host and build, never a wildcard: branch code runs in the build jobs and could upload another artifact that replaces files of a set. A set that lacks files stops `release plan`, `release check`, `release publish` and `release pin`.
- One `publish` runs at a time and one waits. GitHub cancels the waiting one when a third arrives: re-run that job, the builds stay.
- Only `app`, `publish`, the cleanup and the `binaries` job of `release.yml` name the App secrets, in the `update-app` environment. `binaries` runs only the scripts of the release tag. No job that runs a prebuilt branch's code does.
- Pins name public files only, so a pull request, `main` and a consumer download the same bytes from the same URL without a token.
- A pull request that changes `prebuilt.json` runs `.github/workflows/prebuilt-pins.yml`: `release attested` downloads every changed pin without a login, compares its sha256 and verifies its provenance, with read permissions only. A user runs the same check; `dx` does not verify at run time, because the pin already fixes the bytes:

  ```sh
  gh attestation verify <file> --repo devhusdk/rules_dx \
    --signer-workflow devhusdk/rules_dx/.github/workflows/prebuilt.yml \
    --source-ref refs/heads/main --deny-self-hosted-runners
  ```

  `--source-ref` rejects a signature that an edited workflow made on another branch. Add `--predicate-type https://github.com/devhusdk/rules_dx/prebuilt-source/v1 --format json` to read the commit that was built.

- A file is public before `main` pins it, so a branch that is never merged leaves releases behind. `.github/workflows/prebuilt-clean.yml` lists the ones that are older than 30 days and that `main`, a tag, a branch and an open pull request never pinned, in any file of any commit. It deletes them only when dispatched with `-f delete=true`. A shallow clone, a failed query or a history without the present pins ends the run before the first delete. Right before each deletion it reads the pins and the open pull requests again, and it stops while a run of `prebuilt.yml` has not finished. It takes no concurrency group of `publish`, because a run that joins a group cancels the one that waits in it.
