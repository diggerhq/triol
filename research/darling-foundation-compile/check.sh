#!/bin/sh
set -eu
cd "$(dirname "$0")"
case "$*" in
  "") exec python3 -I verify.py ;;
  --full) ;;
  *) echo "usage: $0 [--full]" >&2; exit 2 ;;
esac
export PATH="/usr/lib/llvm-19/bin:$PATH"
work=$(mktemp -d)
work=$(cd "$work" && pwd)
echo "Scratch: $work"
trap 'rm -rf "$work"' EXIT
archive() {
    git cat-file -e "$1^{commit}" 2>/dev/null || git fetch -q origin "$1"
    git -C ../.. archive "$@" > "$work/pin.tar"
    tar xf "$work/pin.tar" -C "$work"
}
archive afc9315a099e2fa00bd6de44c5afcd51a897a235 research/foundation-choice
archive 7c17daec460dc9ae0cbcf298e2235418af3d301c research/objc-link-surface research/v2-demand/matrix.tsv
sh "$work/research/foundation-choice/tools/fetch.sh" "$work/src"
fetch() {
    dir="$work/src/${1##*/}"
    git init -q "$dir"
    git -C "$dir" fetch -q --depth 1 "https://github.com/$1" "$2"
    git -C "$dir" checkout -q "$2"
    test "$(git -C "$dir" rev-parse HEAD)" = "$2"
}
fetch curl/curl fdb8a789d2b446b77bd7cdd2eff95f6cbc814cf4
fetch apple-oss-distributions/mDNSResponder d4658af3f5f291311c6aee4210aa6d39bda82bbe
python3 -I build.py "$work"
python3 -I verify.py "$work/out"
