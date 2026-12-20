#!/usr/bin/env bash
# Run under Xvfb without touching an existing player profile.
set -euo pipefail
export HOME="$(mktemp -d)"
export XDG_DATA_HOME="$HOME/test data" XDG_RUNTIME_DIR="$HOME/run"
mkdir -m 700 "$XDG_RUNTIME_DIR"
export LIBGL_ALWAYS_SOFTWARE=1
dist/VALK-Linux-x86_64.AppImage --appimage-extract-and-run &
launcher=$!
trap 'kill "$launcher" 2>/dev/null || true' EXIT
timeout 35 xdotool search --sync --onlyvisible --name 'VALK Launcher'
kill -0 "$launcher"
