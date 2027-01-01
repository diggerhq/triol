#!/bin/sh
# Isolated comparison library only. Never install it into the system.
set -eu
case $(uname -m) in
    x86_64) arch=amd64; digest=030e441cc6368041536a69adcaed6b4f4a37e0145817fc3eff16f37e3a81ecae ;;
    aarch64) arch=arm64; digest=31bd8b2c32ab1a764ef8fa30c5df180a2e3a92d8598c3e38fd9cfa349aefb6a8 ;;
    *) echo "Set LIBBSD_SO to a native libbsd 0.8.3 library" >&2; exit 1 ;;
esac
pkg=libbsd0_0.8.3-1_${arch}.deb
cd "$1"
if ! test -f "$pkg"; then
    curl -fsSL "https://archive.debian.org/debian/pool/main/libb/libbsd/$pkg" -o "$pkg.part"
    mv "$pkg.part" "$pkg"
fi
echo "$digest  $pkg" | sha256sum -c - >&2
dpkg-deb -x "$pkg" bsd
echo "$PWD/bsd/lib/$(uname -m)-linux-gnu/libbsd.so.0.8.3"
