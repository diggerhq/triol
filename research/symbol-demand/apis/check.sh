#!/bin/sh
set -eu
cd "$(dirname "$0")"
python3 -IB test_scan.py
case "${1:---offline}" in
    --offline) exit 0 ;;
    --corpus) ;;
    *) echo "usage: $0 [--offline|--corpus]" >&2; exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 -IB scan.py --out "$tmp"
for table in names custom notes; do
    cmp "$table-apis.tsv" "$tmp/$table-apis.tsv"
done
