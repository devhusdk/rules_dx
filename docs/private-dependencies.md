# Private dependencies

This page helps you lock and build dependencies from a private registry or
server that needs a login.

## Add the login to `~/.netrc`

```text
machine packages.example.com login robot password <token>
```

`dx update --apply` sends it when it locks. At build time, Bazel's
`http_archive` and `http_file` send it, and so do the package downloads that
rules_dx does from your lock. To keep the file elsewhere, set `NETRC` to its
path. On Windows, the file is `%USERPROFILE%\.netrc`.

## Where a login goes

- Only to the host named by `machine`, and only over HTTPS. A `default` entry
  is not used.
- Lock tools drop it on every redirect.
- A rewrite in your [downloader config](proxy-and-ca.md#bazel) changes the host,
  so name the host after the rewrite.

When a lock fails with HTTP 401, 403 or a GitHub 404, the error names the host
that needs a login.

## Tools with their own login

`dx update` runs Cargo, uv, pnpm and Go for their locks. Set up their logins as
their own documentation says.

## Use a Bazel credential helper

Set the helper in your bazelrc, as you do for Bazel:

```text
common --credential_helper=packages.example.com=%workspace%/tools/helper.sh
```

Bazel runs it for its own downloads, and `dx update` runs it when it locks. The
host rules are Bazel's: `host`, `*.domain`, or no host for every host. A helper
that matches a host replaces `~/.netrc` for that host. A helper that fails stops
the download.
