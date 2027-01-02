#!/bin/sh
# U18 Carbon hot keys and input sources: host checks. Needs clang and nm.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
CFLAGS="-std=c11 -Wall -Wextra -Werror -Iinclude -Isrc"
build() { # build <output> <events.c> <tis.c>
    clang $CFLAGS "$2" "$3" tests/app.c tests/server.c tests/cf_stub.c -o "$1"
}

# 1. Mach-O compile of the implementation for the target profile.
for f in events tis; do
    clang -target arm64-apple-macos11 -Qunused-arguments -ffreestanding $CFLAGS -c "src/$f.c" -o "$out/$f.macho.o"
done

# 2. Every E04-ranked Carbon symbol is listed, and every listed one is
#    defined by the implementation (implemented or trapping).
python3 -I tests/symbols.py ../../research/v2-demand/ranked/X04.tsv tests/symbols.tsv
for f in events tis; do clang $CFLAGS -c "src/$f.c" -o "$out/$f.o"; done
nm -g --defined-only "$out/events.o" "$out/tis.o" | awk '{print $3}' | sort -u >"$out/defined"
cut -f1 tests/symbols.tsv | grep -v '^symbol$' | sed 's/^_//' | sort -u >"$out/listed"
comm -23 "$out/listed" "$out/defined" >"$out/missing"
if [ -s "$out/missing" ]; then echo "FAIL listed symbols not defined:"; cat "$out/missing"; exit 1; fi

# 3. Positive: the scripted scenario matches the expected trace.
build "$out/app" src/events.c src/tis.c
"$out/app" <tests/input.txt >"$out/actual"
diff -u tests/expected.txt "$out/actual"
python3 -I tests/grade.py "$out/actual"

# 4. Negative: each ranked-but-unimplemented call traps with its name, the
#    app survives the error, and the grader fails the run.
for name in $(awk -F'\t' '$2=="trap"{print $3}' tests/symbols.tsv); do
    printf 'call %s\n' "$name" | "$out/app" >"$out/trap"
    grep -Fx "T0 UNSUPPORTED 1 $name" "$out/trap" >/dev/null
    grep -F "call $name " "$out/trap" >/dev/null
    if python3 -I tests/grade.py "$out/trap" 2>/dev/null; then echo "FAIL grader accepted $name"; exit 1; fi
done

# 5. Mutants that must be rejected (each capable of failing before a fix).
mutant() { # mutant <label> <file> <sed expression>
    sed "$3" "src/$2.c" >"$out/m.c"
    if cmp -s "src/$2.c" "$out/m.c"; then echo "FAIL mutant $1 did not apply"; exit 1; fi
    # A mutant that fails to build is a broken check, not a rejection.
    if [ "$2" = events ]; then build "$out/m" "$out/m.c" src/tis.c; else build "$out/m" src/events.c "$out/m.c"; fi || exit 1
    if "$out/m" <tests/input.txt >"$out/mout" 2>&1 && cmp -s tests/expected.txt "$out/mout"; then
        echo "FAIL mutant $1 accepted"; exit 1
    fi
    echo "rejected mutant $1"
}
mutant swap-option-command events 's/if (f \& NS_OPTION) m |= optionKey;/if (f \& NS_OPTION) m |= cmdKey;/; s/if (f \& NS_COMMAND) m |= cmdKey;/if (f \& NS_COMMAND) m |= optionKey;/'
mutant no-parent-forwarding events 's/for (; t; t = t->parent) {/for (int once = 1; t \&\& once; once = 0) {/'
mutant caps-lock-in-chord events 's/if (f \& NS_SHIFT) m |= shiftKey;/if (f \& NS_SHIFT) m |= shiftKey; if (f \& NS_CAPS) m |= alphaLock;/'
mutant fixed-source tis 's/int i = tirol_input_layout_current();/int i = 0;/'
echo "PASS U18 host checks"
