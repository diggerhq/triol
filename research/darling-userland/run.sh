#!/bin/sh
# Run build.sh in a debian:trixie container. usage: run.sh <out-dir>
set -eu
OUT=$(mkdir -p "$1" && cd "$1" && pwd)
HERE=$(cd "$(dirname "$0")" && pwd)
exec docker run --rm --cpus 14 -v "$HERE:/i02:ro" -v "$OUT:/out" -e JOBS -e I02_MACH_DEADLINES -e DARLING_REV -e COMPONENTS \
  docker.io/library/debian:trixie sh -c '
    set -e
    for t in 1 2 3 4 5; do apt-get update -qq && break; sleep 10; done
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq git ca-certificates devscripts equivs python3 git-lfs >/dev/null
    OUT=/out DARLING_APT=1 sh /i02/build.sh || true
    tail -5 /out/logs/build.log'
