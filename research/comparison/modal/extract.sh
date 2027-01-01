#!/bin/sh
# Recover the out.tgz a stage printed between its BEGIN/END markers: extract.sh LOG OUT.tgz
set -eu
sed -n '/^-----BEGIN D02 OUT-----$/,/^-----END D02 OUT-----$/p' "$1" | sed '1d;$d' | base64 -d > "$2"
sha256sum "$2"
