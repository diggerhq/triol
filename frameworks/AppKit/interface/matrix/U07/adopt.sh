#!/bin/sh
# U07 adoption edits, applied to a scratch copy of layout/ at c1519f9.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$1"
# 1. Drop the private NSView stub; the shim adds only U07 test helpers.
cp "$here/shim/AppKit/NSView.h" tests/AppKit/NSView.h
# 2. Subview access through -subviews instead of the tl_ adapter.
sed -i 's/NSUInteger c = \[v tl_subviewCount\];/NSUInteger c = [[v subviews] count];/; s/\[v tl_subviewAtIndex:i\]/[[v subviews] objectAtIndex:i]/' Layout.m
