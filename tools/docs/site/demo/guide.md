# Quickstart Guide

Build and check the demo docs site.

## Steps

1. Render the fixture crate's API and the prose into a site:

   ```sh
   bazel build //tools/docs/site:demo_site
   ```

2. Run the site unit checks:

   ```sh
   bazel test //tools/docs/site:site_unit
   ```
