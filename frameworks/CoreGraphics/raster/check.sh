#!/bin/sh
# Q01-1 frameworks/CoreGraphics/raster check. Run from anywhere.
# Needs: a C11 compiler (cc) and python3. Optional: python3 with pycairo,
# which also reruns the Cairo oracle in a separate process.
#   CC            host compiler (default cc)
#   CAIRO_PYTHON  python with pycairo (default python3 if it imports cairo)
#   --record      also copy the report into evidence/
set -eu
here=$(cd "$(dirname "$0")" && pwd)
args=""
[ "${1:-}" = "--record" ] && args="--record"
if [ -z "${CAIRO_PYTHON:-}" ] && python3 -c 'import cairo' 2>/dev/null; then
  CAIRO_PYTHON=python3; export CAIRO_PYTHON
fi
[ -n "${CAIRO_PYTHON:-}" ] && args="$args --oracle"
exec python3 -I "$here/tools/check.py" $args
