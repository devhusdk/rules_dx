#!/bin/sh
set -u
if [ "$#" -ne 3 ]; then
  echo "usage: device_wait.sh <serial> <message_regex> <count>" >&2
  exit 2
fi
if timeout 60 "${ADB:-adb}" -s "$1" logcat -s DxRustApk:I -e "$2" -m "$3"; then
  echo "device_wait: saw $2 x$3"
  exit 0
fi
echo "device_wait: logcat shows '$2' fewer than $3 times after 60 s" >&2
exit 1
