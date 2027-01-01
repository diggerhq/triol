# D02 stage: the D01 jq corpus on a PureDarwin arm64 guest. Same pins and build flags as A10 attempt 2
# (research/baselines/modal/pd_boot.sh); jq goes in on a second read-only raw virtio disk, the shell is
# driven over serial by tools/serialdrive.py. QEMU TCG, x86_64 host, no /dev/kvm.
set -u
PD_REV=${PD_REV:-d475298d49e98a2bcded2588d2fbe5bfbfacdb0a}
NIX_VER=${NIX_VER:-2.28.3}
JQ=https://github.com/jqlang/jq/releases/download/jq-1.8.2/jq-macos-arm64
ts() { date -u +%FT%T.%3NZ; }
step() { echo "== $(ts) STEP $*"; }
step host; uname -srm; nproc; free -m | sed -n 2p; ls -l /dev/kvm 2>&1; cat /work/repo/BUNDLE
step nix-install
export NIX_CONFIG=$'build-users-group =\nsandbox = false\nexperimental-features = nix-command flakes\nmax-jobs = auto\nextra-substituters = https://hydra.lab004.dev\nextra-trusted-public-keys = hydra.lab004.dev-1:gPXVaEarmWgIFDuqmpf+9gXetBCC9jxzkZg+CZ8cC+M='
export USER=root HOME=/root
curl -fsSL -o /tmp/nix.tar.xz https://releases.nixos.org/nix/nix-$NIX_VER/nix-$NIX_VER-x86_64-linux.tar.xz && sha256sum /tmp/nix.tar.xz
mkdir -m 0755 -p /nix && mkdir -p /tmp/nixinst && tar -xJf /tmp/nix.tar.xz -C /tmp/nixinst && sh /tmp/nixinst/nix-*/install --no-daemon --no-channel-add >/dev/null 2>&1
. /root/.nix-profile/etc/profile.d/nix.sh; nix --version || exit 10
step clone
git clone -q https://github.com/PureDarwin/PureDarwin /work/pd && cd /work/pd && git checkout -q -B main $PD_REV && git submodule update --init --depth 1 >/dev/null 2>&1
git rev-parse HEAD; sha256sum flake.lock
NF="--fallback --option download-attempts 10 --option connect-timeout 30"
step build-image
S=$(date +%s); timeout 5400 nix build $NF --out-link /work/img .#image-arm64-virt-minimal > /tmp/bi.log 2>&1; RC=$?
echo "build-image rc=$RC seconds=$(( $(date +%s) - S )) built_drvs=$(grep -c "^building '" /tmp/bi.log)"; [ $RC = 0 ] || { tail -40 /tmp/bi.log; exit 20; }
step build-runner
S=$(date +%s); timeout 5400 nix build $NF --out-link /work/runner .#runners.arm64-virt-runner > /tmp/br.log 2>&1; RC=$?
echo "build-runner rc=$RC seconds=$(( $(date +%s) - S ))"; [ $RC = 0 ] || { tail -40 /tmp/br.log; exit 21; }
IMG=$(ls /work/img/*.img | head -1); sha256sum $IMG
step runner-script
cat /work/runner/bin/puredarwin-arm64-virt
step jq-disk
curl -fsSL -o /work/jq $JQ && sha256sum /work/jq; SIZE=$(stat -c %s /work/jq); echo size=$SIZE
cp /work/jq /work/jq.raw && truncate -s $(( (SIZE + 1048575) / 1048576 * 1048576 )) /work/jq.raw
# second disk: append to the runner's qemu argv (a patched copy on the sandbox; the store path is untouched)
sed 's|^exec qemu-system-aarch64 \\$|exec qemu-system-aarch64 -drive file=/work/jq.raw,if=none,id=d02jq,format=raw,readonly=on -device virtio-blk-pci,drive=d02jq \\|' \
  /work/runner/bin/puredarwin-arm64-virt > /work/run-d02.sh; chmod +x /work/run-d02.sh
diff /work/runner/bin/puredarwin-arm64-virt /work/run-d02.sh; grep -c d02jq /work/run-d02.sh || { echo "BLOCKED: runner exec line not patchable"; exit 30; }
cd /work/repo
python3 research/comparison/tools/pd_cmds.py qa/external/cases/jq-1.8.2-macos-arm64.json $SIZE > /work/cmds.json
export PUREDARWIN_IMAGE=$IMG PUREDARWIN_VM_VGA=none PUREDARWIN_VM_DISPLAY=none PUREDARWIN_ARM64_VM_STATE_DIR=/tmp/pdstate
step boot-and-run
/usr/bin/time -v python3 research/comparison/tools/serialdrive.py --script /work/cmds.json --out /work/serial.log --boot-timeout 1500 -- /work/run-d02.sh > /work/result.json 2>/tmp/time.txt
grep -E "Elapsed|Maximum resident" /tmp/time.txt
echo "--- serial (head 300 / tail 400)"; head -300 /work/serial.log | cut -c1-300; echo ...; tail -400 /work/serial.log | cut -c1-300
echo "--- result"; cat /work/result.json
step done
