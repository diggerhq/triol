#!/usr/bin/env bash
# Host research only. Rebuild the exact libsystem_kernel input used for AppKit.
# Run from the repository root with the revisions in README.md available.
set -euo pipefail
export LC_ALL=C
w=${1:?fresh absolute path}
[[ "$w" == /* ]] || { echo "Expected an absolute output path" >&2; exit 2; }
mkdir -- "$w"
cp research/cocotron-appkit/link/getcpu.S "$w/"
cp research/cocotron-appkit/link/nanosleep{,_test}.c "$w/"
cp research/cocotron-appkit/link/pgroup{,_test}.c "$w/"
cp research/cocotron-appkit/link/layout_support{,_test}.c "$w/"
cp research/cocotron-appkit/link/spawn_dir{.h,_test.c} "$w/"
b=runtime/libsystem_kernel
c=runtime/darling-closure
git archive 44139e0a6bce897bfaefc237fff63ab8b5ab3409 "$b" spec | tar -xC "$w"
p=f8240ddce06d35a904e6fde3f7a890c116bf2394
git archive "$p" "$b"/{src/{eventlink,process,public,spawn}.h,facts/wrappers.tsv,owners.tsv} | tar -xC "$w"
git show "$p:$b/tests/spawn.c" | sed '/^int main(/,$d' >"$w/spawn_fixture.c"
git show "$p:$b/tools/gen.py" >"$w/public.py"
git archive a700f53444bbc8119159b29feb8238d761bbff73 "$c"/{closure.S,strings.c} | tar -xC "$w"
git show 4ba397a828f0b255803c00224e4f7de4b8b72c3f:runtime/darling-compat/compat.S >"$w/compat.S"
cd "$w"
# Keep the current voucher and reply-port implementations in mach_msg.c.
sed -i '/^typedef struct .*voucher_callbacks;$/,/^typedef struct .*late_config;$/ { /late_config;$/!d; }' "$b/src/public.h"
sed -i '/^refuse _mig_put_reply_port,/d' "$c/closure.S"
# Add only the public wrapper generator to the newer syscall inventory.
python3 -IB - <<'PY'
from pathlib import Path
import runpy
p=Path('runtime/libsystem_kernel/tools/gen.py')
s=p.read_text()
pub=Path('public.py').read_text().split('def public_wrappers',1)[1].split('def main()',1)[0]
s=s.replace('def main():','import csv\ndef public_wrappers'+pub+'def main():')
s=s.replace('    names = {}','    _, assembly = public_wrappers(None, bsd)\n    mig_c.append(\'#include "public.h"\')\n    names = {}')
s=s.replace('("bsd.S", gen_bsd(bsd, mutant))','("bsd.S", gen_bsd(bsd, mutant) + assembly)')
p.write_text(s)
runpy.run_path(str(p.resolve().with_name('run.py')))['build'](str(Path('obj').resolve()),None)
PY
cc=(clang --target=arm64-apple-macos14)
"${cc[@]}" -O2 -ffreestanding -fno-builtin -nostdlib -fno-stack-protector -ffixed-x18 -fno-exceptions -fno-unwind-tables -fno-asynchronous-unwind-tables -mno-omit-leaf-frame-pointer -c "$b/src/mach_msg.c" -o obj/mach_msg.c.o
"${cc[@]}" -c getcpu.S -o obj/getcpu.o
"${cc[@]}" -D___linux_syscall=_tirol_linux_refusal -c compat.S -o obj/compat.o
"${cc[@]}" -c "$c/closure.S" -o obj/closure.o
"${cc[@]}" -ffreestanding -fno-builtin -fno-stack-protector -mno-omit-leaf-frame-pointer -mgeneral-regs-only -ffixed-x18 -O2 -c "$c/strings.c" -o obj/strings.o
cd obj
# Match the original object order and exclude private support symbols.
objs=(bsd.S.o closure.o compat.o errno.S.o getcpu.o mach.S.o mach_msg.c.o mig.c.o mig_unsupported.S.o strings.o proc.c.o)
llvm-nm -gjU "${objs[@]}" | grep '^_' | grep -Ev '^(_tirol_linux_refusal|_cpy|_l04_errno_main|_l04_reply_port_main|_l04_wall_time)$' | sort -u >exports
test "$(wc -l <exports)" = 957
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 -current_version 1 -fixup_chains -no_uuid -adhoc_codesign -exported_symbols_list exports -o full615.dylib "${objs[@]}"
echo '1a0448fc73aab963e6fda27c733102b5d752b6d35144275ffb600ec7f87694c5  full615.dylib' | sha256sum -c -
# Keep the pinned baseline intact. Build a second image for Foundation.
cc -O2 ../pgroup_test.c ../pgroup.c -o pgroup-test
./pgroup-test
"${cc[@]}" -O2 -ffreestanding -fno-stack-protector -ffixed-x18 -mgeneral-regs-only -c ../pgroup.c -o pgroup.o
{ cat exports; echo _posix_spawnattr_setpgroup; } | sort -u >exports-layout
test "$(wc -l <exports-layout)" = 958
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 -current_version 1 -fixup_chains -no_uuid -adhoc_codesign -exported_symbols_list exports-layout -o layout.dylib "${objs[@]}" pgroup.o
llvm-nm -gjU layout.dylib | sort | diff -u exports-layout -
echo "088812467041064c745a72a968995e48ff2ffd09c91cedadf95790042c5618f8  layout.dylib" | sha256sum -c -
# Recompile the scratch wrapper unit with the file-action helper.
cc -O2 -I"../$b/src" -include ../spawn_fixture.c ../spawn_dir_test.c -o dir-test
./dir-test
cat gen/mig.c ../spawn_dir.h >mig-dir.c
"${cc[@]}" -O2 -ffreestanding -fno-builtin -nostdlib -fno-stack-protector -ffixed-x18 \
    -fno-exceptions -fno-unwind-tables -fno-asynchronous-unwind-tables \
    -I"../$b/src" -c mig-dir.c -o mig-dir.o
cc -O2 ../layout_support_test.c ../layout_support.c -o reply-test
./reply-test
"${cc[@]}" -O2 -ffreestanding -fno-stack-protector -ffixed-x18 -mgeneral-regs-only -c ../layout_support.c -o reply.o
{ cat exports-layout; printf "%s\n" _mig_reply_setup _getaudit ___darling_get_platform_identity _posix_spawn_file_actions_addchdir_np; } | sort -u >exports-reply
test "$(wc -l <exports-reply)" = 962
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 -current_version 1 -fixup_chains -no_uuid -adhoc_codesign -exported_symbols_list exports-reply -o reply.dylib "${objs[@]/mig.c.o/mig-dir.o}" pgroup.o reply.o
llvm-nm -gjU reply.dylib | sort | diff -u exports-reply -
echo "fec2d7872c47947949425e99e35ad0abc90376805788f8354747f2826d2468a7  reply.dylib" | sha256sum -c -

# Preserve all reference images. Only the sleep variant replaces selector 60002.
cc -O2 -Wall -Werror -ffunction-sections -Wl,--gc-sections ../nanosleep_test.c -o sleep-test
./sleep-test
"${cc[@]}" -DDROP_SLEEP -D___linux_syscall=_tirol_linux_refusal -c ../compat.S -o compat-sleep.o
"${cc[@]}" -O2 -ffreestanding -fno-stack-protector -ffixed-x18 -mgeneral-regs-only -c ../nanosleep.c -o nanosleep.o
sleep_objs=("${objs[@]/mig.c.o/mig-dir.o}")
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 -current_version 1 -fixup_chains -no_uuid -adhoc_codesign -exported_symbols_list exports-reply -o sleep.dylib "${sleep_objs[@]/compat.o/compat-sleep.o}" pgroup.o reply.o nanosleep.o
llvm-nm -gjU sleep.dylib | sort | diff -u exports-reply -
echo "3041c626ed3f0a9a4830d799d3455d85138cada44a83ea5e8f4d0d88d5ace901  sleep.dylib" | sha256sum -c -

# The public arm64 caller passes mach_timespec_t in x1. Only the raw
# semaphore_timedwait_trap takes seconds and nanoseconds separately.
python3 -IB - <<'PY'
from pathlib import Path
src = Path('gen/bsd.S').read_text()
label = '_semaphore_timedwait:\n'
assert src.count(label + 'movn x16, #37\nsvc #0x80\nret\n') == 1
Path('bsd-timed.S').write_text(src.replace(label, label + 'lsr x2, x1, #32\nmov w1, w1\n'))
PY
"${cc[@]}" -c bsd-timed.S -o bsd-timed.o
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 -current_version 1 -fixup_chains -no_uuid -adhoc_codesign -exported_symbols_list exports-reply -o timed.dylib "${sleep_objs[@]/bsd.S.o/bsd-timed.o}" pgroup.o reply.o
llvm-nm -gjU timed.dylib | sort | diff -u exports-reply -
echo "fc210f3f60d80db7c3dd763b96ab4b5413484496e7f1c807081e9e0e7f21e0ba  timed.dylib" | sha256sum -c -

# Keep both public timing paths in one image and retain the reference variants.
combined_objs=("${sleep_objs[@]/compat.o/compat-sleep.o}")
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 -current_version 1 -fixup_chains -no_uuid -adhoc_codesign -exported_symbols_list exports-reply -o combined.dylib "${combined_objs[@]/bsd.S.o/bsd-timed.o}" pgroup.o reply.o nanosleep.o
llvm-nm -gjU combined.dylib | sort | diff -u exports-reply -
echo "a57cf426fa0a491077ac9390152cfd4aa6623e1593ecd44c3938e1a7cf3983da  combined.dylib" | sha256sum -c -
