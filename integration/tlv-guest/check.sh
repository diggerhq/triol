#!/bin/sh
set -eu
unset GUEST K01_FEATURES
cd "$(dirname "$0")"
exec python3 -I -B -u verify.py "$@"
