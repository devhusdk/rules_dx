# Use a remote cache

This page helps you share build outputs between your checkouts, your worktree slots, your team and CI, so nobody rebuilds what someone else already built.

## Set it up

1. Name the cache in `.bazelrc` and commit it. Put the line above the `user.bazelrc` import, so everyone can still set their own `--remote_cache` there. This example uses BuildBuddy.

   ```ini
   common --remote_cache=grpcs://remote.buildbuddy.io
   try-import %workspace%/user.bazelrc
   ```

   Then name the header that carries the key in `MODULE.bazel`:

   ```starlark
   dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
   dx.settings(cache_key_header = "x-buildbuddy-api-key")
   ```

2. Store your key once on each machine. Paste it at the prompt.

   ```sh
   (umask 077; mkdir -p ~/.config/dx/remote-cache; read -rs key; printf '%s\n' "$key" > ~/.config/dx/remote-cache/remote.buildbuddy.io)
   ```

   On Windows, write the key to `%APPDATA%\dx\remote-cache\remote.buildbuddy.io`. Or set `DX_REMOTE_CACHE_KEY` instead of writing a file.

   For a BuildBuddy cache, dx also finds a key in `BUILDBUDDY_API_KEY` or `~/.config/buildbuddy/key`. If you have one of those, skip this step.

3. Check it.

   ```sh
   dx status --all
   ```

   The `remote_cache` line shows the cache, where the key came from, whether the cache accepts it, and how many actions of the last build came from it.

Every checkout and every `dx worktree` slot on the machine now uses the cache. Each build ends with a line such as `dx: 120 actions, 4 executed, 116 cached (10 local, 6 disk, 100 remote)`.

## How dx uses it

- `build`, `test`, `coverage` and `run` use the cache.
- Bazel downloads only the outputs of the targets you asked for.
- When the cache fails or does not answer, Bazel builds on your machine. The build does not fail.
- The local disk cache stays on. Bazel uses both.
- When the cache rejects your key, dx builds on your machine and prints one line that says where the bad key is. dx tests the key each time it runs. It tests a key on `grpcs://` and `grpc://` caches only.
- A key file dx cannot read is named with the reason, so fix its permissions or remove what is in the way.
- Without a key, dx builds without the cache, also with a `--config` that names it, and prints one line that says how to fix it. With `--output=json`, both messages are a `remote_cache_off` notice whose `path` is the key file.
- When your command line sets a different `--remote_cache`, dx adds no key and leaves the cache to it.
- Plain `bazel` reads the address too, but not the key. Use `dx`, or add your own `--credential_helper` to `user.bazelrc`.
- To keep plain `bazel` off the cache, write `common:dx_remote_cache --remote_cache=<url>` in `.bazelrc` instead. dx adds `--config=dx_remote_cache` when it finds a key and nothing else sets `--remote_cache`.
- The `.dx/bazelrc` preset sets `--remote_cache_compression`, `--remote_timeout=60s`, `--remote_retries=2`, `--grpc_keepalive_time=30s`, `--jobs=256`, `--experimental_async_execution` and `--remote_max_connections=256`. With `--jobs=256`, Bazel checks up to 256 actions against the cache at once, and local actions still wait for a free CPU. To turn compression off, add `common --noremote_cache_compression` to `user.bazelrc`.

## Settings

- `common --noremote_upload_local_results` in `.bazelrc` only reads the cache, on every machine. Use it when every key is read-only.
- `DX_REMOTE_CACHE_OFF=1` turns the cache off for one run.
- `DX_REMOTE_CACHE_READ_ONLY=1` turns uploads off for one run. On a machine with a read-only key, set it in your shell profile. Otherwise Bazel warns that the account is not authorized to write to the cache. In a `dx worktree` slot uploads are off by default; `DX_REMOTE_CACHE_READ_ONLY=0` turns them on. Under `CI=true` slots keep uploading.
- dx reads the key from `DX_REMOTE_CACHE_KEY`, then `BUILDBUDDY_API_KEY`, then `~/.config/dx/remote-cache/<host>`, then `~/.config/buildbuddy/key`. The two BuildBuddy places count only for `*.buildbuddy.io`.
- Leave out `cache_key_header` for a cache that needs no key.
- A `--credential_helper` that returns a header, or a `--remote_header` with the header of `cache_key_header`, also counts as a key. dx does not test such a key. When dx turns on the cache of `dx_remote_cache` with such a key alone, it only reads the cache. Set `common --remote_upload_local_results` to upload too.

## Backends

Any cache that speaks the Remote Execution API (REAPI) works.

bazel-remote on your network, without a key:

```ini
common --remote_cache=grpc://cache.example.com:9092
```

## CI

Set `DX_REMOTE_CACHE_KEY` from a secret, such as `DX_REMOTE_CACHE_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}` in GitHub Actions.

- GitHub: see [Caches](github-ci.md#caches).
- GitLab: see the [remote cache setup](https://github.com/devhusdk/rules_dx/blob/main/examples/gitlab-ci/README.md#remote-cache).
