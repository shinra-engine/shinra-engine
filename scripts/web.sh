#!/bin/sh
# Build the browser host and every example game into web/, then serve it with
# any static server, e.g. `python3 -m http.server -d web 8765`.
#
#   scripts/web.sh                     EXAMPLES defaults to ../shinra-examples
#
# On an Android device or emulator, `adb reverse tcp:8765 tcp:8765` makes
# http://localhost:8765/ reach this machine, and localhost counts as the secure
# context WebGPU requires. See docs/web.md.
set -eu
cd "$(dirname "$0")/.."
sh scripts/web-pkg.sh
sh scripts/site.sh "${EXAMPLES:-../shinra-examples}" web
