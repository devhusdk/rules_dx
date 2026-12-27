#!/bin/sh
set -u
if [ "$#" -ne 4 ]; then
  echo "usage: device_wait.sh <serial> <package> <message_regex> <count>" >&2
  exit 2
fi
uid="$("${ADB:-adb}" -s "$1" shell pm list packages -U "$2" | sed -n "s/^package:$2 uid:\([0-9]*\).*/\1/p")"
if [ -z "${uid}" ]; then
  echo "device_wait: $2 is not installed on $1" >&2
  exit 1
fi
if timeout 60 "${ADB:-adb}" -s "$1" logcat --uid="${uid}" -s DxRustApk:I -e "$3" -m "$4"; then
  echo "device_wait: $2 logged $3 x$4"
  exit 0
fi
echo "device_wait: $2 logged '$3' fewer than $4 times after 60 s" >&2
exit 1
