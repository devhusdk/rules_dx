#!/bin/sh
: "${ADB_CAPTURE:?}"
echo "$@" >> "${ADB_CAPTURE}"
exit "${ADB_EXIT:-0}"
