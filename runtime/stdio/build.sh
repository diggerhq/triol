#!/bin/sh
# Use the same provider as shared startup.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
exec sh "$here/../libsystem/build-protected.sh" "$1"
