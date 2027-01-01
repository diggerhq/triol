#!/bin/sh
# U06 host check: build, replay, negative controls, traps. Needs clang and
# GNU libobjc (Debian/Ubuntu: apt install clang libobjc4).
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
flags="-Wall -Wextra -Werror -Wno-deprecated-objc-isa-usage -fconstant-string-class=NSConstantString -Itests -I."
build() { # build <name> <Menus.m>
    clang $flags "$2" tests/root.m tests/app.m tests/bar.m -l:libobjc.so.4 -o "$out/$1"
}
expect() { # expect <binary> <script> <status> <last line>
    rc=0
    "$out/$1" <"tests/$2" >"$out/log" || rc=$?
    if [ "$rc" != "$3" ] || [ "$(tail -n 1 "$out/log")" != "$4" ]; then
        echo "FAIL $1 <$2: status $rc, last line: $(tail -n 1 "$out/log")"; exit 1
    fi
}
# The menu code alone must also compile for the Mac target profile.
clang -target arm64-apple-macos11 -Qunused-arguments -ffreestanding $flags -c Menus.m -o "$out/Menus.o"
build menus Menus.m
"$out/menus" <tests/script.txt >"$out/actual"
diff -u tests/expected.txt "$out/actual"
expect menus neg-bold.txt 0 END
expect menus neg-bar.txt 0 END
expect menus neg-context.txt 0 END
expect menus services.txt 77 "T0 UNSUPPORTED 0 menu_services"
expect menus services-item.txt 77 "T0 UNSUPPORTED 0 menu_services"
# Negative control: drop the one guard that keeps disabled items from firing.
grep -c 'U06-GUARD' Menus.m | grep -qx 1
sed '/U06-GUARD/d' Menus.m >"$out/unguarded.m"
build unguarded "$out/unguarded.m"
expect unguarded script.txt 70 "T0 PANIC disabled_item_fired"
expect unguarded neg-bold.txt 70 "T0 PANIC disabled_item_fired"
expect unguarded neg-bar.txt 70 "T0 PANIC disabled_item_fired"
expect unguarded neg-context.txt 70 "T0 PANIC disabled_item_fired"
echo "PASS host replay; unguarded build caught on key, bar and context routes"
