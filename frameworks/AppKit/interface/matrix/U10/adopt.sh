#!/bin/sh
# U10 adoption edits, applied to a scratch copy of appearance/ at be094f3.
# U10 calls no U01 selectors; its stub is a stand-in view host. The edit makes
# the test view a real NSView subclass, and check.sh force-includes
# <AppKit/AppKit.h> into every U10 source to prove the names do not clash.
set -eu
cd "$1"
sed -i 's/^#import "..\/Appearance.h"$/#import "..\/Appearance.h"\n#import <AppKit\/NSView.h>/; s/^@interface TestView : NSObject {$/@interface TestView : NSView {/' tests/View.h
grep -q '^@interface TestView : NSView {$' tests/View.h
