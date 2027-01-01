#!/bin/sh
set -eu
exec "${L12_PY:-python3}" -B "$(dirname "$0")/check.py"
