#!/bin/sh
set -eu
waiter="$1"
bin="${TEST_TMPDIR:?}/bin"
mkdir -p "${bin}"
bin="$(cd "${bin}" && pwd)"
cat >"${bin}/timeout" <<'FAKE'
#!/bin/sh
printf '%s\n' "$*" > "${TEST_TMPDIR}/timeout.argv"
if [ -n "${FAKE_TIMEOUT_EXIT:-}" ]; then
  exit "${FAKE_TIMEOUT_EXIT}"
fi
shift
exec "$@"
FAKE
cat >"${bin}/adb" <<'FAKE'
#!/bin/sh
case "$*" in
*" pm list packages "*) echo "${FAKE_PACKAGE:-package:com.example.app uid:10192}" ;;
*) exit "${FAKE_ADB_EXIT:-0}" ;;
esac
FAKE
chmod +x "${bin}/timeout" "${bin}/adb"
PATH="${bin}:${PATH}"
ADB="${bin}/adb"
export PATH ADB
expect() {
  want="$1"
  shift
  set +e
  env "$@" sh "${waiter}" emulator-5554 com.example.app lifecycle=resume 2 >/dev/null 2>&1
  code="$?"
  set -e
  if [ "${code}" != "${want}" ]; then
    echo "device_wait with $* exits ${code}, want ${want}" >&2
    exit 1
  fi
}
expect 0
argv="$(cat "${TEST_TMPDIR}/timeout.argv")"
want="60 ${ADB} -s emulator-5554 logcat --uid=10192 -s DxRustApk:I -e lifecycle=resume -m 2"
if [ "${argv}" != "${want}" ]; then
  echo "device_wait runs '${argv}', want '${want}'" >&2
  exit 1
fi
expect 1 FAKE_ADB_EXIT=1
expect 1 FAKE_TIMEOUT_EXIT=124
expect 1 FAKE_PACKAGE=package:com.example.app.other\ uid:10193
set +e
sh "${waiter}" emulator-5554 com.example.app lifecycle=resume >/dev/null 2>&1
code="$?"
set -e
if [ "${code}" != 2 ]; then
  echo "device_wait with three arguments exits ${code}, want 2" >&2
  exit 1
fi
