#!/bin/sh
key_name=x-buildbuddy-api-key
h="${REMOTE_CACHE_HEADER:-${key_name}=${BUILDBUDDY_API_KEY}}"
if [ "${h}" = "${key_name}=" ] && [ -r "${0%/*}/header" ]; then IFS= read -r h <"${0%/*}/header"; fi
if [ -z "${h#*=}" ]; then
  echo '{"headers":{}}'
  exit 0
fi
printf '{"headers":{"%s":["%s"]}}\n' "${h%%=*}" "${h#*=}"
