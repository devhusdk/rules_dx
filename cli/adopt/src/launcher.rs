use std::path::Path;

use super::AdoptError;
use crate::scaffold::Applied;

pub const LAUNCHER_SH_REL: &str = "tools/dx";

pub const LAUNCHER_CMD_REL: &str = "tools/dx.cmd";

/// The wrapper Bazelisk runs instead of Bazel on Linux and macOS.
pub const BAZEL_WRAPPER_SH_REL: &str = "tools/bazel";

/// The wrapper Bazelisk runs instead of Bazel on Windows.
pub const BAZEL_WRAPPER_BAT_REL: &str = "tools/bazel.bat";

/// Every file `sync` writes, in order.
const LAUNCHERS: [&str; 4] = [
    LAUNCHER_SH_REL,
    LAUNCHER_CMD_REL,
    BAZEL_WRAPPER_SH_REL,
    BAZEL_WRAPPER_BAT_REL,
];

const BAZEL_WRAPPER_SH: &str = include_str!("../templates/bazel");

/// The pinned Bazelisk version and per-platform sha256 values, as `KEY=value` lines.
const BAZELISK_PIN: &str = include_str!("../../../tools/bazelisk/pin.env");

const BAZEL_WRAPPER_BAT: &str = include_str!("../templates/bazel.bat");

/// Release assets the launchers can download, one sha256 pin each.
pub const RELEASE_ASSETS: [&str; 6] = [
    "dx-linux-x86_64",
    "dx-linux-arm64",
    "dx-macos-arm64",
    "dx-macos-x86_64",
    "dx-windows-x86_64",
    "dx-windows-arm64",
];

/// The sha256 of each release asset, stored in `.dx/pins`.
/// An empty pin means "no verified hash": the launcher refuses to download.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LauncherPins {
    sha256: [String; 6],
}

impl LauncherPins {
    /// All-empty pins, for a version that has no release yet.
    #[must_use]
    pub fn unreleased() -> Self {
        Self::default()
    }

    /// The pin for `asset`, or `None` when `asset` is not a release asset.
    pub fn get(&self, asset: &str) -> Option<&str> {
        RELEASE_ASSETS
            .iter()
            .position(|known| *known == asset)
            .and_then(|i| self.sha256.get(i))
            .map(String::as_str)
    }

    /// Parses a `dx-sha256sums.txt` manifest: exactly one `<hash>  <asset>`
    /// line per release asset, hash as 64 lowercase hex, nothing else.
    pub fn from_sha256sums(text: &str) -> Result<Self, AdoptError> {
        let mut pins = Self::default();
        let mut seen_archives = std::collections::BTreeSet::new();
        for line in text.lines() {
            let Some((hash, asset)) = line.split_once("  ") else {
                return Err(pins_error(format!("bad manifest line {line:?}")));
            };
            if hash.is_empty() || !valid_pin(hash) {
                return Err(pins_error(format!("{asset} hash is not 64 lowercase hex")));
            }
            let packaged = |name: &str| {
                RELEASE_ASSETS.iter().any(|known| {
                    name == archive_name(known) || symbols_name(known).as_deref() == Some(name)
                })
            };
            let archive = packaged(asset);
            let sbom = asset.strip_suffix(".spdx.json").is_some_and(packaged);
            if archive || sbom {
                if !seen_archives.insert(asset.to_owned()) {
                    return Err(pins_error(format!("{asset} is listed twice")));
                }
                continue;
            }
            let Some(slot) = RELEASE_ASSETS
                .iter()
                .position(|known| *known == asset)
                .and_then(|i| pins.sha256.get_mut(i))
            else {
                return Err(pins_error(format!("unknown asset {asset:?}")));
            };
            if !slot.is_empty() {
                return Err(pins_error(format!("{asset} is listed twice")));
            }
            hash.clone_into(slot);
        }
        if let Some((asset, _)) = RELEASE_ASSETS
            .iter()
            .zip(&pins.sha256)
            .find(|(_, pin)| pin.is_empty())
        {
            return Err(pins_error(format!("{asset} is missing")));
        }
        Ok(pins)
    }

    /// Parses `.dx/pins`: `<version> <sha256> <asset>` lines for one version, any
    /// asset may be absent. A bare `<version>` line carries no hash.
    pub fn from_pin_lines<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Self, AdoptError> {
        let mut pins = Self::default();
        let mut version = None;
        for line in lines {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let (line_version, hash, asset) = match fields.as_slice() {
                [] => continue,
                [version] => (*version, None, None),
                [version, hash, asset] => (*version, Some(*hash), Some(*asset)),
                _ => return Err(pins_error(format!("bad pin line {line:?}"))),
            };
            if *version.get_or_insert(line_version) != line_version {
                return Err(pins_error("pins list more than one version".to_owned()));
            }
            let (Some(hash), Some(asset)) = (hash, asset) else {
                continue;
            };
            let Some(slot) = RELEASE_ASSETS
                .iter()
                .position(|known| *known == asset)
                .and_then(|i| pins.sha256.get_mut(i))
            else {
                return Err(pins_error(format!("unknown asset {asset:?}")));
            };
            if hash.is_empty() || !valid_pin(hash) {
                return Err(pins_error(format!("{asset} hash is not 64 lowercase hex")));
            }
            if !slot.is_empty() {
                return Err(pins_error(format!("{asset} is listed twice")));
            }
            hash.clone_into(slot);
        }
        Ok(pins)
    }

    /// One `<version> <sha256> <asset>` line per non-empty pin, in `RELEASE_ASSETS`
    /// order; a bare `<version>` line when there is no pin.
    #[must_use]
    pub fn to_lines(&self, version: &str) -> String {
        let lines: String = RELEASE_ASSETS
            .iter()
            .zip(&self.sha256)
            .filter(|(_, pin)| !pin.is_empty())
            .map(|(asset, pin)| format!("{version} {pin} {asset}\n"))
            .collect();
        if lines.is_empty() {
            format!("{version}\n")
        } else {
            lines
        }
    }
}

/// The sha256 pins for dx `version`'s release assets.
///
/// Read from the `cli/prebuilt/pins.bzl` in the running binary's runfiles, which under
/// `bazel run` is the resolved module's copy, then from the embedded copy. A release binary is built from the
/// tag, where the embedded pins are empty, so it falls back to the `dx-sha256sums.txt`
/// that sits next to the running executable. Unreleased (empty) when neither has pins.
pub fn release_pins(version: &str) -> Result<LauncherPins, AdoptError> {
    if let Some(text) = runfiles_pins_bzl() {
        let pins = pins_from_bzl(&text, version)?;
        if pins != LauncherPins::unreleased() {
            return Ok(pins);
        }
    }
    let embedded = pins_from_bzl(include_str!("../../prebuilt/pins.bzl"), version)?;
    if embedded != LauncherPins::unreleased() {
        return Ok(embedded);
    }
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    else {
        return Ok(embedded);
    };
    pins_from_manifest_dir(&dir)
}

fn runfiles_pins_bzl() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let runfiles = dx_path::Resolver::for_binary(&exe).ok()?;
    ["rules_dx", "_main"]
        .iter()
        .find_map(|repo| {
            runfiles
                .lookup(&format!("{repo}/cli/prebuilt/pins.bzl"))
                .ok()
        })
        .and_then(|path| std::fs::read_to_string(path).ok())
}

/// Pins from `dir/dx-sha256sums.txt`; unreleased when the file is absent.
pub fn pins_from_manifest_dir(dir: &Path) -> Result<LauncherPins, AdoptError> {
    match std::fs::read_to_string(dir.join("dx-sha256sums.txt")) {
        Ok(text) => LauncherPins::from_sha256sums(&text).map_err(|e| {
            pins_error(format!(
                "{}: {e}; writing .dx/pins without hashes",
                dir.join("dx-sha256sums.txt").display()
            ))
        }),
        Err(_) => Ok(LauncherPins::unreleased()),
    }
}

/// Reads the `"dx"` entry of `PINS` in a schema 1 `pins.bzl`, which fill_pins writes as
/// one `"<os>_<cpu>": "<sha256>",` line per platform; the asset is `dx-<os>-<cpu>`.
fn pins_from_bzl(text: &str, version: &str) -> Result<LauncherPins, AdoptError> {
    let mut pinned_version = None;
    let mut pins = LauncherPins::default();
    let mut in_pins = false;
    let mut in_dx = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("DX_VERSION") {
            pinned_version = quoted(rest.trim_start().strip_prefix('=').unwrap_or(""));
        } else if line.starts_with("PINS = {") {
            in_pins = !line.ends_with('}');
        } else if in_pins && line == "}" {
            in_pins = false;
        } else if in_pins && line == "\"dx\": {" {
            in_dx = true;
        } else if in_dx && line.starts_with('}') {
            in_dx = false;
        } else if in_dx {
            let Some((key, hash)) = line.split_once(':') else {
                return Err(pins_error(format!("bad pins.bzl line {line:?}")));
            };
            let (Some(key), Some(hash)) = (quoted(key), quoted(hash.trim_end_matches(','))) else {
                return Err(pins_error(format!("bad pins.bzl line {line:?}")));
            };
            let asset = format!("dx-{}", key.replacen('_', "-", 1));
            let Some(slot) = RELEASE_ASSETS
                .iter()
                .position(|known| *known == asset)
                .and_then(|i| pins.sha256.get_mut(i))
            else {
                return Err(pins_error(format!("unknown dx platform {key:?}")));
            };
            if !valid_pin(hash) {
                return Err(pins_error(format!("{asset} hash is not 64 lowercase hex")));
            }
            hash.clone_into(slot);
        }
    }
    if pinned_version != Some(version) || pins.sha256.iter().any(String::is_empty) {
        return Ok(LauncherPins::unreleased());
    }
    Ok(pins)
}

fn quoted(text: &str) -> Option<&str> {
    text.trim().strip_prefix('"')?.strip_suffix('"')
}

/// The archive asset name for a raw release asset: `.zip` on Windows, `.tar.gz` elsewhere.
fn archive_name(raw: &str) -> String {
    let suffix = if raw.contains("windows") {
        ".zip"
    } else {
        ".tar.gz"
    };
    format!("{raw}{suffix}")
}

/// The debug symbols asset for a raw release asset: `<raw>-pdb.zip` on Windows, none elsewhere.
fn symbols_name(raw: &str) -> Option<String> {
    raw.contains("windows").then(|| format!("{raw}-pdb.zip"))
}

fn valid_pin(pin: &str) -> bool {
    pin.is_empty()
        || (pin.len() == 64 && pin.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

fn pins_error(detail: String) -> AdoptError {
    AdoptError::LauncherPins { detail }
}

const LAUNCHER_SH: &str = r#"#!/bin/sh
set -eu
DX_PINS=.dx/pins
fail() {
  echo "dx: $1" >&2
  echo "dx: run it through Bazel instead: bazel run @rules_dx//dx/launch:dx -- <your arguments>" >&2
  exit 1
}
via_bazel() {
  echo "dx: $1, building from source through Bazel" >&2
  shift
  ensure_bazel
  exec bazel run @rules_dx//dx/launch:dx -- "$@"
}
fetch() {
  if command -v curl > /dev/null 2>&1; then
    curl -fsSL --connect-timeout 20 --speed-limit 1024 --speed-time 30 --retry 3 -o "$2" "$1"
  elif command -v wget > /dev/null 2>&1; then
    wget -q --timeout=30 --tries=3 -O "$2" "$1"
  else
    return 1
  fi
}
sha256_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum > /dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d' ' -f1
  else
    return 1
  fi
}
@BAZELISK_PIN@
root=$(CDPATH="" cd -- "$(dirname -- "$0")/.." && pwd)
os=
exe=
case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  MINGW* | MSYS* | CYGWIN*)
    os=windows
    exe=.exe
    MSYS2_ARG_CONV_EXCL='*'
    export MSYS2_ARG_CONV_EXCL
    ;;
esac
# Says whether $1 is rooted, so it does not move with the current directory.
rooted() {
  case "$1" in
    /*) return 0 ;;
  esac
  [ "$os" = windows ] || return 1
  case "$1" in
    \\* | [A-Za-z]:/* | [A-Za-z]:\\*) return 0 ;;
  esac
  return 1
}
# The XDG spec says to skip a relative XDG_CACHE_HOME; it would give each cwd its own cache.
find_cache() {
  if [ -n "${DX_CACHE_DIR:-}" ]; then
    rooted "$DX_CACHE_DIR" || fail "DX_CACHE_DIR must be an absolute path, got '$DX_CACHE_DIR'"
    cache="$DX_CACHE_DIR"
  elif [ -n "${XDG_CACHE_HOME:-}" ] && rooted "$XDG_CACHE_HOME"; then
    cache="$XDG_CACHE_HOME/dx"
  elif [ "$os" = windows ]; then
    [ -n "${USERPROFILE:-}" ] || fail "USERPROFILE is not set"
    cache="$USERPROFILE/.cache/dx"
  else
    [ -n "${HOME:-}" ] || fail "HOME is not set"
    cache="$HOME/.cache/dx"
  fi
  if [ "$os" = windows ]; then
    cache=$(cygpath -u "$cache")
  fi
}
# Puts the pinned Bazelisk on PATH as bazel when there is no bazel, fetching it into the cache the first time.
ensure_bazel() {
  ! command -v bazel > /dev/null 2>&1 || return 0
  case "$os-$(uname -m)" in
    linux-x86_64) bz=linux-amd64 bz_sum=$BAZELISK_SHA256_LINUX_AMD64 ;;
    linux-aarch64 | linux-arm64) bz=linux-arm64 bz_sum=$BAZELISK_SHA256_LINUX_ARM64 ;;
    macos-x86_64) bz=darwin-amd64 bz_sum=$BAZELISK_SHA256_DARWIN_AMD64 ;;
    macos-arm64 | macos-aarch64) bz=darwin-arm64 bz_sum=$BAZELISK_SHA256_DARWIN_ARM64 ;;
    windows-x86_64) bz=windows-amd64.exe bz_sum=$BAZELISK_SHA256_WINDOWS_AMD64 ;;
    windows-aarch64 | windows-arm64) bz=windows-arm64.exe bz_sum=$BAZELISK_SHA256_WINDOWS_ARM64 ;;
    *) return 0 ;;
  esac
  [ -n "${cache:-}" ] || find_cache
  bz_dir="$cache/bazelisk/$BAZELISK_VERSION"
  if [ ! -x "$bz_dir/bazel$exe" ]; then
    echo "dx: bazel is not on PATH; fetching Bazelisk $BAZELISK_VERSION to $bz_dir" >&2
    bz_tmp="$bz_dir/.bazel.$$"
    mkdir -p "$bz_dir"
    if ! fetch "https://github.com/bazelbuild/bazelisk/releases/download/v$BAZELISK_VERSION/bazelisk-$bz" "$bz_tmp"; then
      rm -f "$bz_tmp"
      echo "dx: cannot download Bazelisk from github.com; allow it in the network settings or put bazel on PATH" >&2
      return 0
    fi
    bz_got=$(sha256_of "$bz_tmp") || bz_got=
    if [ "$bz_got" != "$bz_sum" ]; then
      rm -f "$bz_tmp"
      echo "dx: the Bazelisk download does not match its pinned sha256; not using it" >&2
      return 0
    fi
    chmod +x "$bz_tmp"
    mv -f "$bz_tmp" "$bz_dir/bazel$exe" || rm -f "$bz_tmp"
  fi
  PATH="$bz_dir:$PATH"
  BAZELISK_BASE_URL=${BAZELISK_BASE_URL:-https://github.com/bazelbuild/bazel/releases/download}
  export PATH BAZELISK_BASE_URL
}
# Hand off to the launcher of the checkout we are run from (a worktree slot or
# another checkout of the same git repo), so that checkout's pin applies.
# `worktree hook` never hands off: hooks belong to the dx that wrote them.
if [ "${1:-}" != worktree ] || [ "${2:-}" != hook ]; then
  here=$(pwd -P) || here=
  while [ -n "$here" ]; do
    if [ -x "$here/tools/dx" ] && [ -f "$here/.dx/pins" ]; then
      break
    fi
    if [ "$here" = / ]; then
      here=
    else
      here=$(dirname -- "$here")
    fi
  done
  me=$(CDPATH="" cd -P -- "$root" && pwd -P) || me=
  if [ -n "$here" ] && [ "$here" != "$me" ] && command -v git > /dev/null 2>&1; then
    gcd() {
      (
        CDPATH=
        unset GIT_DIR GIT_WORK_TREE GIT_COMMON_DIR GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_PREFIX
        cd -P -- "$1" 2> /dev/null || exit 1
        c=$(git rev-parse --git-common-dir 2> /dev/null) || exit 1
        cd -P -- "$c" 2> /dev/null && pwd -P
      )
    }
    a=$(gcd "$here") || a=
    b=$(gcd "$me") || b=
    if [ -n "$a" ] && [ "$a" = "$b" ]; then
      exec "$here/tools/dx" "$@"
    fi
  fi
fi
pins="$root/$DX_PINS"
module="$root/MODULE.bazel"
[ -f "$module" ] || via_bazel "no MODULE.bazel" "$@"
own=
deps=0
VERSION=
dep=
while IFS= read -r line || [ -n "$line" ]; do
  # Join each top-level `bazel_dep(` call up to its `)`, without comments or
  # whitespace, so repo_name, trailing commas and multi-line calls all read.
  case $dep$line in
    'bazel_dep('*)
      dep=$dep$(printf %s "${line%%#*}" | tr -d '[:space:]')
      case $dep in
        *')'*)
          rest=${dep#'bazel_dep('}
          rest=${rest%%')'*},
          dep=
          name=
          v=
          while [ -n "$rest" ]; do
            kw=${rest%%,*}
            rest=${rest#*,}
            case $kw in
              'name="rules_dx"') name=1 ;;
              'version="'*'"')
                v=${kw#'version="'}
                v=${v%'"'}
                ;;
            esac
          done
          if [ -n "$name" ]; then
            deps=$((deps + 1))
            VERSION=$v
          fi
          ;;
      esac
      ;;
  esac
  case $line in
    *module_name*)
      case $(printf %s "$line" | tr -d ' ') in
        *'module_name="rules_dx"'*) own=1 ;;
      esac
      ;;
  esac
done < "$module"
if [ -n "$own" ]; then
  via_bazel "MODULE.bazel is rules_dx itself" "$@"
fi
[ "$deps" = 1 ] || via_bazel "MODULE.bazel needs exactly one rules_dx bazel_dep" "$@"
case "$VERSION" in
  "" | .* | *[!0-9A-Za-z.+-]*) via_bazel "cannot read the rules_dx version in MODULE.bazel" "$@" ;;
esac
[ -n "$os" ] || via_bazel "unknown OS $(uname -s)" "$@"
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=arm64 ;;
  *) via_bazel "unknown machine $(uname -m)" "$@" ;;
esac
if [ "$os-$arch" = macos-x86_64 ]; then
  for key in hw.optional.arm64 sysctl.proc_translated; do
    if [ "$(PATH="$PATH:/usr/sbin:/sbin" sysctl -n "$key" 2> /dev/null)" = 1 ]; then
      arch=arm64
      break
    fi
  done
fi
case "$os-$arch" in
  linux-x86_64 | linux-arm64 | macos-arm64 | macos-x86_64 | windows-x86_64 | windows-arm64) ;;
  *) via_bazel "no release binary for $os-$arch" "$@" ;;
esac
find_cache
dir="$cache/bin/$VERSION"
bin="$dir/dx-$os-$arch$exe"
noexec="cannot execute $bin; is $cache on a noexec mount? set DX_CACHE_DIR to an executable directory"
if [ -f "$bin" ]; then
  [ -x "$bin" ] || fail "$noexec"
  ensure_bazel
  exec "$bin" "$@"
fi
if [ "$os" = linux ]; then
  libc=$(getconf GNU_LIBC_VERSION 2> /dev/null || true)
  case "$libc" in
    "glibc "*)
      glibc=${libc#glibc }
      case "$glibc" in
        [01].* | 2.[0-9] | 2.[0-9].* | 2.1[0-9] | 2.1[0-9].* | 2.2[0-7] | 2.2[0-7].*)
          fail "dx needs glibc 2.28 or newer on Linux; this host uses glibc $glibc"
          ;;
      esac
      ;;
    *)
      case "$(ldd --version 2>&1 || true)" in
        *musl*) fail "dx needs glibc 2.28 or newer on Linux; this host uses musl" ;;
      esac
      ;;
  esac
fi
[ -f "$pins" ] || via_bazel "no pinned binary for $os-$arch at $VERSION" "$@"
cr=$(printf '\r')
want=
while read -r ver sum asset || [ -n "$ver" ]; do
  asset=${asset%"$cr"}
  if [ "$ver" = "$VERSION" ] && [ "$asset" = "dx-$os-$arch" ]; then
    want=$sum
  fi
done < "$pins"
[ -n "$want" ] || via_bazel "no pinned binary for $os-$arch at $VERSION" "$@"
# Same rules as the dx shim's DX_RELEASE_BASE_URL (cli/shim/src/protocol.rs).
base=${DX_RELEASE_BASE_URL:-https://github.com/devhusdk/rules_dx/releases/download}
case $base in
  https://?*) ;;
  http://*)
    auth=${base#http://}
    auth=${auth%%/*}
    case $auth in
      *@*) auth= ;;
    esac
    case $auth in
      127.0.0.1 | 127.0.0.1:* | localhost | localhost:* | '[::1]' | '[::1]:'*) ;;
      *) base= ;;
    esac
    ;;
  *) base= ;;
esac
[ -n "$base" ] || fail "DX_RELEASE_BASE_URL must use https:// (http:// only to 127.0.0.1, [::1] or localhost), got '$DX_RELEASE_BASE_URL'"
while [ "${base%/}" != "$base" ]; do
  base=${base%/}
done
url="$base/v$VERSION/dx-$os-$arch"
mkdir -p "$dir"
tmp="$dir/.dx-$os-$arch.$$"
trap 'rm -f "$tmp"' EXIT
fetch "$url" "$tmp" || {
  status=$?
  rm -f "$tmp"
  rmdir "$dir" 2> /dev/null || true
  via_bazel "download of $url failed (exit $status)" "$@"
}
got=$(sha256_of "$tmp") || fail "needs sha256sum or shasum"
[ "$got" = "$want" ] || fail "sha256 mismatch for $url: want '$want', got $got; refusing to run it"
chmod +x "$tmp"
if ! mv "$tmp" "$bin" && [ -x "$bin" ]; then
  rm -f "$tmp"
fi
[ -x "$bin" ] || fail "$noexec"
ensure_bazel
exec "$bin" "$@"
"#;

const LAUNCHER_CMD: &str = r#"@echo off
setlocal
set "DX_PINS=.dx\pins"
set "ARCH=x86_64"
if /i "%PROCESSOR_ARCHITECTURE%"=="ARM64" set "ARCH=arm64"
@BAZELISK_PIN@
set "DX_HERE="
if /i "%~1"=="worktree" if /i "%~2"=="hook" goto dxdone
set "DX_HERE=%CD%"
:dxup
if exist "%DX_HERE%\tools\dx.cmd" if exist "%DX_HERE%\.dx\pins" goto dxfound
for %%I in ("%DX_HERE%\..") do set "DX_NEXT=%%~fI"
if /i "%DX_NEXT%"=="%DX_HERE%" (
  set "DX_HERE="
  goto dxdone
)
set "DX_HERE=%DX_NEXT%"
goto dxup
:dxfound
for %%I in ("%~dp0..") do set "DX_ME=%%~fI"
if /i "%DX_HERE%"=="%DX_ME%" goto dxdone
set "GIT_DIR="
set "GIT_WORK_TREE="
set "GIT_COMMON_DIR="
set "GIT_INDEX_FILE="
set "GIT_OBJECT_DIRECTORY="
set "GIT_PREFIX="
set "DX_GA="
set "DX_GB="
pushd "%DX_HERE%" 2>nul && (for /f "delims=" %%G in ('git rev-parse --git-common-dir 2^>nul') do if not defined DX_GA set "DX_GA=%%~fG") & popd
pushd "%DX_ME%" 2>nul && (for /f "delims=" %%G in ('git rev-parse --git-common-dir 2^>nul') do if not defined DX_GB set "DX_GB=%%~fG") & popd
if not defined DX_GA goto dxdone
if /i not "%DX_GA%"=="%DX_GB%" goto dxdone
"%DX_HERE%\tools\dx.cmd" %*
exit /b %errorlevel%
:dxdone
set "DX_MODULE=%~dp0..\MODULE.bazel"
if not exist "%DX_MODULE%" goto bazel
findstr /r /c:"module_name *= *.rules_dx." "%DX_MODULE%" >nul && goto bazel
set "DX_N=0"
set "VERSION="
set "DX_DEP="
for /f "usebackq delims=" %%L in ("%DX_MODULE%") do (
  set "DX_LINE=%%L"
  call :dxdep
)
if not "%DX_N%"=="1" goto bazel
rem `set VERSION` complains on stderr when VERSION is undefined.
if not defined VERSION goto bazel
set VERSION | findstr /r /x "VERSION=[0-9A-Za-z+-][0-9A-Za-z.+-]*" >nul
if errorlevel 1 goto bazel
set "DX_CACHE=%USERPROFILE%\.cache\dx"
rem The XDG spec says to skip a relative XDG_CACHE_HOME; it would give each cwd its own cache.
if not defined XDG_CACHE_HOME goto dxnoxdg
call :dxrooted XDG_CACHE_HOME
if not errorlevel 1 set "DX_CACHE=%XDG_CACHE_HOME%\dx"
:dxnoxdg
if not defined DX_CACHE_DIR goto dxcache
call :dxrooted DX_CACHE_DIR
if errorlevel 1 goto badcache
set "DX_CACHE=%DX_CACHE_DIR%"
:dxcache
set "DIR=%DX_CACHE%\bin\%VERSION%"
set "BIN=%DIR%\dx-windows-%ARCH%.exe"
if exist "%BIN%" goto run
if not exist "%~dp0..\%DX_PINS%" goto bazel
set "WANT="
for /f "usebackq tokens=1,2,3" %%A in ("%~dp0..\%DX_PINS%") do if "%%A"=="%VERSION%" if "%%C"=="dx-windows-%ARCH%" set "WANT=%%B"
if not defined WANT goto bazel
set "DX_BASE=https://github.com/devhusdk/rules_dx/releases/download"
if not defined DX_RELEASE_BASE_URL goto dxbase
rem The dx shim's DX_RELEASE_BASE_URL rules, plus plain URL characters only, so
rem the value is safe to expand below. `set` prints it without expanding it.
set DX_RELEASE_BASE_URL | findstr /r /x /c:"DX_RELEASE_BASE_URL=https://[0-9a-zA-Z._~:/+=,;@-][0-9a-zA-Z._~:/+=,;@-]*" /c:"DX_RELEASE_BASE_URL=http://127\.0\.0\.1" /c:"DX_RELEASE_BASE_URL=http://127\.0\.0\.1[:/][0-9a-zA-Z._~:/+=,;-]*" /c:"DX_RELEASE_BASE_URL=http://localhost" /c:"DX_RELEASE_BASE_URL=http://localhost[:/][0-9a-zA-Z._~:/+=,;-]*" /c:"DX_RELEASE_BASE_URL=http://\[::1\]" /c:"DX_RELEASE_BASE_URL=http://\[::1\][:/][0-9a-zA-Z._~:/+=,;-]*" >nul
if errorlevel 1 goto badbase
set "DX_BASE=%DX_RELEASE_BASE_URL%"
:dxtrim
if "%DX_BASE:~-1%"=="/" (
  set "DX_BASE=%DX_BASE:~0,-1%"
  goto dxtrim
)
:dxbase
set "DX_URL=%DX_BASE%/v%VERSION%/dx-windows-%ARCH%"
mkdir "%DIR%" 2>nul
set "DX_TAG="
for /f %%G in ('powershell -NoProfile -NonInteractive -Command "[guid]::NewGuid().ToString()"') do set "DX_TAG=%%G"
if not defined DX_TAG goto bazel
set "DX_PART=%DIR%\.dx-%ARCH%.%DX_TAG%.part"
call powershell -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12; Invoke-WebRequest -UseBasicParsing -ProxyUseDefaultCredentials -Uri $env:DX_URL -OutFile $env:DX_PART"
if errorlevel 1 (
  call :clean
  rmdir "%DIR%" 2>nul
  goto bazel
)
set "GOT="
for /f "skip=1 tokens=*" %%H in ('certutil -hashfile "%DX_PART%" SHA256') do if not defined GOT set "GOT=%%H"
set "GOT=%GOT: =%"
if /i not "%GOT%"=="%WANT%" goto mismatch
move /y "%DX_PART%" "%BIN%" >nul 2>&1
call :clean
if exist "%BIN%" goto run
echo dx: could not install %BIN% 1>&2
echo dx: run it through Bazel instead: bazel run @rules_dx//dx/launch:dx -- ^<your arguments^> 1>&2
exit /b 1
:run
call :dxbazelisk
"%BIN%" %*
exit /b %errorlevel%
:mismatch
call :clean
echo dx: sha256 mismatch for %DX_URL%: want '%WANT%', got '%GOT%'; refusing to run it 1>&2
echo dx: run it through Bazel instead: bazel run @rules_dx//dx/launch:dx -- ^<your arguments^> 1>&2
exit /b 1
:clean
del /q "%DX_PART%" 2>nul
exit /b 0
:badcache
echo dx: DX_CACHE_DIR must be an absolute path 1>&2
exit /b 1
:dxrooted
rem Succeeds when the named variable holds a rooted path: \x, /x, C:\x or C:/x.
setlocal EnableDelayedExpansion
set "P=!%1!"
if "!P:~0,1!"=="\" exit /b 0
if "!P:~0,1!"=="/" exit /b 0
if "!P:~1,2!"==":\" exit /b 0
if "!P:~1,2!"==":/" exit /b 0
exit /b 1
:badbase
echo dx: DX_RELEASE_BASE_URL must use https:// (http:// only to 127.0.0.1, [::1] or localhost) and plain URL characters 1>&2
exit /b 1
:dxdep
rem Join each top-level `bazel_dep(` call up to its `)`, without quotes,
rem spaces or comments, then read its name and version keywords.
setlocal EnableDelayedExpansion
if not defined DX_DEP if not "!DX_LINE:~0,10!"=="bazel_dep(" exit /b 0
rem The leading "." keeps L defined and the comment split from eating a
rem line that starts with a comment.
set "L=.!DX_LINE!"
set "L=!L:"=!"
set "L=!L: =!"
for /f "delims=#" %%C in ("!L!") do set "L=%%C"
set "A=!DX_DEP!!L:~1!"
if "!A:)=!"=="!A!" (
  endlocal & set "DX_DEP=%A%"
  exit /b 0
)
set "S=.!A:~10!"
for /f "delims=)" %%C in ("!S!") do set "S=%%C"
set "S=,!S:~1!,"
set "DX_IS="
set "V="
:dxkw
set "R="
for /f "tokens=1* delims=," %%a in ("!S!") do (
  if "%%a"=="name=rules_dx" set "DX_IS=1"
  set "K=%%a"
  if "!K:~0,8!"=="version=" set "V=!K:~8!"
  set "R=%%b"
)
set "S=!R!"
if defined S goto dxkw
if not defined DX_IS (
  endlocal & set "DX_DEP="
  exit /b 0
)
endlocal & set "DX_DEP=" & set /a DX_N+=1 >nul & set "VERSION=%V%"
exit /b 0
:bazel
call :dxbazelisk
bazel run @rules_dx//dx/launch:dx -- %*
exit /b %errorlevel%
:dxbazelisk
rem Puts the pinned Bazelisk on PATH as bazel when there is no bazel, fetching it into the cache the first time.
where bazel >nul 2>&1 && exit /b 0
if defined DX_CACHE goto dxbzcache
set "DX_CACHE=%USERPROFILE%\.cache\dx"
if not defined XDG_CACHE_HOME goto dxbznoxdg
call :dxrooted XDG_CACHE_HOME
if not errorlevel 1 set "DX_CACHE=%XDG_CACHE_HOME%\dx"
:dxbznoxdg
if not defined DX_CACHE_DIR goto dxbzcache
call :dxrooted DX_CACHE_DIR
if not errorlevel 1 set "DX_CACHE=%DX_CACHE_DIR%"
:dxbzcache
set "BZ_ARCH=amd64"
set "BZ_SUM=%BAZELISK_SHA256_WINDOWS_AMD64%"
if "%ARCH%"=="arm64" set "BZ_ARCH=arm64"
if "%ARCH%"=="arm64" set "BZ_SUM=%BAZELISK_SHA256_WINDOWS_ARM64%"
set "BZ_DIR=%DX_CACHE%\bazelisk\%BAZELISK_VERSION%"
if exist "%BZ_DIR%\bazel.exe" goto dxbzpath
echo dx: bazel is not on PATH; fetching Bazelisk %BAZELISK_VERSION% to %BZ_DIR% 1>&2
mkdir "%BZ_DIR%" 2>nul
set "BZ_URL=https://github.com/bazelbuild/bazelisk/releases/download/v%BAZELISK_VERSION%/bazelisk-windows-%BZ_ARCH%.exe"
set "BZ_PART=%BZ_DIR%\.bazel.%RANDOM%%RANDOM%"
call powershell -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12; Invoke-WebRequest -UseBasicParsing -ProxyUseDefaultCredentials -Uri $env:BZ_URL -OutFile $env:BZ_PART"
if errorlevel 1 goto dxbzfail
set "BZ_GOT="
for /f "skip=1 tokens=*" %%H in ('certutil -hashfile "%BZ_PART%" SHA256') do if not defined BZ_GOT set "BZ_GOT=%%H"
set "BZ_GOT=%BZ_GOT: =%"
if /i not "%BZ_GOT%"=="%BZ_SUM%" goto dxbzfail
move /y "%BZ_PART%" "%BZ_DIR%\bazel.exe" >nul 2>&1
if not exist "%BZ_DIR%\bazel.exe" goto dxbzfail
:dxbzpath
set "PATH=%BZ_DIR%;%PATH%"
if not defined BAZELISK_BASE_URL set "BAZELISK_BASE_URL=https://github.com/bazelbuild/bazel/releases/download"
exit /b 0
:dxbzfail
del /q "%BZ_PART%" 2>nul
echo dx: cannot fetch a Bazelisk that matches its pinned sha256; allow github.com in the network settings or put bazel on PATH 1>&2
exit /b 0
"#;

#[must_use]
pub fn render_launcher_sh() -> String {
    LAUNCHER_SH.replace("@BAZELISK_PIN@", &bazelisk_pin("", ""))
}

#[must_use]
pub fn render_launcher_cmd() -> String {
    LAUNCHER_CMD
        .replace("@BAZELISK_PIN@", &bazelisk_pin("set \"", "\""))
        .replace('\n', "\r\n")
}

/// The `pin.env` lines, each wrapped in `before` and `after`, for a launcher to define as variables.
fn bazelisk_pin(before: &str, after: &str) -> String {
    BAZELISK_PIN
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| format!("{before}{line}{after}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[must_use]
pub fn render_bazel_wrapper_sh() -> String {
    BAZEL_WRAPPER_SH.replace("\r\n", "\n")
}

#[must_use]
pub fn render_bazel_wrapper_bat() -> String {
    BAZEL_WRAPPER_BAT
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
}

fn write_launcher(
    root: &Path,
    rel: &str,
    content: &str,
    executable: bool,
) -> Result<(), AdoptError> {
    let dest = crate::scaffold::scaffold_dest_within_root(root, rel)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AdoptError::CreateParent {
            parent: parent.display().to_string(),
            detail: e.to_string(),
        })?;
    }
    let write_error = |e: &dyn std::fmt::Display| AdoptError::WriteFile {
        path: dest.display().to_string(),
        detail: e.to_string(),
    };
    dx_atomic_fs::write_atomic(&dest, content.as_bytes()).map_err(|e| write_error(&e))?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| write_error(&e))?;
    }
    #[cfg(not(unix))]
    let _: bool = executable;
    Ok(())
}

/// Writes absent or stale launchers, recording each in `applied` as it lands.
pub fn write_launcher_files(root: &Path, applied: &mut Applied) -> Result<(), AdoptError> {
    sync(root, true, true, applied)
}

pub fn refresh_launcher_files(root: &Path) -> Result<Vec<String>, AdoptError> {
    let mut applied = Applied::default();
    sync(root, false, true, &mut applied)?;
    Ok(applied.wrote)
}

pub fn plan_launcher_files(root: &Path, create_missing: bool) -> Result<Vec<String>, AdoptError> {
    let mut applied = Applied::default();
    sync(root, create_missing, false, &mut applied)?;
    Ok(applied.wrote)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherState {
    Current,
    Stale,
}

fn static_launcher(rel: &str) -> String {
    match rel {
        LAUNCHER_SH_REL => render_launcher_sh(),
        LAUNCHER_CMD_REL => render_launcher_cmd(),
        BAZEL_WRAPPER_SH_REL => render_bazel_wrapper_sh(),
        _ => render_bazel_wrapper_bat(),
    }
}

fn is_shell(rel: &str) -> bool {
    rel == LAUNCHER_SH_REL || rel == BAZEL_WRAPPER_SH_REL
}

/// The command that runs `dx init --apply` in `root`: the launcher when it is there, else Bazel.
#[must_use]
pub fn init_apply_command(root: &Path) -> String {
    if root.join(LAUNCHER_SH_REL).is_file() {
        format!("{LAUNCHER_SH_REL} init --apply")
    } else {
        format!("bazel run {} -- init --apply", dx_families::DX)
    }
}

/// `None` when the file is absent or custom; dx-owned files are `Current` or `Stale`.
#[must_use]
pub fn launcher_state(root: &Path, rel: &str) -> Option<LauncherState> {
    let dest = crate::scaffold::scaffold_dest_within_root(root, rel).ok()?;
    let text = std::fs::read_to_string(&dest).ok()?;
    let mut lines = text.lines().map(|line| line.trim_end_matches('\r'));
    let wrapper = match rel {
        BAZEL_WRAPPER_SH_REL | BAZEL_WRAPPER_BAT_REL => static_launcher(rel),
        _ => String::new(),
    };
    let mut head = wrapper.lines().map(|line| line.trim_end_matches('\r'));
    let (first, second, marker) = match rel {
        LAUNCHER_SH_REL => ("#!/bin/sh", "set -eu", "DX_PINS=.dx/pins"),
        LAUNCHER_CMD_REL => ("@echo off", "setlocal", "set \"DX_PINS=.dx\\pins\""),
        BAZEL_WRAPPER_SH_REL | BAZEL_WRAPPER_BAT_REL => (head.next()?, head.next()?, head.next()?),
        _ => return None,
    };
    if lines.next()? != first || lines.next()? != second {
        return None;
    }
    if lines.next()? != marker {
        return None;
    }
    if text != static_launcher(rel) || (is_shell(rel) && !is_executable(&dest)) {
        return Some(LauncherState::Stale);
    }
    Some(LauncherState::Current)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 == 0o111)
}

#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    true
}

pub fn stale_launchers(root: &Path) -> Vec<String> {
    LAUNCHERS
        .into_iter()
        .filter(|rel| launcher_state(root, rel) == Some(LauncherState::Stale))
        .map(str::to_owned)
        .collect()
}

fn sync(
    root: &Path,
    create_missing: bool,
    apply: bool,
    applied: &mut Applied,
) -> Result<(), AdoptError> {
    for rel in LAUNCHERS {
        let dest = crate::scaffold::scaffold_dest_within_root(root, rel)?;
        let write = if dest.exists() {
            launcher_state(root, rel) == Some(LauncherState::Stale)
        } else {
            create_missing
        };
        if !write {
            applied.refused.push(rel.to_owned());
            continue;
        }
        if apply {
            write_launcher(root, rel, &static_launcher(rel), is_shell(rel))?;
        }
        applied.wrote.push(rel.to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchers_bazel_run_the_dx_command_target() {
        for script in [LAUNCHER_SH, LAUNCHER_CMD] {
            let runs: Vec<&str> = script.split("bazel run ").skip(1).collect();
            assert!(!runs.is_empty());
            for run in runs {
                assert!(run.starts_with(&format!("{} ", dx_families::DX)), "{run}");
            }
        }
    }
    use crate::write_version_pins;

    /// Small tests get 60s in all; one stuck launcher must fail its test well before that.
    const RUN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

    /// Runs `cmd` and returns its exit code, stdout and untrimmed stderr.
    fn run_captured(cmd: &mut std::process::Command) -> (Option<i32>, String, String) {
        let run = dx_process::capture::run_captured(cmd, RUN_TIMEOUT).expect("launcher runs");
        (
            run.code,
            run.stdout_text(),
            String::from_utf8_lossy(&run.stderr).into_owned(),
        )
    }

    fn pinned(sha: &str) -> LauncherPins {
        LauncherPins {
            sha256: std::array::from_fn(|_| sha.to_owned()),
        }
    }

    fn sh() -> String {
        render_launcher_sh()
    }

    #[test]
    fn rendered_sh_launcher_passes_shellcheck() {
        let shellcheck = dx_testing::env_file("DX_SHELLCHECK");
        let dir = dx_test_scratch::scratch("launcher-shellcheck").unwrap();
        let script = dir.path().join("dx");
        std::fs::write(&script, sh()).expect("write launcher");
        let (code, out, err) = run_captured(
            std::process::Command::new(shellcheck)
                .args(["--norc", "--shell=sh", "--severity=style"])
                .arg(&script),
        );
        assert_eq!(code, Some(0), "{out}{err}");
    }

    fn cmd() -> String {
        render_launcher_cmd()
    }

    const MANIFEST: &str =
        "1111111111111111111111111111111111111111111111111111111111111111  dx-linux-x86_64
2222222222222222222222222222222222222222222222222222222222222222  dx-linux-arm64
3333333333333333333333333333333333333333333333333333333333333333  dx-macos-arm64
6666666666666666666666666666666666666666666666666666666666666666  dx-macos-x86_64
4444444444444444444444444444444444444444444444444444444444444444  dx-windows-x86_64
5555555555555555555555555555555555555555555555555555555555555555  dx-windows-arm64
";

    #[test]
    fn consumer_launchers_carry_no_self_build() {
        let sh = sh();
        let cmd = cmd();
        for script in [&sh, &cmd] {
            for gone in [
                "bazel-bin",
                ".dx/local/launcher",
                ".dx\\local\\launcher",
                "//:dx\"",
                "build //:dx",
                "--nohome_rc",
                "disk_cache",
                "cli/cli/BUILD.bazel",
                "cli\\cli\\BUILD.bazel",
            ] {
                assert!(!script.contains(gone), "{gone}");
            }
        }
        assert_eq!(cmd.matches("\r\n:run\r\n").count(), 1);
        assert!(!cmd.contains(":pinned"));
        let os = sh.find("\nos=\n").expect("os");
        let msys = sh
            .find("\n    export MSYS2_ARG_CONV_EXCL\n")
            .expect("msys export");
        let pin = sh.find("\ndeps=0\n").expect("pin check");
        let handoff = sh.find("exec \"$here/tools/dx\"").expect("handoff");
        assert!(os < msys && msys < handoff && handoff < pin);
    }
    #[test]
    fn launchers_are_static_and_read_the_pins_file() {
        let sh = sh();
        assert!(sh.starts_with("#!/bin/sh\n"));
        assert_eq!(sh.lines().nth(2), Some("DX_PINS=.dx/pins"));
        let cmd = cmd();
        assert_eq!(cmd.lines().nth(2), Some("set \"DX_PINS=.dx\\pins\""));
        assert!(!cmd.replace("\r\n", "").contains('\n'));
        for script in [&sh, &cmd] {
            for gone in [
                "@VERSION@",
                "@SHA256_",
                "VERSION=\"1",
                "DX_SHA256_",
                "@BAZELISK_PIN@",
            ] {
                assert!(!script.contains(gone), "{gone}");
            }
        }
    }

    #[test]
    fn launchers_embed_the_pinned_bazelisk() {
        let sh = sh();
        let cmd = cmd().replace("\r\n", "\n");
        for line in BAZELISK_PIN.lines().filter(|line| !line.is_empty()) {
            assert!(sh.lines().any(|l| l == line), "{line}");
            assert!(
                cmd.lines().any(|l| l == format!("set \"{line}\"")),
                "{line}"
            );
        }
        for key in [
            "LINUX_AMD64",
            "LINUX_ARM64",
            "DARWIN_AMD64",
            "DARWIN_ARM64",
            "WINDOWS_AMD64",
            "WINDOWS_ARM64",
        ] {
            assert!(
                BAZELISK_PIN.contains(&format!("BAZELISK_SHA256_{key}=")),
                "{key}"
            );
        }
    }

    #[test]
    fn cmd_hand_off_does_not_expand_arguments_twice() {
        let script = cmd();
        let line = script
            .lines()
            .find(|line| line.ends_with("dx.cmd\" %*"))
            .expect("hand-off line");
        assert_eq!(line, "\"%DX_HERE%\\tools\\dx.cmd\" %*");
    }

    #[test]
    fn cmd_module_dep_must_start_its_line() {
        let script = cmd();
        assert!(
            script.contains("if not \"!DX_LINE:~0,10!\"==\"bazel_dep(\" exit /b 0"),
            "{script}"
        );
    }

    #[test]
    fn cmd_download_answers_proxy_auth_with_default_credentials() {
        let script = cmd();
        let line = script
            .lines()
            .find(|line| line.contains("Invoke-WebRequest"))
            .expect("download line");
        assert!(line.contains("-ProxyUseDefaultCredentials"), "{line}");
        // Windows PowerShell 5.1 renders a progress bar that slows the download
        // many times over, and may not offer TLS 1.2 by default.
        let (flags, _) = line.split_once("Invoke-WebRequest").expect("download call");
        for flag in [
            "$ErrorActionPreference='Stop'",
            "$ProgressPreference='SilentlyContinue'",
            "[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12",
        ] {
            assert!(flags.contains(flag), "{flag}: {line}");
        }
    }

    #[test]
    fn launcher_bytes_do_not_depend_on_the_dx_version() {
        let dir = dx_test_scratch::scratch("dx-launcher-static-").unwrap();
        let mut seen = Vec::new();
        for version in ["1.2.3", "2.0.0-rc.1"] {
            write_version_pins(dir.path(), version, &pinned(&"a".repeat(64))).expect("pin");
            write_launcher_files(dir.path(), &mut Applied::default()).expect("launchers");
            seen.push((
                std::fs::read(dir.path().join(LAUNCHER_SH_REL)).expect("sh"),
                std::fs::read(dir.path().join(LAUNCHER_CMD_REL)).expect("cmd"),
            ));
        }
        assert_eq!(seen[0], seen[1]);
        assert_eq!(seen[0].0, sh().into_bytes());
        assert_eq!(seen[0].1, cmd().into_bytes());
    }

    #[test]
    fn launcher_state_reads_line_three() {
        let dir = dx_test_scratch::scratch("dx-launcher-line3-").unwrap();
        write_launcher(dir.path(), LAUNCHER_SH_REL, &sh(), true).expect("sh");
        write_launcher(dir.path(), LAUNCHER_CMD_REL, &cmd(), false).expect("cmd");
        for rel in [LAUNCHER_SH_REL, LAUNCHER_CMD_REL] {
            assert_eq!(
                launcher_state(dir.path(), rel),
                Some(LauncherState::Current)
            );
        }
    }

    #[test]
    fn manifest_dir_gives_pins_and_missing_manifest_gives_none() {
        let dir = dx_test_scratch::scratch("dx-pins-manifest-").unwrap();
        assert_eq!(
            pins_from_manifest_dir(dir.path()),
            Ok(LauncherPins::unreleased())
        );
        std::fs::write(dir.path().join("dx-sha256sums.txt"), "junk\n").expect("write");
        let err = pins_from_manifest_dir(dir.path()).expect_err("bad manifest");
        assert!(err.to_string().contains("without hashes"), "{err}");
        std::fs::write(dir.path().join("dx-sha256sums.txt"), MANIFEST).expect("write");
        let pins = pins_from_manifest_dir(dir.path()).expect("pins");
        assert_eq!(
            pins,
            LauncherPins::from_sha256sums(MANIFEST).expect("manifest")
        );
    }

    #[test]
    fn pin_lines_round_trip_and_allow_missing_assets() {
        let all = LauncherPins::from_sha256sums(MANIFEST).expect("manifest");
        let text = all.to_lines("1.2.3");
        assert_eq!(
            text.lines().next(),
            Some(format!("1.2.3 {} dx-linux-x86_64", "1".repeat(64)).as_str())
        );
        assert_eq!(LauncherPins::from_pin_lines(text.lines()), Ok(all));
        let some = LauncherPins::from_pin_lines(text.lines().take(2)).expect("some");
        assert_eq!(some.get("dx-linux-arm64"), Some("2".repeat(64).as_str()));
        assert_eq!(some.get("dx-macos-arm64"), Some(""));
        assert_eq!(
            LauncherPins::from_pin_lines(std::iter::empty()),
            Ok(LauncherPins::unreleased())
        );
        assert_eq!(LauncherPins::unreleased().to_lines("1.2.3"), "1.2.3\n");
        assert_eq!(
            LauncherPins::from_pin_lines("1.2.3\n".lines()),
            Ok(LauncherPins::unreleased())
        );
        let crlf = format!("{}\r", text.lines().next().expect("line"));
        assert_eq!(
            LauncherPins::from_pin_lines(std::iter::once(crlf.as_str()))
                .expect("crlf")
                .get("dx-linux-x86_64"),
            Some("1".repeat(64).as_str())
        );
    }

    #[test]
    fn pin_lines_reject_bad_lines() {
        let a = "a".repeat(64);
        for bad in [
            format!("1.2.3 {a}"),
            format!("1.2.3 {a} dx-freebsd-x86_64"),
            format!("1.2.3 {} dx-linux-x86_64", "A".repeat(64)),
            format!("1.2.3 {} dx-linux-x86_64", "a".repeat(63)),
            format!("1.2.3 {a} dx-linux-x86_64 extra"),
        ] {
            assert!(
                matches!(
                    LauncherPins::from_pin_lines(std::iter::once(bad.as_str())),
                    Err(AdoptError::LauncherPins { .. })
                ),
                "{bad:?}"
            );
        }
        let twice = format!("1.2.3 {a} dx-linux-x86_64\n1.2.3 {a} dx-linux-x86_64");
        assert!(LauncherPins::from_pin_lines(twice.lines()).is_err());
        let mixed = format!("1.2.3 {a} dx-linux-x86_64\n1.2.4 {a} dx-linux-arm64");
        assert!(LauncherPins::from_pin_lines(mixed.lines()).is_err());
    }

    #[test]
    fn from_sha256sums_skips_archive_lines() {
        let a = "a".repeat(64);
        let archives = format!(
            "{a}  dx-linux-x86_64.tar.gz\n{a}  dx-linux-arm64.tar.gz\n{a}  dx-macos-arm64.tar.gz\n\
             {a}  dx-macos-x86_64.tar.gz\n{a}  dx-windows-x86_64.zip\n{a}  dx-windows-arm64.zip\n"
        );
        let combined = format!("{MANIFEST}{archives}");
        assert_eq!(
            LauncherPins::from_sha256sums(&combined).expect("combined"),
            LauncherPins::from_sha256sums(MANIFEST).expect("manifest")
        );
        for extra in [
            format!("{a}  dx-linux-x86_64.tar.gz\n"),
            format!("{a}  dx-foo.tar.gz\n"),
            format!("{a}  dx-linux-x86_64.zip\n"),
            format!("{a}  dx-windows-arm64.tar.gz\n"),
        ] {
            let text = format!("{combined}{extra}");
            assert!(LauncherPins::from_sha256sums(&text).is_err(), "{extra:?}");
        }
        let unknown = format!("{MANIFEST}{a}  dx-foo.tar.gz\n");
        assert!(LauncherPins::from_sha256sums(&unknown).is_err());
    }

    #[test]
    fn from_sha256sums_skips_symbols_lines() {
        let a = "a".repeat(64);
        let symbols =
            format!("{a}  dx-windows-x86_64-pdb.zip\n{a}  dx-windows-arm64-pdb.zip.spdx.json\n");
        assert_eq!(
            LauncherPins::from_sha256sums(&format!("{MANIFEST}{symbols}")).expect("combined"),
            LauncherPins::from_sha256sums(MANIFEST).expect("manifest")
        );
        let linux = format!("{MANIFEST}{a}  dx-linux-x86_64-pdb.zip\n");
        assert!(LauncherPins::from_sha256sums(&linux).is_err());
    }

    #[test]
    fn from_sha256sums_skips_sbom_lines() {
        let a = "a".repeat(64);
        let sbom = format!("{a}  dx-linux-x86_64.tar.gz.spdx.json\n");
        let combined = format!("{MANIFEST}{sbom}");
        assert_eq!(
            LauncherPins::from_sha256sums(&combined).expect("combined"),
            LauncherPins::from_sha256sums(MANIFEST).expect("manifest")
        );
        assert!(LauncherPins::from_sha256sums(&format!("{combined}{sbom}")).is_err());
        let unknown = format!("{MANIFEST}{a}  dx-foo.tar.gz.spdx.json\n");
        assert!(LauncherPins::from_sha256sums(&unknown).is_err());
    }

    #[test]
    fn from_sha256sums_rejects_missing_duplicate_extra_uppercase() {
        let pins = LauncherPins::from_sha256sums(MANIFEST).expect("manifest");
        assert_eq!(pins.get("dx-macos-arm64"), Some("3".repeat(64).as_str()));
        assert_eq!(pins.get("dx-macos-x86_64"), Some("6".repeat(64).as_str()));
        assert_eq!(pins.get("dx-freebsd-x86_64"), None);
        let lines: Vec<&str> = MANIFEST.lines().collect();
        let a = "a".repeat(64);
        let bad = [
            lines[..5].join("\n"),
            format!("{MANIFEST}{}\n", lines[0]),
            format!("{MANIFEST}{a}  dx-freebsd-x86_64\n"),
            MANIFEST.replace(&"1".repeat(64), &"A".repeat(64)),
            MANIFEST.replace(&"1".repeat(64), &"1".repeat(63)),
            MANIFEST.replace(&"1".repeat(64), ""),
            MANIFEST.replacen("  ", " ", 1),
            format!("{MANIFEST}{}  \n", "a".repeat(64)),
            format!("{MANIFEST}{}  .spdx.json\n", "a".repeat(64)),
            format!("{MANIFEST}not-a-hash  dx-linux-x86_64.tar.gz\n"),
            format!("{MANIFEST}\n"),
            format!("\n{MANIFEST}"),
            String::new(),
        ];
        for text in bad {
            assert!(
                matches!(
                    LauncherPins::from_sha256sums(&text),
                    Err(AdoptError::LauncherPins { .. })
                ),
                "{text:?}"
            );
        }
    }

    fn bzl(version: &str, hash: &str) -> String {
        if hash.is_empty() {
            return format!("SCHEMA = 1\n\nDX_VERSION = \"{version}\"\n\nPINS = {{}}\n");
        }
        let rows = |tool: &str| -> String {
            RELEASE_ASSETS
                .iter()
                .map(|asset| {
                    let key = asset.trim_start_matches("dx-").replacen('-', "_", 1);
                    format!("        \"{key}\": \"{hash}\",\n")
                })
                .map(|row| {
                    if tool == "dx" {
                        row
                    } else {
                        row.replace(hash, &"b".repeat(64))
                    }
                })
                .collect()
        };
        format!(
            "SCHEMA = 1\n\nDX_VERSION = \"{version}\"\n\nPINS = {{\n    \"dx\": {{\n{}    }},\n    \"gazelle\": {{\n{}    }},\n}}\n",
            rows("dx"),
            rows("gazelle")
        )
    }

    #[test]
    fn pins_from_bzl_returns_pins_for_the_pinned_version() {
        let hash = "a".repeat(64);
        let pins = pins_from_bzl(&bzl("1.2.3", &hash), "1.2.3").expect("pins");
        for asset in RELEASE_ASSETS {
            assert_eq!(pins.get(asset), Some(hash.as_str()));
        }
    }

    #[test]
    fn pins_from_bzl_is_unreleased_for_other_versions_and_empty_values() {
        let hash = "a".repeat(64);
        assert_eq!(
            pins_from_bzl(&bzl("1.2.3", &hash), "1.2.4").expect("pins"),
            LauncherPins::unreleased()
        );
        assert_eq!(
            pins_from_bzl(&bzl("1.2.3", ""), "1.2.3").expect("pins"),
            LauncherPins::unreleased()
        );
    }

    #[test]
    fn pins_from_bzl_rejects_malformed_values() {
        assert!(matches!(
            pins_from_bzl(&bzl("1.2.3", "XYZ"), "1.2.3"),
            Err(AdoptError::LauncherPins { .. })
        ));
    }

    #[test]
    fn release_pins_are_the_checked_in_pins() {
        let embedded = pins_from_bzl(include_str!("../../prebuilt/pins.bzl"), crate::DX_VERSION)
            .expect("pins");
        assert_eq!(release_pins(crate::DX_VERSION).expect("pins"), embedded);
        assert_eq!(
            release_pins("0.0.0-unreleased").expect("pins"),
            LauncherPins::unreleased()
        );
    }

    #[test]
    fn launchers_share_the_dx_shim_cache_root() {
        let sh = sh();
        let dx = sh.find("cache=\"$DX_CACHE_DIR\"").expect("DX_CACHE_DIR");
        assert!(
            sh.contains(
                "elif [ -n \"${XDG_CACHE_HOME:-}\" ] && rooted \"$XDG_CACHE_HOME\"; then\n"
            )
        );
        let xdg = sh
            .find("cache=\"$XDG_CACHE_HOME/dx\"")
            .expect("XDG_CACHE_HOME");
        let home = sh.find("cache=\"$HOME/.cache/dx\"").expect("HOME");
        assert!(dx < xdg && xdg < home);
        assert!(sh.contains("dir=\"$cache/bin/$VERSION\""));
        let cmd = cmd();
        let home = cmd
            .find("set \"DX_CACHE=%USERPROFILE%\\.cache\\dx\"\r\n")
            .expect("USERPROFILE");
        let xdg = cmd
            .find("call :dxrooted XDG_CACHE_HOME\r\nif not errorlevel 1 set \"DX_CACHE=%XDG_CACHE_HOME%\\dx\"\r\n")
            .expect("XDG_CACHE_HOME");
        let dx = cmd
            .find("call :dxrooted DX_CACHE_DIR\r\nif errorlevel 1 goto badcache\r\nset \"DX_CACHE=%DX_CACHE_DIR%\"\r\n")
            .expect("DX_CACHE_DIR");
        assert!(home < xdg && xdg < dx);
        assert!(cmd.contains("set \"DIR=%DX_CACHE%\\bin\\%VERSION%\"\r\n"));
    }

    #[test]
    fn write_replaces_absent_or_stale_launchers_only() {
        let dir = dx_test_scratch::scratch("dx-launcher-write-").unwrap();
        let first =
            crate::scaffold::entries(|a| write_launcher_files(dir.path(), a)).expect("writes");
        assert_eq!(
            first,
            vec!["tools/dx", "tools/dx.cmd", "tools/bazel", "tools/bazel.bat"]
        );
        let current =
            crate::scaffold::entries(|a| write_launcher_files(dir.path(), a)).expect("current");
        assert_eq!(
            current,
            vec![
                "refused:tools/dx",
                "refused:tools/dx.cmd",
                "refused:tools/bazel",
                "refused:tools/bazel.bat"
            ]
        );
        std::fs::write(dir.path().join(LAUNCHER_SH_REL), "custom\n").expect("edit");
        std::fs::write(
            dir.path().join(LAUNCHER_CMD_REL),
            format!("{}rem edited\r\n", cmd()),
        )
        .expect("edit");
        let second =
            crate::scaffold::entries(|a| write_launcher_files(dir.path(), a)).expect("syncs");
        assert_eq!(
            second,
            vec![
                "tools/dx.cmd",
                "refused:tools/dx",
                "refused:tools/bazel",
                "refused:tools/bazel.bat"
            ]
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(LAUNCHER_SH_REL)).expect("read"),
            "custom\n"
        );
        assert_eq!(
            launcher_state(dir.path(), LAUNCHER_CMD_REL),
            Some(LauncherState::Current)
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(LAUNCHER_CMD_REL))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0);
        }
    }

    #[test]
    fn an_edited_launcher_is_stale_then_rewritten() {
        let dir = dx_test_scratch::scratch("dx-launcher-refresh-").unwrap();
        assert_eq!(
            refresh_launcher_files(dir.path()).expect("none"),
            [] as [String; 0]
        );
        assert!(!dir.path().join(LAUNCHER_SH_REL).exists());
        std::fs::create_dir_all(dir.path().join("tools")).expect("tools");
        std::fs::write(
            dir.path().join(LAUNCHER_SH_REL),
            format!("{}# edited\n", render_launcher_sh()),
        )
        .expect("seed");
        assert_eq!(
            launcher_state(dir.path(), LAUNCHER_SH_REL),
            Some(LauncherState::Stale)
        );
        assert_eq!(stale_launchers(dir.path()), vec!["tools/dx"]);
        let wrote = refresh_launcher_files(dir.path()).expect("refresh");
        assert_eq!(wrote, vec!["tools/dx"]);
        assert!(!dir.path().join(LAUNCHER_CMD_REL).exists());
        assert_eq!(stale_launchers(dir.path()), [] as [String; 0]);
        assert_eq!(
            refresh_launcher_files(dir.path()).expect("current"),
            [] as [String; 0]
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(LAUNCHER_SH_REL))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_launcher_without_exec_bits_is_stale_and_restored() {
        use std::os::unix::fs::PermissionsExt;
        let dir = dx_test_scratch::scratch("dx-launcher-mode-").unwrap();
        write_launcher(dir.path(), LAUNCHER_SH_REL, &sh(), true).expect("sh");
        write_launcher(dir.path(), LAUNCHER_CMD_REL, &cmd(), false).expect("cmd");
        let sh_path = dir.path().join(LAUNCHER_SH_REL);
        std::fs::set_permissions(&sh_path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        assert_eq!(stale_launchers(dir.path()), vec!["tools/dx"]);
        let wrote = refresh_launcher_files(dir.path()).expect("refresh");
        assert_eq!(wrote, vec!["tools/dx"]);
        let mode = std::fs::metadata(&sh_path)
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(stale_launchers(dir.path()), [] as [String; 0]);
    }

    #[test]
    fn custom_launchers_are_not_dx_owned() {
        let dir = dx_test_scratch::scratch("dx-launcher-custom-").unwrap();
        std::fs::create_dir_all(dir.path().join("tools")).expect("tools");
        std::fs::write(
            dir.path().join(LAUNCHER_SH_REL),
            "#!/bin/sh\nset -eu\nroot=$(pwd)\nexec bazel run //:dx -- \"$@\"\n",
        )
        .expect("self-build");
        std::fs::write(
            dir.path().join(LAUNCHER_CMD_REL),
            "@echo off\r\nsetlocal\r\nbazel run //:dx -- %*\r\n",
        )
        .expect("self-build cmd");
        assert_eq!(launcher_state(dir.path(), LAUNCHER_SH_REL), None);
        assert_eq!(launcher_state(dir.path(), LAUNCHER_CMD_REL), None);
        assert_eq!(stale_launchers(dir.path()), [] as [String; 0]);
        assert_eq!(launcher_state(dir.path(), "tools/missing"), None);
        std::fs::write(
            dir.path().join(LAUNCHER_SH_REL),
            "#!/bin/sh\nVERSION=\"$(cat .dx/pins)\"\nexec dx \"$@\"\n",
        )
        .expect("custom with VERSION");
        assert_eq!(launcher_state(dir.path(), LAUNCHER_SH_REL), None);
        assert_eq!(
            refresh_launcher_files(dir.path()).expect("custom kept"),
            [] as [String; 0]
        );
    }

    #[test]
    fn plan_reports_writes_without_writing() {
        let dir = dx_test_scratch::scratch("dx-launcher-plan-").unwrap();
        assert_eq!(
            plan_launcher_files(dir.path(), true).expect("plan"),
            vec!["tools/dx", "tools/dx.cmd", "tools/bazel", "tools/bazel.bat"]
        );
        assert_eq!(
            plan_launcher_files(dir.path(), false).expect("plan"),
            [] as [String; 0]
        );
        assert!(!dir.path().join("tools").exists());
    }

    #[test]
    fn bazel_wrappers_are_written_only_when_absent_or_dx_owned() {
        let dir = dx_test_scratch::scratch("dx-launcher-wrappers-").unwrap();
        std::fs::create_dir_all(dir.path().join("tools")).expect("tools");
        let custom = dir.path().join(BAZEL_WRAPPER_SH_REL);
        std::fs::write(&custom, "exec \"$BAZEL_REAL\" \"$@\"\n").expect("custom");
        let wrote = crate::scaffold::entries(|a| write_launcher_files(dir.path(), a)).expect("w");
        assert!(
            wrote.contains(&"refused:tools/bazel".to_owned()),
            "{wrote:?}"
        );
        assert!(wrote.contains(&"tools/bazel.bat".to_owned()), "{wrote:?}");
        assert_eq!(launcher_state(dir.path(), BAZEL_WRAPPER_SH_REL), None);
        assert_eq!(
            std::fs::read_to_string(&custom).expect("read"),
            "exec \"$BAZEL_REAL\" \"$@\"\n"
        );
        std::fs::write(
            &custom,
            format!("{}echo edited\n", render_bazel_wrapper_sh()),
        )
        .expect("edit");
        let bat = dir.path().join(BAZEL_WRAPPER_BAT_REL);
        std::fs::write(&bat, render_bazel_wrapper_bat().replace("\r\n", "\n")).expect("lf");
        assert_eq!(
            stale_launchers(dir.path()),
            vec!["tools/bazel", "tools/bazel.bat"]
        );
        assert_eq!(
            refresh_launcher_files(dir.path()).expect("refresh"),
            vec!["tools/bazel", "tools/bazel.bat"]
        );
        assert_eq!(
            launcher_state(dir.path(), BAZEL_WRAPPER_SH_REL),
            Some(LauncherState::Current)
        );
        assert_eq!(
            std::fs::read(&bat).expect("bat"),
            render_bazel_wrapper_bat().into_bytes()
        );
    }

    #[test]
    fn the_bat_wrapper_has_crlf_lines_and_runs_the_hook_before_bazel() {
        let bat = render_bazel_wrapper_bat();
        assert!(bat.ends_with("\r\n"));
        assert_eq!(bat.matches('\n').count(), bat.matches("\r\n").count());
        let hook = bat
            .find("call \"%~dp0dx.cmd\" worktree hook bazel -- %* 1>&2\r\n")
            .expect("hook");
        let real = bat.find("\"%BAZEL_REAL%\" %*\r\n").expect("bazel");
        let child = bat
            .find("if defined DX_BAZEL_CHILD goto bazel\r\n")
            .expect("child");
        assert!(child < hook && hook < real);
        assert_eq!(render_bazel_wrapper_sh().matches('\r').count(), 0);
    }

    #[test]
    fn the_repo_bazel_wrapper_is_the_one_dx_init_writes() {
        let repo = std::fs::read_to_string(dx_testing::env_file("DX_REPO_BAZEL_WRAPPER"))
            .expect("tools/bazel");
        assert_eq!(repo, render_bazel_wrapper_sh());
    }

    #[test]
    fn rendered_bazel_wrapper_passes_shellcheck() {
        let shellcheck = dx_testing::env_file("DX_SHELLCHECK");
        let dir = dx_test_scratch::scratch("wrapper-shellcheck").unwrap();
        let script = dir.path().join("bazel");
        std::fs::write(&script, render_bazel_wrapper_sh()).expect("write wrapper");
        let (code, out, err) = run_captured(
            std::process::Command::new(shellcheck)
                .args(["--norc", "--shell=sh", "--severity=style"])
                .arg(&script),
        );
        assert_eq!(code, Some(0), "{out}{err}");
    }

    #[cfg(unix)]
    mod wrapper {
        use super::*;
        use std::path::PathBuf;

        struct Wrapped {
            dir: dx_test_scratch::TempDir,
        }

        impl Wrapped {
            fn new(hook_exit: i32) -> Wrapped {
                let dir = dx_test_scratch::scratch("dx-bazel-wrapper-").unwrap();
                let root = dir.path();
                std::fs::create_dir_all(root.join("tools")).expect("tools");
                write_launcher(root, BAZEL_WRAPPER_SH_REL, &render_bazel_wrapper_sh(), true)
                    .expect("wrapper");
                let log = |name: &str| root.join(name).display().to_string();
                dx_testing::shell_script(
                    &root.join("tools/dx"),
                    &format!(
                        "printf '%s|' \"${{DX_BAZEL_CHILD:-}}\" \"$@\" >> '{}'\necho hook out\nexit {hook_exit}\n",
                        log("hook.log")
                    ),
                );
                dx_testing::shell_script(
                    &root.join("real"),
                    &format!(
                        "printf '%s|' \"${{DX_BAZEL_CHILD:-}}\" \"$@\" >> '{}'\necho bazel out\n",
                        log("real.log")
                    ),
                );
                Wrapped { dir }
            }

            fn path(&self, rel: &str) -> PathBuf {
                self.dir.path().join(rel)
            }

            fn run(&self, env: &[(&str, &str)], args: &[&str]) -> (Option<i32>, String, String) {
                let mut cmd = std::process::Command::new("/bin/sh");
                cmd.arg(self.path(BAZEL_WRAPPER_SH_REL))
                    .args(args)
                    .current_dir(self.dir.path())
                    .env_remove("DX_BAZEL_CHILD")
                    .env("BAZEL_REAL", self.path("real"));
                for (key, value) in env {
                    cmd.env(key, value);
                }
                run_captured(&mut cmd)
            }

            fn log(&self, name: &str) -> String {
                std::fs::read_to_string(self.path(name)).unwrap_or_default()
            }
        }

        #[test]
        fn the_hook_runs_first_and_bazel_gets_the_arguments_unchanged() {
            let wrapped = Wrapped::new(0);
            let args = ["build", "", "--define=a=b c", "//x:y"];
            let (code, out, err) = wrapped.run(&[], &args);
            assert_eq!((code, out.as_str()), (Some(0), "bazel out\n"), "{err}");
            assert_eq!(err, "hook out\n");
            assert_eq!(
                wrapped.log("hook.log"),
                "1|worktree|hook|bazel|--|build||--define=a=b c|//x:y|"
            );
            assert_eq!(wrapped.log("real.log"), "|build||--define=a=b c|//x:y|");
        }

        #[test]
        fn a_refusal_or_a_stop_from_the_hook_stops_bazel_with_its_code() {
            assert!(render_bazel_wrapper_sh().contains("77 | 130 | 143) exit"));
            for hook_exit in [77, 130, 143] {
                let wrapped = Wrapped::new(hook_exit);
                let (code, _, _) = wrapped.run(&[], &["clean"]);
                assert_eq!(code, Some(hook_exit));
                assert_eq!(wrapped.log("real.log"), "");
            }
        }

        #[test]
        fn any_other_hook_failure_warns_and_runs_bazel() {
            for hook_exit in [1, 2, 3, 126] {
                let wrapped = Wrapped::new(hook_exit);
                let (code, out, err) = wrapped.run(&[], &["build"]);
                assert_eq!((code, out.as_str()), (Some(0), "bazel out\n"), "{err}");
                assert_eq!(
                    err,
                    format!(
                        "hook out\ntools/bazel: tools/dx worktree hook bazel failed (exit {hook_exit}); running Bazel without it\n"
                    )
                );
                assert_eq!(wrapped.log("real.log"), "|build|");
            }
        }

        #[test]
        fn a_bazel_child_of_dx_skips_the_hook_and_a_missing_dx_warns() {
            let wrapped = Wrapped::new(77);
            let (code, _, err) = wrapped.run(&[("DX_BAZEL_CHILD", "1")], &["info"]);
            assert_eq!(code, Some(0), "{err}");
            assert_eq!(wrapped.log("hook.log"), "");
            assert_eq!(wrapped.log("real.log"), "1|info|");
            std::fs::remove_file(wrapped.path("tools/dx")).expect("rm");
            let (code, _, err) = wrapped.run(&[], &["info"]);
            assert_eq!(code, Some(0), "{err}");
            assert!(err.contains("failed (exit 127); running Bazel"), "{err}");
            assert_eq!(wrapped.log("real.log"), "1|info||info|");
        }

        #[test]
        fn without_bazelisk_the_wrapper_names_what_is_missing() {
            let wrapped = Wrapped::new(0);
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.arg(wrapped.path(BAZEL_WRAPPER_SH_REL));
            let (code, _, err) = run_captured(cmd.arg("info").env_remove("BAZEL_REAL"));
            assert_ne!(code, Some(0));
            assert!(err.contains("Bazelisk"), "{err}");
            assert_eq!(wrapped.log("hook.log"), "");
        }
    }

    #[cfg(unix)]
    mod run {
        use super::*;
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        const PAYLOAD: &str = "#!/bin/sh\necho ran \"$@\"\n";

        fn sha_of(path: &Path) -> String {
            dx_digest::sha256_hex(&std::fs::read(path).expect("reads"))
        }

        const UNAME_LINUX: &str =
            "#!/bin/sh\ncase \"$1\" in\n  -s) echo Linux ;;\n  -m) echo x86_64 ;;\nesac\n";

        fn applet_dir() -> std::path::PathBuf {
            dx_testing::env_files("DX_COREUTILS")[0]
                .parent()
                .expect("applet directory")
                .to_path_buf()
        }

        struct Fixture {
            _guard: Box<dyn std::any::Any>,
            base: std::path::PathBuf,
        }

        impl Fixture {
            fn new(name: &str, curl_ok: bool, pinned_sha: Option<&str>) -> Self {
                let dir = dx_test_scratch::scratch(name).unwrap();
                let root = dir.path().join("repo");
                std::fs::create_dir_all(root.join(".dx")).expect("dx dir");
                std::fs::create_dir_all(dir.path().join("stub")).expect("stub dir");
                std::fs::create_dir_all(dir.path().join("home")).expect("home");
                let payload = dir.path().join("payload");
                std::fs::write(&payload, PAYLOAD).expect("payload");
                let sha = sha_of(&payload);
                std::fs::write(dir.path().join("sidecar"), format!("{sha}  dx\n")).expect("sha");
                let pin = pinned_sha.map_or(sha, str::to_owned);
                let pins = if pin.is_empty() {
                    LauncherPins::unreleased()
                } else {
                    pinned(&pin)
                };
                write_version_pins(&root, "1.2.3", &pins).expect("pins");
                std::fs::write(
                    root.join("MODULE.bazel"),
                    "module(name = \"consumer\")\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\n",
                )
                .expect("module");
                let curl = dir.path().join("stub/curl");
                let body = if curl_ok {
                    "#!/bin/sh\necho call >> \"$STUB_LOG\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = -o ]; then out=\"$2\"; fi\n  url=\"$1\"\n  shift\ndone\necho \"$url\" >> \"$STUB_LOG.url\"\ncase \"$url\" in\n  *.sha256) cp \"$STUB_SIDECAR\" \"$out\" ;;\n  *) cp \"$STUB_PAYLOAD\" \"$out\" ;;\nesac\n"
                } else {
                    "#!/bin/sh\necho call >> \"$STUB_LOG\"\nexit 6\n"
                };
                dx_testing::executable_script(&curl, body);
                write_launcher_files(&root, &mut Applied::default()).expect("launcher");
                let fx = Self {
                    base: dir.path().to_path_buf(),
                    _guard: Box::new(dir),
                };
                fx.stub("uname", UNAME_LINUX);
                fx.stub("bazel", "#!/bin/sh\necho \"$@\" >> \"$STUB_LOG.bazel\"\n");
                fx
            }

            fn set_module(&self, text: &str) {
                std::fs::write(self.base.join("repo/MODULE.bazel"), text).expect("module");
            }

            fn bazel_calls(&self) -> Vec<String> {
                std::fs::read_to_string(self.base.join("calls.bazel"))
                    .map(|text| text.lines().map(str::to_owned).collect())
                    .unwrap_or_default()
            }

            fn assert_via_bazel(&self, args: &[&str]) -> String {
                let (code, out, err) = self.run(args);
                assert_eq!(code, Some(0), "{out}{err}");
                assert!(out.is_empty(), "{out}{err}");
                assert!(
                    err.starts_with("dx: ")
                        && err.ends_with(", building from source through Bazel\n"),
                    "{err}"
                );
                let want = format!("run @rules_dx//dx/launch:dx -- {}", args.join(" "));
                assert_eq!(self.bazel_calls(), vec![want]);
                assert!(self.cached().is_empty(), "{:?}", self.cached());
                err
            }

            fn run(&self, args: &[&str]) -> (Option<i32>, String, String) {
                self.run_in(&self.base, args)
            }

            fn run_in(
                &self,
                cwd: &std::path::Path,
                args: &[&str],
            ) -> (Option<i32>, String, String) {
                self.run_env(cwd, &[], args)
            }

            fn run_env(
                &self,
                cwd: &std::path::Path,
                envs: &[(&str, &str)],
                args: &[&str],
            ) -> (Option<i32>, String, String) {
                let base = &self.base;
                run_captured(
                    Command::new("/bin/sh")
                        .arg(base.join("repo/tools/dx"))
                        .current_dir(cwd)
                        .args(args)
                        .env_clear()
                        .env(
                            "PATH",
                            format!("{}:{}", base.join("stub").display(), applet_dir().display()),
                        )
                        .env("HOME", base.join("home"))
                        .env("USERPROFILE", base.join("home"))
                        .env("STUB_LOG", base.join("calls"))
                        .env("STUB_PAYLOAD", base.join("payload"))
                        .env("STUB_SIDECAR", base.join("sidecar"))
                        .envs(envs.iter().copied()),
                )
            }

            fn stub(&self, name: &str, body: &str) {
                let path = self.base.join("stub").join(name);
                dx_testing::executable_script(&path, body);
            }

            fn stub_musl(&self) {
                self.stub("getconf", "#!/bin/sh\nexit 1\n");
                self.stub("ldd", "#!/bin/sh\necho 'musl libc (x86_64)'\n");
            }

            fn set_pin(&self, text: &str) {
                std::fs::write(self.base.join("repo/.dx/pins"), text).expect("pin");
            }

            fn rewrite_launcher(&self, from: &str, to: &str) {
                let path = self.base.join("repo/tools/dx");
                let text = std::fs::read_to_string(&path).expect("read launcher");
                assert!(text.contains(from), "launcher template lost {from:?}");
                dx_testing::executable_script(&path, &text.replacen(from, to, 1));
            }

            fn downloads(&self) -> usize {
                std::fs::read_to_string(self.base.join("calls"))
                    .map_or(0, |text| text.lines().count())
            }

            fn cached(&self) -> Vec<String> {
                std::fs::read_dir(self.base.join("home/.cache/dx/bin/1.2.3"))
                    .map(|entries| {
                        entries
                            .flatten()
                            .map(|e| e.file_name().to_string_lossy().into_owned())
                            .collect()
                    })
                    .unwrap_or_default()
            }
        }

        impl Fixture {
            /// A second checkout of the same repo whose launcher prints `slot ARGS`.
            fn add_slot(&self, with_git: bool) -> std::path::PathBuf {
                let slot = self.base.join("slot");
                std::fs::create_dir_all(slot.join(".dx")).expect("slot dx");
                std::fs::create_dir_all(slot.join("tools")).expect("slot tools");
                std::fs::create_dir_all(slot.join("sub")).expect("slot sub");
                std::fs::write(slot.join(".dx/pins"), "9.9.9\n").expect("slot pin");
                let launcher = slot.join("tools/dx");
                dx_testing::executable_script(&launcher, "#!/bin/sh\necho slot \"$@\"\n");
                if with_git {
                    let common = format!("{}/repo/.git", self.base.display());
                    self.stub(
                        "git",
                        &format!(
                            "#!/bin/sh\necho git >> \"$STUB_LOG.git\"\ncase \"$PWD\" in\n  */repo) echo .git ;;\n  */slot*) echo {common} ;;\n  *) echo \"$PWD/.other\" ;;\nesac\n"
                        ),
                    );
                    std::fs::create_dir_all(self.base.join("repo/.git")).expect("git dir");
                }
                slot
            }

            fn git_calls(&self) -> usize {
                std::fs::read_to_string(self.base.join("calls.git"))
                    .map_or(0, |text| text.lines().count())
            }
        }

        #[test]
        fn hands_off_to_the_slot_launcher_before_the_pin_check() {
            let fx = Fixture::new("dx-launcher-handoff-", true, None);
            let slot = fx.add_slot(true);
            std::fs::write(fx.base.join("repo/.dx/pins"), "0.0.1\n").expect("stale pin");
            let (code, out, err) = fx.run_in(&slot.join("sub"), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "slot status\n"), "{err}");
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn does_not_hand_off_to_another_repo_or_without_git() {
            let fx = Fixture::new("dx-launcher-nohandoff-", true, None);
            let slot = fx.add_slot(true);
            fx.stub(
                "git",
                "#!/bin/sh\ncase \"$PWD\" in\n  */repo) echo .git ;;\n  *) echo \"$PWD/.git\" ;;\nesac\n",
            );
            let (code, out, err) = fx.run_in(&slot, &["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            std::fs::remove_file(fx.base.join("stub/git")).expect("rm git");
            let (code, out, err) = fx.run_in(&slot, &["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
        }

        #[test]
        fn hooks_and_own_checkout_never_start_git() {
            let fx = Fixture::new("dx-launcher-nogit-", true, None);
            let slot = fx.add_slot(true);
            let (code, out, err) = fx.run_in(&slot, &["worktree", "hook", "guard"]);
            assert_eq!(
                (code, out.as_str()),
                (Some(0), "ran worktree hook guard\n"),
                "{err}"
            );
            let (code, out, err) = fx.run_in(&fx.base.join("repo"), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.git_calls(), 0);
        }

        #[test]
        fn a_lost_mv_race_runs_the_installed_binary() {
            let fx = Fixture::new("sh-mv-race", true, None);
            fx.stub(
                "mv",
                "#!/bin/sh\nprintf '#!/bin/sh\\necho raced \"$@\"\\nexit 7\\n' > \"$2\"\nchmod +x \"$2\"\nexit 1\n",
            );
            let (code, out, _) = fx.run(&["a"]);
            assert_eq!((code, out.trim()), (Some(7), "raced a"));
        }

        #[test]
        fn a_failed_mv_without_an_installed_binary_fails() {
            let fx = Fixture::new("sh-mv-fail", true, None);
            fx.stub("mv", "#!/bin/sh\nexit 1\n");
            let (code, _, _) = fx.run(&["a"]);
            assert_ne!(code, Some(0));
        }

        #[test]
        fn musl_and_old_glibc_hosts_fail_before_downloading() {
            let fx = Fixture::new("sh-musl", true, None);
            fx.stub_musl();
            let (code, _, err) = fx.run(&["status"]);
            assert_eq!(code, Some(1), "{err}");
            assert!(
                err.contains("glibc 2.28 or newer") && err.contains("musl"),
                "{err}"
            );
            assert_eq!(fx.downloads(), 0);
            fx.stub("getconf", "#!/bin/sh\necho 'glibc 2.17'\n");
            let (code, _, err) = fx.run(&["status"]);
            assert_eq!(code, Some(1), "{err}");
            assert!(err.contains("glibc 2.28 or newer"), "{err}");
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn the_bazel_wrapper_runs_bazel_when_the_launcher_cannot_run_dx() {
            let fx = Fixture::new("sh-wrapper-no-dx", true, None);
            let repo = fx.base.join("repo");
            write_launcher(
                &repo,
                BAZEL_WRAPPER_SH_REL,
                &render_bazel_wrapper_sh(),
                true,
            )
            .expect("wrapper");
            let real = fx.base.join("real");
            dx_testing::executable_script(&real, PAYLOAD);
            let home = fx.base.join("home");
            let wrapper = |envs: &[(&str, &std::path::Path)]| {
                run_captured(
                    Command::new("/bin/sh")
                        .arg(repo.join(BAZEL_WRAPPER_SH_REL))
                        .current_dir(&repo)
                        .arg("info")
                        .env_clear()
                        .env(
                            "PATH",
                            format!(
                                "{}:{}",
                                fx.base.join("stub").display(),
                                applet_dir().display()
                            ),
                        )
                        .env("BAZEL_REAL", &real)
                        .env("STUB_LOG", fx.base.join("calls"))
                        .envs(envs.iter().copied()),
                )
            };
            let ran = |envs: &[(&str, &std::path::Path)], why: &str| {
                let (code, out, err) = wrapper(envs);
                assert_eq!((code, out.as_str()), (Some(0), "ran info\n"), "{err}");
                assert!(err.contains(why), "{err}");
                assert!(
                    err.contains("failed (exit 1); running Bazel without it"),
                    "{err}"
                );
            };
            ran(&[], "HOME is not set");
            fx.stub_musl();
            ran(&[("HOME", &home)], "musl");
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn new_glibc_and_unknown_hosts_proceed() {
            let fx = Fixture::new("sh-glibc-ok", true, None);
            fx.stub("getconf", "#!/bin/sh\necho 'glibc 2.31'\n");
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            let fx = Fixture::new("sh-glibc-unknown", true, None);
            fx.stub("getconf", "#!/bin/sh\nexit 1\n");
            let (code, _, err) = fx.run(&["status"]);
            assert_eq!(code, Some(0), "{err}");
        }

        #[test]
        fn downloads_once_then_only_execs() {
            let fx = Fixture::new("dx-launcher-run-", true, None);
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.downloads(), 1, "the sidecar is never fetched");
            assert_eq!(fx.cached(), vec!["dx-linux-x86_64"]);
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.downloads(), 1, "cached run must not download");
        }

        #[test]
        fn a_relative_xdg_cache_home_is_skipped() {
            let fx = Fixture::new("dx-launcher-rel-xdg-", true, None);
            let (code, out, err) = fx.run_env(&fx.base, &[("XDG_CACHE_HOME", "rel")], &["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.cached(), vec!["dx-linux-x86_64"]);
            assert!(!fx.base.join("rel").exists());
        }

        #[test]
        fn a_relative_dx_cache_dir_is_rejected() {
            let fx = Fixture::new("dx-launcher-rel-dir-", true, None);
            let (code, out, err) = fx.run_env(&fx.base, &[("DX_CACHE_DIR", "rel")], &["status"]);
            assert_eq!(code, Some(1), "{out}{err}");
            assert!(
                err.contains("DX_CACHE_DIR must be an absolute path, got 'rel'"),
                "{err}"
            );
            assert_eq!(fx.downloads(), 0);
            assert!(!fx.base.join("rel").exists());
        }

        #[test]
        fn a_cached_binary_that_cannot_run_fails_without_a_download() {
            let fx = Fixture::new("dx-launcher-noexec-", false, None);
            let dir = fx.base.join("home/.cache/dx/bin/1.2.3");
            std::fs::create_dir_all(&dir).expect("cache dir");
            let bin = dir.join("dx-linux-x86_64");
            std::fs::write(&bin, PAYLOAD).expect("cached");
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o644)).expect("chmod");
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!(code, Some(1), "{out}{err}");
            assert!(out.is_empty(), "{out}");
            assert!(err.contains("noexec mount"), "{err}");
            assert!(err.contains("DX_CACHE_DIR"), "{err}");
            assert!(
                err.contains("bazel run @rules_dx//dx/launch:dx -- <your arguments>"),
                "{err}"
            );
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn a_download_that_cannot_run_is_not_fetched_again() {
            let fx = Fixture::new("dx-launcher-noexec-mv-", true, None);
            fx.stub("mv", "#!/bin/sh\ncp \"$1\" \"$2\"\nchmod 644 \"$2\"\n");
            for _ in 0..2 {
                let (code, out, err) = fx.run(&["status"]);
                assert_eq!(code, Some(1), "{out}{err}");
                assert!(err.contains("noexec mount"), "{err}");
            }
            assert_eq!(fx.downloads(), 1);
        }

        #[test]
        fn a_swapped_binary_with_a_matching_sidecar_is_refused() {
            let fx = Fixture::new("dx-launcher-swap-", true, None);
            let original = fx.base.join("original");
            std::fs::write(&original, "#!/bin/sh\necho original\n").expect("original");
            let pin = sha_of(&original);
            fx.set_pin(&format!("1.2.3 {pin} dx-linux-x86_64\n"));
            let (code, out, err) = fx.run(&["version"]);
            assert_eq!(code, Some(1), "{out}{err}");
            assert!(out.is_empty(), "{out}");
            assert!(err.contains("sha256 mismatch"), "{err}");
            assert!(err.contains(&pin), "{err}");
            assert!(fx.cached().is_empty(), "{:?}", fx.cached());
            assert_eq!(fx.downloads(), 1);
        }

        #[test]
        fn an_empty_sha256_pin_runs_through_bazel_before_download() {
            let fx = Fixture::new("dx-launcher-nosha-", true, Some(""));
            fx.assert_via_bazel(&["check", "//..."]);
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn an_empty_sha256_pin_still_runs_a_cached_binary() {
            let fx = Fixture::new("dx-launcher-nosha-cached-", true, Some(""));
            let dir = fx.base.join("home/.cache/dx/bin/1.2.3");
            std::fs::create_dir_all(&dir).expect("cache dir");
            let bin = dir.join("dx-linux-x86_64");
            dx_testing::executable_script(&bin, PAYLOAD);
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn wrong_sha_refuses_to_run_and_caches_nothing() {
            let fx = Fixture::new("dx-launcher-sha-", true, Some(&"0".repeat(64)));
            let (code, out, err) = fx.run(&["version"]);
            assert_eq!(code, Some(1));
            assert!(out.is_empty(), "{out}");
            assert!(err.contains("sha256 mismatch"), "{err}");
            assert!(err.contains("refusing to run"), "{err}");
            assert!(fx.cached().is_empty(), "{:?}", fx.cached());
        }

        fn without_bazel(fx: &Fixture, bazelisk_sha: &str) {
            std::fs::remove_file(fx.base.join("stub/bazel")).expect("rm bazel");
            let key = "BAZELISK_SHA256_LINUX_AMD64=";
            let line = BAZELISK_PIN
                .lines()
                .find(|line| line.starts_with(key))
                .expect("pin line");
            fx.rewrite_launcher(line, &format!("{key}{bazelisk_sha}"));
            fx.set_module("module(name = \"consumer\")\n");
        }

        #[test]
        fn a_missing_bazel_is_replaced_by_the_pinned_bazelisk() {
            let fx = Fixture::new("dx-launcher-bazelisk-", true, None);
            let fake = "#!/bin/sh\necho \"$@\" >> \"$STUB_LOG.bazel\"\n";
            std::fs::write(fx.base.join("payload"), fake).expect("payload");
            without_bazel(&fx, &sha_of(&fx.base.join("payload")));
            let (code, out, err) = fx.run(&["check"]);
            assert_eq!(code, Some(0), "{out}{err}");
            assert!(err.contains("fetching Bazelisk"), "{err}");
            assert_eq!(
                fx.bazel_calls(),
                vec!["run @rules_dx//dx/launch:dx -- check".to_owned()]
            );
            let urls = std::fs::read_to_string(fx.base.join("calls.url")).expect("urls");
            assert!(
                urls.contains("/bazelbuild/bazelisk/releases/download/v")
                    && urls.contains("/bazelisk-linux-amd64"),
                "{urls}"
            );
            assert!(fx.base.join("home/.cache/dx/bazelisk").is_dir());
        }

        #[test]
        fn a_bazelisk_with_the_wrong_sha_is_not_used() {
            let fx = Fixture::new("dx-launcher-bazelisk-sha-", true, None);
            without_bazel(&fx, &"0".repeat(64));
            let (code, _, err) = fx.run(&["check"]);
            assert_ne!(code, Some(0), "{err}");
            assert!(err.contains("does not match its pinned sha256"), "{err}");
            assert!(fx.bazel_calls().is_empty());
            let dir = fx.base.join("home/.cache/dx/bazelisk");
            let found: Vec<_> = walk(&dir);
            assert!(found.is_empty(), "{found:?}");
        }

        fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return Vec::new();
            };
            entries
                .flatten()
                .flat_map(|entry| {
                    let path = entry.path();
                    if path.is_dir() {
                        walk(&path)
                    } else {
                        vec![path]
                    }
                })
                .collect()
        }

        #[test]
        fn offline_without_a_cached_binary_runs_through_bazel() {
            let fx = Fixture::new("dx-launcher-offline-", false, None);
            fx.assert_via_bazel(&["check", "//..."]);
            assert_eq!(fx.downloads(), 1);
        }

        #[test]
        fn a_module_bump_without_new_pins_runs_through_bazel() {
            let fx = Fixture::new("dx-launcher-bump-", true, None);
            fx.set_module("bazel_dep(name = \"rules_dx\", version = \"1.2.4\")\n");
            fx.assert_via_bazel(&["check", "//..."]);
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn a_module_bump_runs_direct_once_pins_are_refreshed() {
            let fx = Fixture::new("dx-launcher-refreshed-", true, None);
            fx.set_module("bazel_dep(name = \"rules_dx\", version = \"1.2.4\")\n");
            fx.assert_via_bazel(&["check", "//..."]);
            let sha = sha_of(&fx.base.join("payload"));
            fx.set_pin(&format!("1.2.4 {sha} dx-linux-x86_64\n"));
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.downloads(), 1);
            assert_eq!(fx.bazel_calls().len(), 1, "no new Bazel call");
        }

        #[test]
        fn a_missing_module_file_runs_through_bazel() {
            let fx = Fixture::new("dx-launcher-nomodule-", true, None);
            std::fs::remove_file(fx.base.join("repo/MODULE.bazel")).expect("remove module");
            fx.assert_via_bazel(&["check", "//..."]);
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn modules_the_launcher_cannot_read_run_through_bazel() {
            for (i, text) in [
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nlocal_path_override(module_name = \"rules_dx\", path = \"x\")\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\n",
                "bazel_dep(\n    name = \"rules_dx\",\n    version = \"1.2.3\",\n)\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3&x\")\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2\\\"3\")\n",
                "bazel_dep(name = \"rules_dx\")\n",
                "bazel_dep(\n    name = \"rules_dx\",\n    version = \"1.2.3\",\n",
                "  bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\n",
            ]
            .into_iter()
            .enumerate()
            {
                let fx = Fixture::new(&format!("dx-launcher-module{i}-"), true, None);
                fx.set_module(text);
                fx.assert_via_bazel(&["check", "//..."]);
                assert_eq!(fx.downloads(), 0, "{text}");
            }
        }

        #[test]
        fn modules_with_repo_name_comments_or_several_lines_run_direct() {
            for (i, text) in [
                "bazel_dep(\n    name = \"rules_dx\",\n    version = \"1.2.3\",\n)\n",
                "bazel_dep(\n    name = \"rules_dx\",  # the rules\n    # pinned by dx upgrade\n    version = \"1.2.3\",\n    repo_name = \"dx\",\n)\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\", repo_name = \"dx\")\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\")  # pinned\n",
                "# bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\nbazel_dep(name = \"rules_go\", version = \"0.50.0\")\nbazel_dep(version = \"1.2.3\", name = \"rules_dx\")\n",
            ]
            .into_iter()
            .enumerate()
            {
                let fx = Fixture::new(&format!("dx-launcher-moduleok{i}-"), true, None);
                fx.set_module(text);
                let (code, out, err) = fx.run(&["status"]);
                assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{text}{err}");
                assert_eq!(fx.bazel_calls(), [] as [String; 0], "{text}");
            }
        }

        #[test]
        fn a_mirror_base_url_replaces_github() {
            let fx = Fixture::new("dx-launcher-mirror-", true, None);
            let urls = fx.base.join("calls.url");
            let mirror = [("DX_RELEASE_BASE_URL", "https://mirror.example/dx//")];
            let (code, out, err) = fx.run_env(&fx.base, &mirror, &["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(
                std::fs::read_to_string(&urls).expect("urls"),
                "https://mirror.example/dx/v1.2.3/dx-linux-x86_64\n"
            );
            assert_eq!(fx.cached(), vec!["dx-linux-x86_64"]);
        }

        #[test]
        fn a_base_url_the_dx_shim_would_refuse_fails_before_downloading() {
            for (i, base) in [
                "http://mirror.example/dx",
                "http://localhost@mirror.example/dx",
                "http://127.0.0.1.mirror.example/dx",
                "ftp://mirror.example/dx",
                "https://",
            ]
            .into_iter()
            .enumerate()
            {
                let fx = Fixture::new(&format!("dx-launcher-badbase{i}-"), true, None);
                let env = [("DX_RELEASE_BASE_URL", base)];
                let (code, out, err) = fx.run_env(&fx.base, &env, &["status"]);
                assert_eq!(code, Some(1), "{base}: {out}{err}");
                assert!(
                    err.starts_with(&format!(
                        "dx: DX_RELEASE_BASE_URL must use https:// (http:// only to 127.0.0.1, [::1] or localhost), got '{base}'\n"
                    )),
                    "{err}"
                );
                assert_eq!(fx.downloads(), 0, "{base}");
                assert_eq!(fx.bazel_calls(), [] as [String; 0], "{base}");
            }
            for (i, base) in [
                "http://127.0.0.1:8080/dx",
                "http://[::1]",
                "http://localhost/",
            ]
            .into_iter()
            .enumerate()
            {
                let fx = Fixture::new(&format!("dx-launcher-localbase{i}-"), true, None);
                let env = [("DX_RELEASE_BASE_URL", base)];
                let (code, out, err) = fx.run_env(&fx.base, &env, &["status"]);
                assert_eq!(
                    (code, out.as_str()),
                    (Some(0), "ran status\n"),
                    "{base}: {err}"
                );
            }
        }

        #[test]
        fn a_module_dep_without_a_final_newline_runs_direct() {
            let fx = Fixture::new("dx-launcher-modulenonl-", true, None);
            fx.set_module("bazel_dep(name = \"rules_dx\", version = \"1.2.3\")");
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.bazel_calls(), [] as [String; 0]);
        }

        #[test]
        fn a_module_dep_with_trailing_cr_still_pins_the_version() {
            let fx = Fixture::new("dx-launcher-modulecr-", true, None);
            fx.set_module(
                "module(name = \"c\")\r\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")  \r\n",
            );
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.bazel_calls(), [] as [String; 0]);
        }

        #[test]
        fn a_pins_file_for_another_version_runs_through_bazel() {
            let fx = Fixture::new("dx-launcher-oldpins-", true, None);
            let pin = sha_of(&fx.base.join("payload"));
            fx.set_pin(&format!("1.2.2 {pin} dx-linux-x86_64\n"));
            fx.assert_via_bazel(&["check", "//..."]);
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn curl_download_has_connect_and_stall_limits() {
            let fx = Fixture::new("dx-launcher-curl-limits-", false, None);
            let args = fx.base.join("curl-args");
            fx.stub(
                "curl",
                &format!(
                    "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nexit 6\n",
                    args.display()
                ),
            );
            fx.assert_via_bazel(&["version"]);
            let args = std::fs::read_to_string(&args).expect("curl args");
            let joined = args.lines().collect::<Vec<_>>().join(" ");
            assert!(
                joined
                    .contains("--connect-timeout 20 --speed-limit 1024 --speed-time 30 --retry 3"),
                "{joined}"
            );
            assert!(!joined.contains("--max-time"), "{joined}");
        }

        #[test]
        fn wget_download_has_timeout_and_tries_without_curl() {
            let fx = Fixture::new("dx-launcher-wget-limits-", false, None);
            std::fs::remove_file(fx.base.join("stub/curl")).expect("drop curl");
            let args = fx.base.join("wget-args");
            fx.stub(
                "wget",
                &format!(
                    "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nexit 8\n",
                    args.display()
                ),
            );
            fx.assert_via_bazel(&["version"]);
            let args = std::fs::read_to_string(&args).expect("wget args");
            let joined = args.lines().collect::<Vec<_>>().join(" ");
            assert!(joined.contains("--timeout=30 --tries=3"), "{joined}");
        }

        const UNAME_ROSETTA: &str =
            "#!/bin/sh\ncase \"$1\" in\n  -s) echo Darwin ;;\n  -m) echo x86_64 ;;\nesac\n";

        const ROSETTA_KEYS: [&str; 2] = ["hw.optional.arm64", "sysctl.proc_translated"];

        fn sysctl_stub(on: Option<&str>) -> String {
            let on = on.unwrap_or("none");
            format!(
                r#"#!/bin/sh
on='{on}'
n=0
if [ $# -eq 2 ] && [ "$1" = -n ]; then
  n=1
  shift
fi
if [ $# -ne 1 ]; then
  echo "sysctl: usage" >&2
  exit 1
fi
case "$1" in
  hw.optional.arm64 | sysctl.proc_translated) ;;
  *)
    echo "sysctl: unknown oid '$1'" >&2
    exit 1
    ;;
esac
if [ "$1" = "$on" ]; then v=1; else v=0; fi
if [ $n -eq 1 ]; then echo "$v"; else echo "$1: $v"; fi
"#
            )
        }

        #[test]
        fn rosetta_on_apple_silicon_runs_the_arm64_binary() {
            for (name, key) in [
                ("dx-launcher-rosetta-arm64-", ROSETTA_KEYS[0]),
                ("dx-launcher-rosetta-translated-", ROSETTA_KEYS[1]),
            ] {
                let fx = Fixture::new(name, true, None);
                fx.stub("uname", UNAME_ROSETTA);
                fx.stub("sysctl", &sysctl_stub(Some(key)));
                let (code, out, err) = fx.run(&["version"]);
                assert_eq!(
                    (code, out.as_str()),
                    (Some(0), "ran version\n"),
                    "{key}: {err}"
                );
                assert_eq!(fx.cached(), vec!["dx-macos-arm64"], "{key}");
            }
        }

        #[test]
        fn intel_mac_runs_the_x86_64_binary() {
            for (name, body) in [
                ("dx-launcher-intel-mac-", sysctl_stub(None)),
                (
                    "dx-launcher-intel-mac-broken-",
                    "#!/bin/sh\nexit 1\n".to_owned(),
                ),
            ] {
                let fx = Fixture::new(name, true, None);
                fx.stub("uname", UNAME_ROSETTA);
                fx.stub("sysctl", &body);
                let (code, out, err) = fx.run(&["version"]);
                assert_eq!(
                    (code, out.as_str()),
                    (Some(0), "ran version\n"),
                    "{name}: {err}"
                );
                assert_eq!(fx.cached(), vec!["dx-macos-x86_64"], "{name}");
            }
        }

        #[test]
        fn rosetta_detection_needs_the_exact_key_and_dash_n() {
            let changes = [
                (ROSETTA_KEYS[0], "hw.optional.arm65", ROSETTA_KEYS[0]),
                (ROSETTA_KEYS[1], "sysctl.proc_translatd", ROSETTA_KEYS[1]),
                ("sysctl -n \"$key\"", "sysctl \"$key\"", ROSETTA_KEYS[0]),
            ];
            for (i, (from, to, on)) in changes.into_iter().enumerate() {
                let fx = Fixture::new(&format!("dx-launcher-rosetta-neg{i}-"), true, None);
                fx.stub("uname", UNAME_ROSETTA);
                fx.stub("sysctl", &sysctl_stub(Some(on)));
                fx.rewrite_launcher(from, to);
                let (code, out, err) = fx.run(&["version"]);
                assert_eq!(
                    (code, out.as_str()),
                    (Some(0), "ran version\n"),
                    "{from} -> {to}: {err}"
                );
                assert_eq!(fx.cached(), vec!["dx-macos-x86_64"], "{from} -> {to}");
            }
        }

        #[test]
        fn msys_downloads_the_windows_binary_into_the_userprofile_cache() {
            let fx = Fixture::new("dx-launcher-msys-", true, None);
            fx.stub(
                "uname",
                "#!/bin/sh\ncase \"$1\" in -s) echo MINGW64_NT-10.0 ;; *) echo x86_64 ;; esac\n",
            );
            fx.stub("cygpath", "#!/bin/sh\necho \"$2\"\n");
            fx.stub("cmd.exe", "#!/bin/sh\necho cmd >> \"$STUB_LOG\"\n");
            let (code, out, err) = fx.run(&["a&b", "c|d", "^e", "%PATH%"]);
            assert_eq!(
                (code, out.as_str()),
                (Some(0), "ran a&b c|d ^e %PATH%\n"),
                "{err}"
            );
            assert_eq!(fx.downloads(), 1);
            assert_eq!(fx.cached(), vec!["dx-windows-x86_64.exe"]);
        }

        #[test]
        fn a_missing_pins_file_runs_through_bazel() {
            let fx = Fixture::new("dx-launcher-nopin-", true, None);
            std::fs::remove_file(fx.base.join("repo/.dx/pins")).expect("remove pin");
            let err = fx.assert_via_bazel(&["version"]);
            assert_eq!(
                err,
                "dx: no pinned binary for linux-x86_64 at 1.2.3, building from source through Bazel\n"
            );
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn a_failed_download_names_the_url_and_exit_code() {
            let fx = Fixture::new("dx-launcher-fetch-reason-", false, None);
            let err = fx.assert_via_bazel(&["version"]);
            assert_eq!(
                err,
                "dx: download of https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/dx-linux-x86_64 failed (exit 6), building from source through Bazel\n"
            );
            assert_eq!(fx.downloads(), 1);
        }

        #[test]
        fn an_empty_pins_file_runs_through_bazel() {
            let fx = Fixture::new("dx-launcher-emptypin-", true, None);
            fx.set_pin("");
            fx.assert_via_bazel(&["version"]);
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn the_version_and_hash_come_from_the_pin_file() {
            let fx = Fixture::new("dx-launcher-pinfile-", true, None);
            let pin = sha_of(&fx.base.join("payload"));
            fx.set_pin(&format!("1.2.3 {pin} dx-linux-x86_64\r\n"));
            let (code, out, err) = fx.run(&["status"]);
            assert_eq!((code, out.as_str()), (Some(0), "ran status\n"), "{err}");
            assert_eq!(fx.cached(), vec!["dx-linux-x86_64"]);
        }
    }

    #[cfg(windows)]
    mod run_cmd {
        use super::*;
        use std::process::Command;

        fn arch() -> &'static str {
            if std::env::var("PROCESSOR_ARCHITECTURE")
                .is_ok_and(|a| a.eq_ignore_ascii_case("ARM64"))
            {
                "arm64"
            } else {
                "x86_64"
            }
        }

        fn sha_of(path: &Path) -> String {
            let (code, out, err) = run_captured(
                Command::new("certutil")
                    .arg("-hashfile")
                    .arg(path)
                    .arg("SHA256"),
            );
            assert_eq!(code, Some(0), "{out}{err}");
            out.lines().nth(1).expect("digest line").replace(' ', "")
        }

        struct Fixture {
            _guard: Box<dyn std::any::Any>,
            base: std::path::PathBuf,
        }

        impl Fixture {
            fn new(name: &str, ps_ok: bool, sha: Option<&str>) -> Self {
                let dir = dx_test_scratch::scratch(name).unwrap();
                let base = dir.path().to_path_buf();
                let root = base.join("repo");
                std::fs::create_dir_all(root.join(".dx")).expect("dx dir");
                std::fs::create_dir_all(base.join("stub")).expect("stub dir");
                std::fs::create_dir_all(base.join("home")).expect("home");
                std::fs::create_dir_all(base.join("calls")).expect("calls dir");
                let system = std::env::var("SystemRoot").expect("SystemRoot");
                let payload = base.join("payload");
                std::fs::copy(format!("{system}\\System32\\cmd.exe"), &payload).expect("payload");
                let real = sha_of(&payload);
                let want = sha.map_or(real, str::to_owned);
                let guid = "@echo off\r\nif defined DX_PART goto download\r\nif defined STUB_NO_GUID exit /b 0\r\n\"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" %*\r\nexit /b\r\n:download\r\necho %DX_PART%>\"%STUB_LOG%\\%DX_TAG%\"\r\necho %DX_URL%>>\"%STUB_LOG%.url\"\r\nif not defined STUB_WAIT goto fetch\r\nset STUB_TRIES=0\r\n:wait\r\nset STUB_SEEN=0\r\nfor %%F in (\"%STUB_LOG%\\*\") do set /a STUB_SEEN+=1\r\nif %STUB_SEEN% geq %STUB_WAIT% goto fetch\r\nset /a STUB_TRIES+=1\r\nif %STUB_TRIES% geq 120 goto fetch\r\nping -n 2 127.0.0.1 >nul\r\ngoto wait\r\n:fetch\r\n";
                let download = if ps_ok {
                    "copy /y \"%STUB_PAYLOAD%\" \"%DX_PART%\" >nul\r\nexit /b 0\r\n"
                } else {
                    "echo partial>\"%DX_PART%\"\r\nexit /b 9009\r\n"
                };
                std::fs::write(
                    base.join("stub/powershell.cmd"),
                    format!("{guid}{download}"),
                )
                .expect("stub");
                let want = want.to_ascii_lowercase();
                let pins = if want.is_empty() {
                    LauncherPins::unreleased()
                } else {
                    pinned(&want)
                };
                write_version_pins(&root, "1.2.3", &pins).expect("pins");
                std::fs::write(
                    root.join("MODULE.bazel"),
                    "module(name = \"consumer\")\r\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\r\n",
                )
                .expect("module");
                std::fs::write(
                    base.join("stub/bazel.cmd"),
                    "@echo off\r\necho %*>>\"%STUB_BAZEL%\"\r\n",
                )
                .expect("bazel stub");
                write_launcher_files(&root, &mut Applied::default()).expect("launcher");
                Self {
                    base,
                    _guard: Box::new(dir),
                }
            }

            fn set_module(&self, text: &str) {
                std::fs::write(self.base.join("repo/MODULE.bazel"), text).expect("module");
            }

            fn assert_via_bazel(&self, args: &[&str]) {
                let (code, out, err) = self.run(args);
                assert_eq!(code, Some(0), "{out}{err}");
                assert!(out.is_empty() && err.is_empty(), "{out}{err}");
                let calls =
                    std::fs::read_to_string(self.base.join("bazel.log")).unwrap_or_default();
                let want = format!("run @rules_dx//dx/launch:dx -- {}", args.join(" "));
                assert_eq!(calls.trim(), want);
                assert!(self.cache_files().is_empty(), "{:?}", self.cache_files());
            }

            fn bazel_log(&self) -> String {
                std::fs::read_to_string(self.base.join("bazel.log")).unwrap_or_default()
            }

            fn command(&self, args: &[&str]) -> Command {
                let base = &self.base;
                let system = std::env::var("SystemRoot").expect("SystemRoot");
                let mut cmd = Command::new("cmd");
                cmd.arg("/c")
                    .arg(base.join("repo/tools/dx.cmd"))
                    .args(args)
                    .env(
                        "PATH",
                        format!("{};{system}\\System32", base.join("stub").display()),
                    )
                    .env("USERPROFILE", base.join("home"))
                    .env("STUB_LOG", base.join("calls"))
                    .env("STUB_BAZEL", base.join("bazel.log"))
                    .env("STUB_PAYLOAD", base.join("payload"))
                    .env_remove("DX_PART")
                    .env_remove("DX_RELEASE_BASE_URL")
                    .env_remove("STUB_NO_GUID")
                    .env_remove("STUB_WAIT");
                cmd
            }

            fn run(&self, args: &[&str]) -> (Option<i32>, String, String) {
                run_captured(&mut self.command(args))
            }

            fn part_names(&self) -> Vec<String> {
                std::fs::read_dir(self.base.join("calls"))
                    .expect("calls dir")
                    .flatten()
                    .map(|e| {
                        std::fs::read_to_string(e.path())
                            .expect("call log")
                            .trim()
                            .to_owned()
                    })
                    .collect()
            }

            fn downloads(&self) -> usize {
                self.part_names().len()
            }

            fn cache_files(&self) -> Vec<String> {
                std::fs::read_dir(self.base.join("home/.cache/dx/bin/1.2.3"))
                    .map(|entries| {
                        entries
                            .flatten()
                            .map(|e| e.file_name().to_string_lossy().into_owned())
                            .collect()
                    })
                    .unwrap_or_default()
            }
        }

        #[test]
        fn downloads_once_then_only_runs() {
            let fx = Fixture::new("dx-launcher-cmd-run-", true, None);
            let (code, out, err) = fx.run(&["/c", "echo", "ran"]);
            assert!(fx.bazel_log().is_empty(), "{}", fx.bazel_log());
            assert_eq!(code, Some(0), "{out}{err}");
            assert!(out.contains("ran"), "{out}");
            assert_eq!(fx.downloads(), 1);
            assert_eq!(fx.cache_files(), vec![format!("dx-windows-{}.exe", arch())]);
            let (code, _out, err) = fx.run(&["/c", "echo", "again"]);
            assert_eq!(code, Some(0), "{err}");
            assert_eq!(fx.downloads(), 1, "cached run must not download");
        }

        #[test]
        fn a_relative_cache_env_is_skipped_or_rejected() {
            let fx = Fixture::new("dx-launcher-cmd-rel-", true, None);
            let (code, out, err) = run_captured(
                fx.command(&["/c", "echo", "ran"])
                    .env("XDG_CACHE_HOME", "rel")
                    .env_remove("DX_CACHE_DIR")
                    .current_dir(&fx.base),
            );
            assert_eq!(code, Some(0), "{out}{err}");
            assert_eq!(fx.cache_files(), vec![format!("dx-windows-{}.exe", arch())]);
            let (code, out, err) = run_captured(
                fx.command(&["/c", "echo", "ran"])
                    .env("DX_CACHE_DIR", "rel")
                    .current_dir(&fx.base),
            );
            assert_eq!(code, Some(1), "{out}{err}");
            assert!(
                err.contains("DX_CACHE_DIR must be an absolute path"),
                "{err}"
            );
            assert!(!fx.base.join("rel").exists());
        }

        #[test]
        fn wrong_sha_refuses_to_run_and_caches_nothing() {
            let fx = Fixture::new("dx-launcher-cmd-sha-", true, Some(&"0".repeat(64)));
            let (code, out, err) = fx.run(&["/c", "echo", "ran"]);
            assert!(fx.bazel_log().is_empty(), "{}", fx.bazel_log());
            assert_eq!(code, Some(1), "{out}{err}");
            assert!(!out.contains("ran"), "{out}");
            assert!(err.contains("sha256 mismatch"), "{err}");
            assert!(err.contains("refusing to run"), "{err}");
            assert!(fx.cache_files().is_empty(), "{:?}", fx.cache_files());
        }

        #[test]
        fn a_swapped_binary_with_a_matching_sidecar_is_refused() {
            let fx = Fixture::new("dx-launcher-cmd-swap-", true, Some(&"b".repeat(64)));
            let (code, out, err) = fx.run(&["/c", "echo", "ran"]);
            assert!(fx.bazel_log().is_empty(), "{}", fx.bazel_log());
            assert_eq!(code, Some(1), "{out}{err}");
            assert!(!out.contains("ran"), "{out}");
            assert!(err.contains("sha256 mismatch"), "{err}");
            assert!(fx.cache_files().is_empty(), "{:?}", fx.cache_files());
            assert_eq!(fx.downloads(), 1);
        }

        #[test]
        fn an_empty_sha256_pin_runs_through_bazel_before_download() {
            let fx = Fixture::new("dx-launcher-cmd-nosha-", true, Some(""));
            fx.assert_via_bazel(&["check"]);
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn an_empty_sha256_pin_still_runs_a_cached_binary() {
            let fx = Fixture::new("dx-launcher-cmd-nosha-cached-", true, Some(""));
            let dir = fx.base.join("home/.cache/dx/bin/1.2.3");
            std::fs::create_dir_all(&dir).expect("cache dir");
            std::fs::copy(
                fx.base.join("payload"),
                dir.join(format!("dx-windows-{}.exe", arch())),
            )
            .expect("cached");
            let (code, out, err) = fx.run(&["/c", "echo", "ran"]);
            assert!(fx.bazel_log().is_empty(), "{}", fx.bazel_log());
            assert_eq!(code, Some(0), "{out}{err}");
            assert!(out.contains("ran"), "{out}");
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn a_failing_powershell_runs_through_bazel_and_leaves_no_part_file() {
            let fx = Fixture::new("dx-launcher-cmd-offline-", false, None);
            fx.assert_via_bazel(&["check"]);
        }

        #[test]
        fn concurrent_first_runs_use_distinct_part_files_and_all_succeed() {
            let fx = Fixture::new("dx-launcher-cmd-race-", true, None);
            let commands: Vec<_> = (0..4)
                .map(|_| {
                    let mut cmd = fx.command(&["/c", "echo", "ran"]);
                    cmd.env("STUB_WAIT", "4");
                    cmd
                })
                .collect();
            let outputs: Vec<_> = std::thread::scope(|scope| {
                let runs: Vec<_> = commands
                    .into_iter()
                    .map(|mut cmd| scope.spawn(move || run_captured(&mut cmd)))
                    .collect();
                runs.into_iter()
                    .map(|run| run.join().expect("launcher thread"))
                    .collect()
            });
            assert!(fx.bazel_log().is_empty(), "{}", fx.bazel_log());
            for (code, out, err) in outputs {
                assert_eq!(code, Some(0), "{out}{err}");
                assert!(out.contains("ran"), "{out}{err}");
            }
            let mut parts = fx.part_names();
            assert_eq!(parts.len(), 4, "{parts:?}");
            parts.sort();
            parts.dedup();
            assert_eq!(
                parts.len(),
                4,
                "each run needs its own part file: {parts:?}"
            );
            assert_eq!(fx.cache_files(), vec![format!("dx-windows-{}.exe", arch())]);
        }

        #[test]
        fn no_guid_runs_through_bazel_and_caches_nothing() {
            let fx = Fixture::new("dx-launcher-cmd-noguid-", true, None);
            let mut cmd = fx.command(&["check"]);
            let (code, out, err) = run_captured(cmd.env("STUB_NO_GUID", "1"));
            assert_eq!(code, Some(0), "{out}{err}");
            assert!(err.is_empty(), "{err}");
            assert_eq!(fx.downloads(), 0);
            assert!(fx.cache_files().is_empty(), "{:?}", fx.cache_files());
        }

        #[test]
        fn a_missing_pins_file_runs_through_bazel() {
            let fx = Fixture::new("dx-launcher-cmd-nopin-", true, None);
            std::fs::remove_file(fx.base.join("repo/.dx/pins")).expect("remove pin");
            fx.assert_via_bazel(&["version"]);
            assert_eq!(fx.downloads(), 0);
        }

        #[test]
        fn a_module_bump_without_new_pins_runs_through_bazel() {
            let fx = Fixture::new("dx-launcher-cmd-bump-", true, None);
            fx.set_module("bazel_dep(name = \"rules_dx\", version = \"1.2.4\")\r\n");
            fx.assert_via_bazel(&["check"]);
            assert_eq!(fx.downloads(), 0);
        }

        fn assert_module_runs_direct(name: &str, text: &str) {
            let fx = Fixture::new(name, true, None);
            fx.set_module(text);
            let (code, out, err) = fx.run(&["/c", "echo", "ran"]);
            assert_eq!(code, Some(0), "{out}{err}");
            assert!(out.contains("ran"), "{out}{err}");
            assert!(fx.bazel_log().is_empty(), "{}", fx.bazel_log());
        }

        #[test]
        fn a_module_dep_with_lf_endings_runs_direct() {
            assert_module_runs_direct(
                "dx-launcher-cmd-modulelf-",
                "module(name = \"c\")\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\n",
            );
        }

        #[test]
        fn a_module_dep_without_a_final_newline_runs_direct() {
            assert_module_runs_direct(
                "dx-launcher-cmd-modulenonl-",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\")",
            );
        }

        #[test]
        fn modules_the_launcher_cannot_read_run_through_bazel() {
            for (i, text) in [
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\r\nlocal_path_override(module_name = \"rules_dx\", path = \"x\")\r\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\r\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\r\n",
                "bazel_dep(\r\n    name = \"rules_dx\",\r\n    version = \"1.2.3\",\r\n)\r\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\r\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3&x\")\r\n",
                "bazel_dep(name = \"rules_dx\")\r\n",
                "bazel_dep(\r\n    name = \"rules_dx\",\r\n    version = \"1.2.3\",\r\n",
                "  bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\r\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nlocal_path_override(module_name = \"rules_dx\", path = \"x\")\n",
            ]
            .into_iter()
            .enumerate()
            {
                let fx = Fixture::new(&format!("dx-launcher-cmd-module{i}-"), true, None);
                fx.set_module(text);
                fx.assert_via_bazel(&["check"]);
                assert_eq!(fx.downloads(), 0, "{text}");
            }
        }

        #[test]
        fn modules_with_repo_name_comments_or_several_lines_run_direct() {
            for (i, text) in [
                "bazel_dep(\r\n    name = \"rules_dx\",\r\n    version = \"1.2.3\",\r\n)\r\n",
                "bazel_dep(\n    name = \"rules_dx\",  # the rules\n    # pinned by dx upgrade\n    version = \"1.2.3\",\n    repo_name = \"dx\",\n)\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\", repo_name = \"dx\")\r\n",
                "bazel_dep(name = \"rules_dx\", version = \"1.2.3\") # pinned\n",
                "# bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\r\nbazel_dep(name = \"rules_go\", version = \"0.50.0\")\r\nbazel_dep(version = \"1.2.3\", name = \"rules_dx\")\r\n",
            ]
            .into_iter()
            .enumerate()
            {
                assert_module_runs_direct(&format!("dx-launcher-cmd-moduleok{i}-"), text);
            }
        }

        #[test]
        fn a_mirror_base_url_replaces_github() {
            let fx = Fixture::new("dx-launcher-cmd-mirror-", true, None);
            let (code, out, err) = run_captured(
                fx.command(&["/c", "echo", "ran"])
                    .env("DX_RELEASE_BASE_URL", "https://mirror.example/dx//"),
            );
            assert_eq!(code, Some(0), "{out}{err}");
            assert!(out.contains("ran"), "{out}{err}");
            let urls = std::fs::read_to_string(fx.base.join("calls.url")).expect("urls");
            assert_eq!(
                urls.trim(),
                format!("https://mirror.example/dx/v1.2.3/dx-windows-{}", arch())
            );
        }

        #[test]
        fn a_base_url_the_dx_shim_would_refuse_fails_before_downloading() {
            for (i, base) in [
                "http://mirror.example/dx",
                "http://localhost@mirror.example/dx",
                "http://127.0.0.1.mirror.example/dx",
                "https://mirror.example/a&b",
                "https://",
            ]
            .into_iter()
            .enumerate()
            {
                let fx = Fixture::new(&format!("dx-launcher-cmd-badbase{i}-"), true, None);
                let (code, out, err) = run_captured(
                    fx.command(&["/c", "echo", "ran"])
                        .env("DX_RELEASE_BASE_URL", base),
                );
                assert_eq!(code, Some(1), "{base}: {out}{err}");
                assert!(
                    err.contains("DX_RELEASE_BASE_URL must use https://"),
                    "{err}"
                );
                assert_eq!(fx.downloads(), 0, "{base}");
                assert!(fx.bazel_log().is_empty(), "{}", fx.bazel_log());
            }
        }
    }
}
