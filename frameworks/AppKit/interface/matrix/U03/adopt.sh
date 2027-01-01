#!/bin/sh
# U03 adoption edits, applied to a scratch copy of controls/ at 6317855.
# Each edit is what U03 changes to use the public interface instead of its stub.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$1"
# 1. Drop the private U01 stub; use the shim (public headers + U01 privates).
cp "$here/shim/Core.h" tests/Core.h
# 2. Event type and mask enums now come from <AppKit/NSEvent.h>.
awk '/^\/\/ Event types and masks/{skip=1} /^enum \{ NSControlStateValueMixed/{skip=0} !skip' \
    Controls.h >Controls.h.new && mv Controls.h.new Controls.h
# 3. Subview access through -subviews instead of u03SubviewCount/u03SubviewAt:.
sed -i 's/\[p u03SubviewCount\]/[[p subviews] count]/; s/\[p u03SubviewAt:i\]/[[p subviews] objectAtIndex:i]/' Controls.m
# 4. No access to NSResponder's private ivar: forward through -nextResponder.
sed -i 's/\[next mouseDown:e\]/[[self nextResponder] mouseDown:e]/' Controls.m
