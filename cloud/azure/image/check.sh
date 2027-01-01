#!/usr/bin/env bash
# AZ08 check: reproducible Azure fixed VHD (GPT + FAT32 ESP), refusals before upload, a guest
# boot of the image under QEMU virt + EDK2, and azure.sh against a fake `az` (never the real
# one). Needs python3, qemu-system-aarch64 + EDK2 aarch64 firmware, qemu-img, sgdisk,
# fsck.fat, mtools, clang + lld-link. Logs land in cloud/azure/image/build/logs/.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
B=$here/build
L=$B/logs
rm -rf "$B"; mkdir -p "$L"
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }
vhd() { python3 -I "$here/vhd.py" "$@"; }
sha() { sha256sum "$1" | cut -d' ' -f1; }
# refuse <code> <cmd...>: the command must fail with VHD REFUSED <code>.
refuse() {
  local code=$1; shift
  if "$@" 2>"$L/refuse-$code.txt"; then fail "accepted, expected refusal $code"; fi
  grep -q "VHD REFUSED $code:" "$L/refuse-$code.txt" || { cat "$L/refuse-$code.txt" >&2; fail "wrong refusal, expected $code"; }
  echo "refused ($code): $(cat "$L/refuse-$code.txt")"
}

echo "== static"
python3 -m py_compile vhd.py tools/inputs.py
bash -n azure.sh check.sh tools/fakeaz.sh

echo "== reproducible build (pinned vector)"
python3 -I tools/inputs.py "$B/in1"
mkdir -p "$B/in2"; cp "$B/in1/"* "$B/in2/"
touch -d 2001-02-03 "$B/in2/"*; chmod 600 "$B/in2/"*
vhd build --out "$B/a.vhd" --file EFI/BOOT/BOOTAA64.EFI="$B/in1/stub.efi" --file TIROL/KERNEL.ELF="$B/in1/kernel.elf" >/dev/null
# Second build: other directory, mtimes, modes, umask, TZ and --file order.
(umask 077; TZ=Asia/Kolkata SOURCE_DATE_EPOCH=1 vhd build --out "$B/b.vhd" \
  --file TIROL/KERNEL.ELF="$B/in2/kernel.elf" --file EFI/BOOT/BOOTAA64.EFI="$B/in2/stub.efi" >/dev/null)
cmp "$B/a.vhd" "$B/b.vhd" || fail "two builds of the same inputs differ"
want=$(python3 -c 'import json; print(json.load(open("vectors/az08-v0.json"))["synthetic"]["vhd_sha256"])')
got=$(sha "$B/a.vhd")
[ "$got" = "$want" ] || fail "VHD sha256 $got != pinned $want"
echo "byte-identical, sha256 $got matches vectors/az08-v0.json"
vhd verify "$B/a.vhd" | tee "$L/verify.txt"

echo "== independent readers"
size=$(( $(stat -c %s "$B/a.vhd") - 512 ))
head -c "$size" "$B/a.vhd" > "$B/a.raw"
sgdisk -v "$B/a.raw" > "$L/sgdisk.txt" 2>&1 || { cat "$L/sgdisk.txt"; fail "sgdisk -v"; }
grep -q "No problems found" "$L/sgdisk.txt" || fail "sgdisk found problems"
sgdisk -p "$B/a.raw" | tee "$L/sgdisk-p.txt" | grep -q " EF00 " || fail "no EF00 partition"
dd if="$B/a.raw" of="$B/esp.img" bs=1M skip=1 count=62 status=none
fsck.fat -n "$B/esp.img" > "$L/fsck.txt" 2>&1 || { cat "$L/fsck.txt"; fail "fsck.fat"; }
export MTOOLS_SKIP_CHECK=1
mtype -i "$B/a.raw@@1M" ::EFI/BOOT/BOOTAA64.EFI | cmp - "$B/in1/stub.efi" || fail "mtools stub differs"
mtype -i "$B/a.raw@@1M" ::TIROL/KERNEL.ELF | cmp - "$B/in1/kernel.elf" || fail "mtools kernel differs"
echo "sgdisk, fsck.fat and mtools agree; files read back byte-identical"
# qemu-img's own fixed-VHD writer around the same disk must pass verify too.
qemu-img convert -f raw -O vpc -o subformat=fixed,force_size=on "$B/a.raw" "$B/qemu-fixed.vhd"
vhd verify "$B/qemu-fixed.vhd" >/dev/null || fail "qemu-img fixed VHD refused"
cmp -n "$size" "$B/a.vhd" "$B/qemu-fixed.vhd" || fail "qemu-img data region differs"
echo "qemu-img fixed VHD of the same disk verifies"

echo "== negative controls (refused before upload)"
refuse size-not-mib-aligned vhd build --out "$B/x.vhd" --size 67109376 --file A=/dev/null
qemu-img convert -f raw -O vpc -o subformat=dynamic "$B/a.raw" "$B/dyn.vhd"
refuse dynamic-vhd vhd verify "$B/dyn.vhd"
head -c $((64 * 1024 * 1024 + 512)) /dev/zero > "$B/odd.raw"
qemu-img convert -f raw -O vpc -o subformat=fixed,force_size=on "$B/odd.raw" "$B/odd.vhd"
refuse size-not-mib-aligned vhd verify "$B/odd.vhd"
cp "$B/a.vhd" "$B/flip.vhd"; printf '\x01' | dd of="$B/flip.vhd" bs=1 seek=$((size + 40)) conv=notrunc status=none
refuse bad-footer-checksum vhd verify "$B/flip.vhd"
cp "$B/a.vhd" "$B/gpt.vhd"; printf 'X' | dd of="$B/gpt.vhd" bs=1 seek=$((size - 512)) conv=notrunc status=none
refuse bad-gpt vhd verify "$B/gpt.vhd"
head -c "$size" "$B/a.vhd" > "$B/nofooter.vhd"
refuse no-footer vhd verify "$B/nofooter.vhd"
refuse esp-too-small vhd build --out "$B/x.vhd" --size 32M --file A=/dev/null
refuse bad-path vhd build --out "$B/x.vhd" --file efi/boot/bootaa64.efi=/dev/null

echo "== guest: QEMU virt + EDK2 boots the placeholder EFI from the VHD"
fw=${FW:-}
if [ -z "$fw" ]; then
  qdir=$(dirname "$(dirname "$(readlink -f "$(command -v qemu-system-aarch64)")")")
  for c in /usr/share/qemu-efi-aarch64/QEMU_EFI.fd "$qdir/share/qemu/edk2-aarch64-code.fd" \
           /usr/share/qemu/edk2-aarch64-code.fd /usr/share/AAVMF/AAVMF_CODE.fd; do
    [ -f "$c" ] && { fw=$c; break; }
  done
fi
[ -n "$fw" ] || fail "no EDK2 aarch64 firmware (apt install qemu-efi-aarch64)"
echo "firmware $fw"
OUT="$B/probe" sh probe/build.sh
boot() {  # vhd log
  timeout 120 qemu-system-aarch64 -M virt -cpu cortex-a72 -m 256 -nographic -no-reboot -net none \
    -bios "$fw" -device virtio-blk-pci,drive=d \
    -drive if=none,id=d,driver=vpc,force_size_calc=current_size,read-only=on,file.driver=file,file.filename="$1" \
    < /dev/null 2>&1 | tr -d '\r' > "$2" || true
  grep -a "TIROL AZ08" "$2" || true
}
vhd build --out "$B/boot.vhd" --file EFI/BOOT/BOOTAA64.EFI="$B/probe/BOOTAA64.EFI" \
  --file TIROL/KERNEL.ELF="$B/in1/kernel.elf" >/dev/null
expect=$(python3 -I - "$B/in1/kernel.elf" <<'PY'
import sys
d = open(sys.argv[1], "rb").read(); h = 0xcbf29ce484222325
for b in d: h = ((h ^ b) * 0x100000001b3) & (2**64 - 1)
print(f"TIROL AZ08 PROBE KERNEL {len(d)} {h:016x}")
PY
)
boot "$B/boot.vhd" "$L/guest.txt"
grep -qx "$expect" "$L/guest.txt" || fail "guest did not read the kernel back: want '$expect'"
grep -qx "TIROL AZ08 PROBE END" "$L/guest.txt" || fail "guest did not finish"
echo "guest read the kernel from the ESP: $expect"
# Negative: the same probe on an image without the kernel must report an error, not a hash.
vhd build --out "$B/nokernel.vhd" --file EFI/BOOT/BOOTAA64.EFI="$B/probe/BOOTAA64.EFI" >/dev/null
boot "$B/nokernel.vhd" "$L/guest-nokernel.txt"
grep -q "^TIROL AZ08 PROBE ERROR " "$L/guest-nokernel.txt" || fail "missing kernel not reported"
! grep -q "PROBE KERNEL" "$L/guest-nokernel.txt" || fail "missing kernel produced a hash"
echo "guest without a kernel reports PROBE ERROR"

echo "== azure.sh against a fake az (no network, no credentials)"
mkdir -p "$B/fakebin"; ln -sf "$here/tools/fakeaz.sh" "$B/fakebin/az"
az_run() {  # log fail-words args...
  local log=$1 failw=$2; shift 2; : > "$log"
  env -u CI -u GITHUB_ACTIONS PATH="$B/fakebin:$PATH" FAKEAZ_LOG="$log" FAKEAZ_FAIL="$failw" \
    EVIDENCE="$B/evidence" AZURE_DEV_CLIENT_ID=fake-id AZURE_DEV_CLIENT_SECRET=fake-secret-value \
    AZURE_DEV_TENANT_ID=fake-tenant AZURE_DEV_SUBSCRIPTION_ID=fake-sub bash azure.sh "$@"
}
az_run "$L/az-ok.log" "" roundtrip "$B/a.vhd" > "$L/az-ok.out" 2>&1 || { cat "$L/az-ok.out"; fail "fake roundtrip"; }
! grep -q fake-secret-value "$L/az-ok.out" || fail "secret printed"
! grep -q fake-storage-key "$L/az-ok.out" || fail "storage key printed"
grep -q '"accepted": true' "$B"/evidence/azure-*.json || fail "facts not recorded"
creates=$(grep -cE '^(group|storage account|sig|sig image-definition|sig image-version) create' "$L/az-ok.log")
untagged=$(grep -E '^(group|storage account|sig|sig image-definition|sig image-version) create' "$L/az-ok.log" | grep -vc -- '--tags tirol=1 tirol-ticket=AZ08' || true)
[ "$creates" = 5 ] && [ "$untagged" = 0 ] || fail "$creates creates, $untagged without the tirol tag"
grep -q -- '--architecture Arm64' "$L/az-ok.log" && grep -q -- '--hyper-v-generation V2' "$L/az-ok.log" \
  && grep -q -- '--features SecurityType=Standard' "$L/az-ok.log" && grep -q -- '--type page' "$L/az-ok.log" \
  || fail "image definition flags"
[ "$(tail -3 "$L/az-ok.log" | head -1 | cut -d' ' -f1-2)" = "group delete" ] || fail "roundtrip did not end with group delete"
echo "roundtrip: 5 creates all tagged tirol, Arm64/V2/Standard, page blob, group deleted"
if az_run "$L/az-fail.log" "storage blob upload" roundtrip "$B/a.vhd" > "$L/az-fail.out" 2>&1; then
  fail "failed upload returned success"; fi
grep -q '^group delete' "$L/az-fail.log" || fail "group not deleted after a failed upload"
grep -q 'exists after delete: false' "$L/az-fail.out" || fail "deletion not proven"
echo "failed upload: group still deleted and proven gone"
if az_run "$L/az-dyn.log" "" roundtrip "$B/dyn.vhd" > "$L/az-dyn.out" 2>&1; then fail "dynamic VHD uploaded"; fi
[ ! -s "$L/az-dyn.log" ] || fail "az called for a refused VHD"
echo "dynamic VHD: refused before any az call"
az_run "$L/az-clean.log" "" cleanup > "$L/az-clean.out" 2>&1 || fail "cleanup"
grep -q '^group delete --name tirol-az08-aaaa' "$L/az-clean.log" && ! grep -q 'someone-else' <(grep '^group delete' "$L/az-clean.log") \
  || fail "cleanup touched the wrong groups"
if env CI=1 bash azure.sh cleanup > "$L/az-ci.out" 2>&1; then fail "ran in CI"; fi
grep -q 'refusing to run in CI' "$L/az-ci.out" || fail "CI refusal"
echo "cleanup deletes only tirol-az08-* groups; CI refused"

echo "AZ08 CHECK PASS"
