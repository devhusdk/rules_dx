# Use a remote cache

This page helps you share build outputs between your checkouts, your worktree slots, your team and CI, so nobody rebuilds what someone else already built.

## Set it up

1. Name the cache in `dx.toml` and commit it. This example uses BuildBuddy.

   ```toml
   [cache]
   remote = "grpcs://remote.buildbuddy.io"
   header = "x-buildbuddy-api-key"
   ```

2. Store your key once on each machine. Paste it at the prompt.

   ```sh
   (umask 077; mkdir -p ~/.config/dx/remote-cache; read -rs key; printf '%s\n' "$key" > ~/.config/dx/remote-cache/remote.buildbuddy.io)
   ```

   On Windows, write the key to `%APPDATA%\dx\remote-cache\remote.buildbuddy.io`. Or set `DX_REMOTE_CACHE_KEY` instead of writing a file.

   For a BuildBuddy cache, dx also finds a key in `BUILDBUDDY_API_KEY` or `~/.config/buildbuddy/key`. If you have one of those, skip this step.

3. Check it.

   ```sh
   dx status
   ```

   The `remote_cache` line shows the cache, where the key came from, whether the cache answers, and how many actions of the last build came from it.

Every checkout and every `dx worktree` slot on the machine now uses the cache. Each build ends with a line such as `dx: 120 actions, 4 executed, 116 cached (10 local, 6 disk, 100 remote)`.

## How dx uses it

- dx adds the cache to `build`, `test`, `coverage` and `run`.
- Bazel downloads only the outputs of the targets you asked for.
- When the cache fails or does not answer, Bazel builds on your machine. The build does not fail.
- The local disk cache stays on. Bazel uses both.
- Without a key, dx builds without the cache and prints one line that says how to fix it. With `--output=json`, the same message is a `remote_cache_off` notice whose `path` is the key file.
- When a `.bazelrc` line or your command line sets a different `--remote_cache`, dx leaves the cache to it.
- The `.dx/bazelrc` preset sets `--remote_cache_compression`, `--remote_timeout=60s`, `--remote_retries=2`, `--grpc_keepalive_time=30s`, `--jobs=256`, `--experimental_async_execution`, `--remote_max_connections=256` and `--experimental_remote_cache_recheck_after=30s`. With `--jobs=256`, Bazel checks up to 256 actions against the cache at once, and local actions still wait for a free CPU. If an action is still waiting 30 seconds after it missed the cache, Bazel checks the cache once more right before the action runs, because another machine may have uploaded the result by then. To turn that second check off, add `common --experimental_remote_cache_recheck_after=0` to `user.bazelrc`. To turn compression off, add `common --noremote_cache_compression` to `user.bazelrc`.

## Settings

- `upload = false` in `[cache]` only reads the cache. Use it with a read-only key.
- `DX_REMOTE_CACHE=off` turns the cache off for one run.
- `DX_REMOTE_CACHE_READ_ONLY=1` turns uploads off for one run. In a `dx worktree` slot uploads are off by default; `DX_REMOTE_CACHE_READ_ONLY=0` turns them on. Under `CI=true` slots keep uploading.
- dx reads the key from `DX_REMOTE_CACHE_KEY`, then `BUILDBUDDY_API_KEY`, then `~/.config/dx/remote-cache/<host>`, then `~/.config/buildbuddy/key`. The two BuildBuddy places count only for `*.buildbuddy.io`.
- Leave out `header` for a cache that needs no key.

See [`[cache]`](cli/commands/config.md#dxtoml-cache) for every key.

## Backends

Any cache that speaks the Remote Execution API (REAPI) works.

bazel-remote on your network, without a key:

```toml
[cache]
remote = "grpc://cache.example.com:9092"
```

## CI

Set `DX_REMOTE_CACHE_KEY` from a secret, such as `DX_REMOTE_CACHE_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}` in GitHub Actions.

- GitHub: see [Caches](github-ci.md#caches).
- GitLab: see the [remote cache setup](https://github.com/devhusdk/rules_dx/blob/main/examples/gitlab-ci/README.md#remote-cache).
