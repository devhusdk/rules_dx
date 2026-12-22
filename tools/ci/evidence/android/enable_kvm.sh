#!/usr/bin/env bash
set -euo pipefail
echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' | sudo tee /etc/udev/rules.d/99-kvm4all.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --name-match=kvm
if [[ ! -e /dev/kvm ]]; then
  echo "android: /dev/kvm is missing; this runner cannot run a hardware-accelerated emulator"
  exit 1
fi
