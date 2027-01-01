#!/bin/sh
# U03 host check. Needs clang and GNU libobjc.so.4 (Debian: clang libobjc4).
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
build() { # build <output> <Controls.m variant>
    clang -Wall -Wextra -Werror -Itests -I. "$2" tests/stub.m tests/replay.m -l:libobjc.so.4 -o "$out/$1"
}
# Grader independent of expected.txt: every action from a button, popup,
# segmented control or chain target must directly follow a mouse-up.
grade() {
    awk '/^ *(up|down|drag) / { last = $1 }
         /^action (push|check|radio|popup|segment|chainAction):/ {
             if (last != "up") { print "FAIL action before mouse-up: " $0; bad = 1 } }
         END { exit bad }' "$1"
}

# Mach-O arm64 object from the same source (compile only, never linked).
clang -target arm64-apple-macos11 -Qunused-arguments -ffreestanding -Wall -Wextra -Werror \
    -Itests -I. -c Controls.m -o "$out/Controls.o"

# Metrics table and metrics.tsv agree.
grep -o '{"[a-z_]*", [0-9]*}' Controls.m | sed 's/{"\([a-z_]*\)", \([0-9]*\)}/\1	\2/' >"$out/m"
grep -v '^#' metrics.tsv | diff -u - "$out/m"

# Positive: replay matches the hand-reviewed trace and passes the grader.
build replay Controls.m
"$out/replay" <tests/input.tsv >"$out/actual"
diff -u tests/expected.txt "$out/actual"
grade "$out/actual"

# Negative control: a button cell that sends its action on mouse-down.
sed 's/        bezelStyle = NSBezelStyleRounded;/&\n        sendMask = NSEventMaskLeftMouseDown;/' Controls.m >"$out/down.m"
! cmp -s Controls.m "$out/down.m"
build down "$out/down.m"
"$out/down" <tests/input.tsv >"$out/wrong"
if grade "$out/wrong" >"$out/verdict"; then echo "FAIL mutant not caught"; exit 1; fi
grep -Fx 'FAIL action before mouse-up: action push: tag=1 state=0' "$out/verdict" >/dev/null
if cmp -s tests/expected.txt "$out/wrong"; then exit 1; fi

# Unimplemented paths trap as T0 UNSUPPORTED (host prints launch 0, exits 77).
unsupported() { # unsupported <reason> <input>
    rc=0
    printf "$2" | "$out/replay" >/dev/null 2>"$out/error" || rc=$?
    test "$rc" = 77
    grep -Fx "T0 UNSUPPORTED 0 $1" "$out/error"
}
unsupported appkit_event '0 99 0 0\n'
unsupported u03_tracking_eof '0 1 30 290\n'
unsupported u03_tracking_event '0 1 30 290\n0 10 0 0 x\n'
echo "PASS U03 host replay; caught action-on-mouse-down mutant"
