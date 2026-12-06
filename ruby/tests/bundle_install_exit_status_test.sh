#!/bin/sh
# The bundle install script has no `set -e`, so its exit status must come from the install and the
# binstubs step, not from the cleanup that removes build logs. A failed install must fail the action,
# otherwise a half-installed tree is cached.
set -u
template="$TEST_SRCDIR/$TEMPLATE"
work="$TEST_TMPDIR/work"

# render INSTALL_COMMAND BINSTUBS_COMMAND: runs the template with those two commands and returns its status.
render() {
  rm -rf "$work" && mkdir -p "$work/bundle" || exit 1
  sed \
    -e 's|{env}||' \
    -e 's|{bundle_path}|bundle|g' \
    -e 's|{reproducible_paths}|reproducible_paths.rb|' \
    -e "s|{ruby_path} {bundler_exe}|$1|" \
    -e 's|{extra_args}||' \
    -e "s|{binstubs_cmd}|$2|" \
    "$template" >"$work/install.sh"
  (cd "$work" && sh install.sh)
}

fail() { echo "FAIL: $*" >&2; exit 1; }

render true true || fail "a successful install exited $?"
render false true && fail "a failed install exited 0"
render true false && fail "failed binstubs exited 0"

render true true
mkdir -p "$work/bundle/gem" && : >"$work/bundle/gem/gem_make.out"
(cd "$work" && sh install.sh) || fail "rerun failed"
test ! -e "$work/bundle/gem/gem_make.out" || fail "gem_make.out was kept"
