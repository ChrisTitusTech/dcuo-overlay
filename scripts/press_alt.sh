#!/usr/bin/env bash
set -euo pipefail

# Tap left Alt in the focused X11 window, starting after five minutes.
# Run in a terminal and press Ctrl+C to stop.
if ! command -v xdotool >/dev/null 2>&1; then
    printf 'Error: xdotool is required. Install it with your package manager.\n' >&2
    exit 1
fi

if [[ -z ${DISPLAY:-} ]]; then
    printf 'Error: DISPLAY is unset; run this script in an X11 desktop session.\n' >&2
    exit 1
fi

printf 'Tapping Alt every five minutes in the focused window. Press Ctrl+C to stop.\n'
while true; do
    sleep 300
    xdotool key Alt_L
    sleep 1
    xdotool key Alt_L
done
