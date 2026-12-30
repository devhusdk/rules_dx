#!/usr/bin/env bash
set -euo pipefail
file="$1"
size="$2"
sudo fallocate -l "${size}" "${file}"
sudo chmod 600 "${file}"
sudo mkswap "${file}"
sudo swapon "${file}"
