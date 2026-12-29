# Use a remote cache

This page helps you share build outputs between checkouts, worktrees, your team
and CI, so nobody rebuilds what someone else already built.

## Set it up

1. Add the cache to `.bazelrc` and commit it, above the `user.bazelrc` import
   so each person can override it. Any cache that speaks the Remote Execution
   API works; this is BuildBuddy:

   ```ini
   common --remote_cache=grpcs://remote.buildbuddy.io
   try-import %workspace%/user.bazelrc
   ```

   Name the header that carries the key in `MODULE.bazel`. Leave this out for a
   cache without a key, such as your own bazel-remote
   (`grpc://cache.example.com:9092`):

   ```starlark
   dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
   dx.settings(cache_key_header = "x-buildbuddy-api-key")
   ```

2. Store your key once per machine. Paste it at the prompt:

   ```sh
   (umask 077; mkdir -p ~/.config/dx/remote-cache; read -rs key; printf '%s\n' "$key" > ~/.config/dx/remote-cache/remote.buildbuddy.io)
   ```

   On Windows the file is `%APPDATA%\dx\remote-cache\remote.buildbuddy.io`.
   `DX_REMOTE_CACHE_KEY` works instead of a file. dx uses the first key it
   finds, in this order:

   1. `DX_REMOTE_CACHE_KEY`
   2. `BUILDBUDDY_API_KEY` (BuildBuddy only)
   3. `~/.config/dx/remote-cache/<host>`
   4. `~/.config/buildbuddy/key` (BuildBuddy only)
   5. a `--remote_header` for your key header, or a `--credential_helper`, in
      your rc files

3. Check it:

   ```sh
   dx status --all
   ```

   The `remote_cache` line shows the cache, where the key came from, whether it
   is accepted, and the last build's hits.

Every checkout and `dx worktree` slot on the machine now uses the cache.

## How dx uses it

- `build`, `test`, `coverage` and `run` use the cache, together with the local
  disk cache. Bazel downloads only the outputs you asked for.
- A cache that fails or doesn't answer never fails the build.
- Without a key, or with a rejected or unreadable one, dx builds without the
  cache and prints one line that says how to fix it (with `--output=json`, a
  `remote_cache_off` notice).
- If your command line sets another `--remote_cache`, dx leaves it alone.
- Plain `bazel` reads the address but not the key. Add your own
  `--credential_helper` to `user.bazelrc`, or keep plain `bazel` off the cache
  by writing `common:dx_remote_cache --remote_cache=<url>` in `.bazelrc`
  instead.

## Settings

- `DX_REMOTE_CACHE_OFF=1` turns the cache off for one run.
- `DX_REMOTE_CACHE_READ_ONLY=1` stops uploads. Set it in your shell profile if
  your key is read-only. It is the default in `dx worktree` slots outside CI;
  `0` turns uploads on.
- `common --noremote_upload_local_results` in `.bazelrc` makes everyone
  read-only.
- A `--credential_helper`, or a `--remote_header` for your key header, also
  counts as a key. With one and the `dx_remote_cache` config, dx only reads
  unless you set `common --remote_upload_local_results`.
- To turn compression off, add `common --noremote_cache_compression` to
  `user.bazelrc`.

## CI

Set `DX_REMOTE_CACHE_KEY` from a secret, such as
`DX_REMOTE_CACHE_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}`. See
[Caches](github-ci.md#caches) for GitHub and the
[GitLab example](https://github.com/devhusdk/rules_dx/blob/main/examples/gitlab-ci/README.md#remote-cache).
