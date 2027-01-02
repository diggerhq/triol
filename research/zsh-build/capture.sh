#!/bin/sh
# Coordinator only. BSD script records a raw interactive session.
set -eu
[ "$(uname -sm)" = "Darwin arm64" ] || { echo 'requires an arm64 Mac' >&2; exit 1; }
[ "$#" = 2 ] && [ -x "$1" ] && [ -t 0 ] || { echo 'usage: capture.sh /absolute/zsh new-directory' >&2; exit 1; }
mkdir "$2"
sw_vers > "$2/os.txt"
shasum -a 256 "$1" > "$2/zsh.sha256"
LC_ALL=C PS1='%# ' /usr/bin/script -q "$2/session.raw" "$1" -fi
