#!/bin/sh
# Build the F08 Go subject, unmodified cmd/gofmt from the pinned Go release, for
# darwin/arm64 (the guest subject) and for the build host (the portable oracle).
# Usage: go/build.sh OUTDIR
# Uses $F08_GOROOT if set, else a `go` on PATH at the pinned version, else downloads the
# pinned official archive (sha256-checked) into $F08_CACHE (default ~/.cache/tirol-f08).
set -eu
OUT=${1:?usage: build.sh OUTDIR}
HERE=$(cd "$(dirname "$0")" && pwd)
VER=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["toolchain"]["version"])' "$HERE/gofmt.pin.json")
mkdir -p "$OUT"

goroot_ok() { [ -x "$1/bin/go" ] && [ "$("$1/bin/go" env GOVERSION 2>/dev/null)" = "$VER" ]; }

if [ -n "${F08_GOROOT:-}" ]; then
  GR=$F08_GOROOT
elif command -v go >/dev/null 2>&1 && goroot_ok "$(go env GOROOT)"; then
  GR=$(go env GOROOT)
else
  case $(uname -m) in
    x86_64) ARCH=amd64 ;;
    aarch64|arm64) ARCH=arm64 ;;
    *) echo "build.sh: unsupported host $(uname -m)" >&2; exit 2 ;;
  esac
  SUM=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["toolchain"]["archives"]["linux-"+sys.argv[2]])' "$HERE/gofmt.pin.json" "$ARCH")
  CACHE=${F08_CACHE:-$HOME/.cache/tirol-f08}
  TGZ="$CACHE/$VER.linux-$ARCH.tar.gz"
  mkdir -p "$CACHE"
  if [ ! -f "$TGZ" ]; then
    curl -sSfL -o "$TGZ.part" "https://go.dev/dl/$VER.linux-$ARCH.tar.gz"
    mv "$TGZ.part" "$TGZ"
  fi
  echo "$SUM  $TGZ" | sha256sum -c --quiet - || { echo "build.sh: BAD_HASH $TGZ" >&2; exit 1; }
  GR="$CACHE/$VER.linux-$ARCH"
  if ! goroot_ok "$GR/go"; then
    rm -rf "$GR"; mkdir -p "$GR"; tar -xzf "$TGZ" -C "$GR"
  fi
  GR="$GR/go"
fi
goroot_ok "$GR" || { echo "build.sh: $GR is not $VER" >&2; exit 1; }

# Fixed environment: no user config, no toolchain switching, no cgo, no VCS stamping.
export GOROOT="$GR" GOENV=off GOTOOLCHAIN=local GOFLAGS= CGO_ENABLED=0 GO111MODULE=
export GOCACHE="${GOCACHE:-$OUT/.gocache}" GOPATH="$OUT/.gopath"
GOOS=darwin GOARCH=arm64 "$GR/bin/go" build -trimpath -buildvcs=false -o "$OUT/gofmt.darwin-arm64" cmd/gofmt
GOOS= GOARCH= "$GR/bin/go" build -trimpath -buildvcs=false -o "$OUT/gofmt.host" cmd/gofmt
# Diagnostic only (never the gate subject): same source linked without DWARF, used to
# show what the planner meets after the __DWARF segment.
GOOS=darwin GOARCH=arm64 "$GR/bin/go" build -trimpath -buildvcs=false -ldflags=-w -o "$OUT/gofmt-nodwarf.darwin-arm64" cmd/gofmt
"$GR/bin/go" env GOVERSION > "$OUT/goversion"
