#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
exec python3 -I "$(dirname "$0")/verify.py" "$@"
