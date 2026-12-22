#!/usr/bin/env bash
set -euo pipefail
case "${DX_DISPLAYS:?}" in
  xcb | wayland | xcb,wayland | wayland,xcb) ;;
  *)
    echo "displays must be xcb, wayland or xcb,wayland, got '${DX_DISPLAYS}'"
    exit 1
    ;;
esac
sudo apt-get update
sudo apt-get install -y xvfb x11-utils weston
runtime="${RUNNER_TEMP:?}/xdg"
mkdir -p "${runtime}"
chmod 700 "${runtime}"
{
  echo "DX_QT_DISPLAYS=${DX_DISPLAYS}"
  echo "XDG_RUNTIME_DIR=${runtime}"
} >> "${GITHUB_ENV:?}"
if [[ ,${DX_DISPLAYS}, == *,xcb,* ]]; then
  Xvfb :99 -screen 0 1280x720x24 > "${RUNNER_TEMP}/xvfb.log" 2>&1 &
  echo "DISPLAY=:99" >> "${GITHUB_ENV}"
  for ((poll = 0; poll < 100; poll++)); do
    if xdpyinfo -display :99 > /dev/null 2>&1; then
      break
    fi
    sleep 0.2
  done
  if ! xdpyinfo -display :99 > /dev/null; then
    cat "${RUNNER_TEMP}/xvfb.log"
    exit 1
  fi
fi
if [[ ,${DX_DISPLAYS}, == *,wayland,* ]]; then
  XDG_RUNTIME_DIR="${runtime}" weston --backend=headless --socket=wayland-dx --idle-time=0 > "${RUNNER_TEMP}/weston.log" 2>&1 &
  echo "WAYLAND_DISPLAY=wayland-dx" >> "${GITHUB_ENV}"
  for ((poll = 0; poll < 20; poll++)); do
    if [[ -S ${runtime}/wayland-dx ]]; then
      break
    fi
    sleep 1
  done
  if [[ ! -S ${runtime}/wayland-dx ]]; then
    cat "${RUNNER_TEMP}/weston.log"
    exit 1
  fi
fi
