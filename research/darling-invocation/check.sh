#!/bin/sh
set -eu
cd "$(dirname "$0")"
here=$PWD
export PATH="/usr/lib/llvm-19/bin:$PATH"
work=$(mktemp -d)
work=$(cd "$work" && pwd)
trap 'rm -rf "$work"' EXIT
archive() {
    git cat-file -e "$1^{commit}" 2>/dev/null || git fetch -q origin "$1"
    git -C ../.. archive "$@" > "$work/pin.tar"
    tar xf "$work/pin.tar" -C "$work"
}
fetch() {
    dir="$work/src/${1##*/}"
    git init -q "$dir"
    git -C "$dir" fetch -q --depth 1 "https://github.com/$1" "$2"
    git -C "$dir" checkout -q "$2"
    test "$(git -C "$dir" rev-parse HEAD)" = "$2"
}
case "$*" in
    "") fetch darlinghq/darling-corefoundation d11dc471e5d6b1e30db5a1a64cc6b3b0663d27ba ;;
    --full)
        archive afc9315a099e2fa00bd6de44c5afcd51a897a235 research/foundation-choice
        archive 7c17daec460dc9ae0cbcf298e2235418af3d301c research/objc-link-surface research/v2-demand/matrix.tsv
        archive 434704e5f202a668f52a6113b1d811b95387846c research/darling-foundation-compile
        sh "$work/research/foundation-choice/tools/fetch.sh" "$work/src"
        fetch curl/curl fdb8a789d2b446b77bd7cdd2eff95f6cbc814cf4
        fetch apple-oss-distributions/mDNSResponder d4658af3f5f291311c6aee4210aa6d39bda82bbe
        ;;
    *) echo "usage: $0 [--full]" >&2; exit 2 ;;
esac
"$here/host.sh" "$work/src/darling-corefoundation" "$work"
if [ "$#" -gt 0 ]; then
    python3 -IB compile.py "$work"
fi
