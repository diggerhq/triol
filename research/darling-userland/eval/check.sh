#!/bin/sh
# Offline by default. EVIDENCE points to the extracted, digest-pinned logs.
set -eu
cd "$(dirname "$0")"
env -u RESULTS ../check.sh
exec python3 -I verify.py
