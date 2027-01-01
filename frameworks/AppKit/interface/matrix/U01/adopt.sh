#!/bin/sh
# U01 adoption edits, applied to a scratch copy of core/ at 265783f.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$1"
# 1. Core.h keeps only U01-private names; public ones come from <AppKit/AppKit.h>.
#    Instance variables move to AppKit/TirolIvars.h (found via -I shim).
cp "$here/shim/Core.h" Core.h
# 2. Public signatures use the AppKit enum types.
sed -i 's/^- (NSUInteger)type {/- (NSEventType)type {/' Core.m
sed -i 's/styleMask:(NSUInteger)s$/styleMask:(NSWindowStyleMask)s/' Core.m
sed -i 's/backing:(NSUInteger)b defer:(BOOL)d {/backing:(NSBackingStoreType)b defer:(BOOL)d {/' Core.m
sed -i 's/^- (NSUInteger)styleMask {/- (NSWindowStyleMask)styleMask {/' Core.m
