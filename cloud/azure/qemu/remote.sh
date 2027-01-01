#!/usr/bin/env bash
# AZ01, runs ON the Azure Arm64 VM as the admin user. Installs the B06 toolchain the way
# the Components CI row does, checks for /dev/kvm, runs integration/raw/check.sh unchanged,
# then an E07 capture of the G1 ELF under the ticket this round was issued.
# Usage: remote.sh <src dir> <ticket>   (src = this commit + E07 qa/demos, ledger at cloud/azure/qemu/evidence/ledger.jsonl)
set -euo pipefail
src=$1 ticket=$2
out=$HOME/az01-out
rm -rf "$out"; mkdir -p "$out"
exec > >(tee "$out/remote.log") 2>&1
t_start=$(date +%s)
echo "== host"
uname -a; nproc; grep -m1 -i 'model name\|CPU part' /proc/cpuinfo || true; lscpu | grep -i 'model name\|vendor' || true
. /etc/os-release; echo "os: $PRETTY_NAME"
echo "== /dev/kvm"
if [ -e /dev/kvm ]; then kvm=present; ls -l /dev/kvm; else kvm=absent; echo "/dev/kvm absent"; fi
dmesg 2>/dev/null | grep -i kvm | head -5 || true
echo "== install (apt as in the Components CI row, rustup 1.90.0)"
t_apt=$(date +%s)
sudo DEBIAN_FRONTEND=noninteractive apt-get -qq update
sudo DEBIAN_FRONTEND=noninteractive apt-get -qq install -y --no-install-recommends \
    ca-certificates curl git build-essential python3 qemu-system-arm llvm lld >/dev/null
[ -x "$HOME/.cargo/bin/rustc" ] || curl -sSf https://sh.rustup.rs | sh -s -- -q -y --profile minimal \
    --default-toolchain 1.90.0 --component rustfmt --target aarch64-unknown-none-softfloat
export PATH="$HOME/.cargo/bin:$PATH"
t_tools=$(date +%s)
qemu=$(qemu-system-aarch64 --version | head -1); echo "$qemu"; rustc -V; llvm-mc --version | grep -i version | head -1; python3 --version
qemu-system-aarch64 -machine help | grep -q '^virt-8.2 ' || { echo "virt-8.2 missing"; exit 3; }
if [ "$kvm" = present ]; then
    # Only a probe: the A08 profile pins TCG, so a KVM result would be a separate profile.
    timeout 20 qemu-system-aarch64 -machine virt -accel kvm -cpu host -display none -nodefaults -S \
        -monitor none -serial none </dev/null & p=$!; sleep 3
    if kill -0 $p 2>/dev/null; then kvm_usable=yes; kill $p; else kvm_usable=no; fi; wait $p 2>/dev/null || true
else kvm_usable=no; fi
echo "kvm usable by QEMU: $kvm_usable"
echo "== B06 integration/raw/check.sh (unchanged)"
cd "$src"
t_check=$(date +%s)
set +e; integration/raw/check.sh > "$out/check.log" 2>&1; check_rc=$?; set -e
t_check_end=$(date +%s)
tail -5 "$out/check.log"; echo "check.sh exit $check_rc in $((t_check_end - t_check)) s"
cp integration/raw/build/logs/g1-1.json integration/raw/build/logs/g1-2.json "$out/" 2>/dev/null || true
echo "== E07 capture of the G1 ELF, ticket $ticket"
elf=integration/raw/build/k/-/aarch64-unknown-none-softfloat/debug/tirol-raw
sha256sum "$elf" | tee "$out/elf.sha256"
t_cap=$(date +%s)
set +e
python3 -m qa.demos.demo --ledger cloud/azure/qemu/evidence/ledger.jsonl capture --ticket "$ticket" \
    --out "$out/bundle" --qemu "$elf" --input-addr 0x41000000 --timeout 120
cap_rc=$?; set -e
t_end=$(date +%s)
python3 - "$out/host.json" <<PY
import json, sys
json.dump({"kvm_dev": "$kvm", "kvm_usable": "$kvm_usable", "accel": "tcg", "qemu": "$qemu",
           "os": "$PRETTY_NAME", "uname": "$(uname -srm)", "nproc": $(nproc),
           "seconds": {"tools": $((t_tools - t_apt)), "check": $((t_check_end - t_check)),
                       "capture": $((t_end - t_cap)), "total": $((t_end - t_start))},
           "check_rc": $check_rc, "capture_rc": $cap_rc}, open(sys.argv[1], "w"), indent=1)
PY
cat "$out/host.json"
exit $(( check_rc != 0 || cap_rc != 0 ))
