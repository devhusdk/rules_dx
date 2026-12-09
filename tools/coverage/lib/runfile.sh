#!/usr/bin/env bash
runfile() {
  local root=${RUNFILES_DIR:-${TEST_SRCDIR:-}}
  if [[ -n "${root}" ]] && [[ -e "${root}/$1" ]]; then
    printf '%s\n' "${root}/$1"
  elif [[ -n "${RUNFILES_MANIFEST_FILE:-}" ]]; then
    DX_RUNFILE_KEY=$1 awk '
      function unescape(text,   out, i, c) {
        for (i = 1; i <= length(text); i++) {
          c = substr(text, i, 1)
          if (c == "\\") {
            c = substr(text, ++i, 1)
            c = c == "s" ? " " : c == "n" ? "\n" : c == "b" ? "\\" : "\\" c
          }
          out = out c
        }
        return out
      }
      BEGIN {
        key = ENVIRON["DX_RUNFILE_KEY"]
        for (i = 1; i <= length(key); i++) {
          c = substr(key, i, 1)
          escaped = escaped (c == "\\" ? "\\b" : c == " " ? "\\s" : c == "\n" ? "\\n" : c)
        }
        plain = key " "
        spaced = " " escaped " "
      }
      index($0, plain) == 1 { print substr($0, length(plain) + 1); exit }
      index($0, spaced) == 1 { print unescape(substr($0, length(spaced) + 1)); exit }
    ' "${RUNFILES_MANIFEST_FILE}"
  fi
}

dx_coverage_passthrough() {
  if [[ -z "${COVERAGE_DIR:-}" ]]; then
    exec "$@"
  fi
}
