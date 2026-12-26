"""A consumer repository outside this module that runs the public dx launcher."""

load("//cli/prebuilt:pins.bzl", "DX_VERSION")

visibility("private")

_BUILD_BAZEL = '''genrule(
    name = "consumer_dx_probe",
    srcs = [
        "@rules_dx//cli/cli:dx",
        "@rules_dx//dx/launch:dx",
    ],
    outs = [
        "crate_help.txt",
        "public_completion.txt",
        "public_help.txt",
        "public_status.txt",
        "public_version.txt",
        "workspace/MODULE.bazel",
    ],
    cmd = """
set -eu
export BAZEL_SH=bash
public="$(execpath @rules_dx//dx/launch:dx)"
crate="$(execpath @rules_dx//cli/cli:dx)"
"$$public" --help > "$(execpath public_help.txt)"
"$$crate" --help > "$(execpath crate_help.txt)"
cmp "$(execpath public_help.txt)" "$(execpath crate_help.txt)"
echo 'module(name = "consumer", version = "0.0.0")' > "$(execpath workspace/MODULE.bazel)"
echo 'bazel_dep(name = "rules_dx", version = "@@DX_VERSION@@")' >> "$(execpath workspace/MODULE.bazel)"
ws="$$(dirname "$(execpath workspace/MODULE.bazel)")"
"$$public" status --all --workspace "$$ws" > "$(execpath public_status.txt)"
"$$public" --version > "$(execpath public_version.txt)"
"$$public" completion bash --workspace "$$ws" > "$(execpath public_completion.txt)"
""",
    target_compatible_with = select({
        "@rules_dx//core/exec:native": [],
        "//conditions:default": ["@platforms//:incompatible"],
    }),
    visibility = ["//visibility:public"],
)

genrule(
    name = "consumer_status_probe",
    srcs = ["@rules_dx//dx/launch:dx"],
    outs = [
        "status_bare.txt",
        "status_corrupt_tool.txt",
        "status_healthy.txt",
        "status_missing_tool.txt",
        "status_skew.txt",
        "status_unselected.txt",
    ],
    cmd = """
set -eu
export BAZEL_SH=bash
public="$(execpath @rules_dx//dx/launch:dx)"
out="$$(dirname "$(execpath status_healthy.txt)")"
root="$$(mktemp -d)"
trap 'rm -rf "$$root"' EXIT
link_dir() { ln -s "$$1" "$$2"; }
link_file() { ln -s "$$1" "$$2"; }
lose_tool() { rm "$$1/bazel-out/tool"; }
replace_leaf() { echo 'not the pinned tool' > "$$1"; }
case "$$(uname -s)" in
  CYGWIN*|MINGW*|MSYS*)
    root="$$(cygpath -m -l "$$root")"
    link_dir() {
      MSYS2_ARG_CONV_EXCL='*' "$$(cygpath -S)/cmd.exe" /d /c mklink /J "$$(cygpath -w "$$2")" "$$(cygpath -w "$$(dirname "$$2")/$${1%/}")" > /dev/null
    }
    link_file() { ln "$$1" "$$2"; }
    lose_tool() { rm "$$1/.cache/dx/environments/$$env/artifacts/tool"; }
    replace_leaf() { mkdir "$$1"; }
    ;;
esac
env=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
gen=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
setup=3b047baa3764c0439825877a47aabce13030571807c14b34ba597ca402021770
workspace() {
  mkdir -p "$$root/$$1"
  echo 'module(name = "consumer_status", version = "0.0.0")' > "$$root/$$1/MODULE.bazel"
  if [ -n "$$2" ]; then
    echo 'bazel_dep(name = "rules_dx", version = "'"$$2"'")' >> "$$root/$$1/MODULE.bazel"
  fi
}
select_tool() {
  ws="$$root/$$1"
  mkdir -p "$$ws/.cache/dx/environments/$$env/artifacts" "$$ws/.cache/dx/generated/$$gen" "$$ws/.cache/dx/setups/$$setup"
  link_dir "../../environments/$$env/" "$$ws/.cache/dx/setups/$$setup/environment"
  link_dir "../../generated/$$gen/" "$$ws/.cache/dx/setups/$$setup/generated"
  link_dir "$$setup" "$$ws/.cache/dx/setups/current"
  mkdir -p "$$ws/bazel-out"
  echo '#!/bin/sh' > "$$ws/bazel-out/tool"
  chmod +x "$$ws/bazel-out/tool"
  link_file "$$ws/bazel-out/tool" "$$ws/.cache/dx/environments/$$env/artifacts/tool"
  echo '{"tool":"v1"}' > "$$ws/.cache/dx/environments/$$env/values.json"
}
status() {
  set +e
  "$$public" status --output=json --all --capabilities --workspace "$$root/$$1" > "$$out/status_$$1.txt" 2> "$$root/$$1.err"
  code=$$?
  set -e
  echo "exit=$$code" >> "$$out/status_$$1.txt"
  cat "$$root/$$1.err" >> "$$out/status_$$1.txt"
  if [ "$$code" != "$$2" ]; then
    echo "dx status $$1 exited $$code, want $$2" >&2
    cat "$$out/status_$$1.txt" >&2
    exit 1
  fi
}
workspace healthy @@DX_VERSION@@
select_tool healthy
(cd "$$root/healthy" && find . | LC_ALL=C sort) > "$$root/healthy.before"
status healthy 0
(cd "$$root/healthy" && find . | LC_ALL=C sort) > "$$root/healthy.after"
cmp "$$root/healthy.before" "$$root/healthy.after"
workspace unselected @@DX_VERSION@@
status unselected 0
workspace bare ""
status bare 1
workspace skew 9.9.9
status skew 1
workspace missing_tool @@DX_VERSION@@
select_tool missing_tool
lose_tool "$$root/missing_tool"
status missing_tool 1
workspace corrupt_tool @@DX_VERSION@@
select_tool corrupt_tool
rm "$$root/corrupt_tool/.cache/dx/environments/$$env/artifacts/tool"
replace_leaf "$$root/corrupt_tool/.cache/dx/environments/$$env/artifacts/tool"
status corrupt_tool 1
""",
    target_compatible_with = select({
        "@rules_dx//core/exec:native": [],
        "//conditions:default": ["@platforms//:incompatible"],
    }),
    visibility = ["//visibility:public"],
)
'''

def _consumer_dx_repo_impl(ctx):
    """Writes the consumer repository that depends on the public dx label."""
    ctx.file("BUILD.bazel", _BUILD_BAZEL.replace("@@DX_VERSION@@", DX_VERSION))
    return ctx.repo_metadata(reproducible = True)

consumer_dx_repo = repository_rule(
    implementation = _consumer_dx_repo_impl,
)
