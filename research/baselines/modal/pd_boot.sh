# Stage 2: acquire (nix build, Hydra cache allowed) and boot PureDarwin ARM64 virt minimal under QEMU TCG.
# Pinned: PD_REV, Nix NIX_VER, flake.lock inside the pinned tree. Outputs go to stdout (captured by run_stage.py).
set -u
PD_REV=${PD_REV:-d475298d49e98a2bcded2588d2fbe5bfbfacdb0a}
NIX_VER=${NIX_VER:-2.28.3}
BOOT_TIMEOUT=${BOOT_TIMEOUT:-1200}
SUBST=${SUBST:-1}
BUILD_TIMEOUT=${BUILD_TIMEOUT:-5400}
NIX_FLAGS=${NIX_FLAGS:---fallback --option download-attempts 10 --option connect-timeout 30}
ts() { date -u +%FT%T.%3NZ; }
step() { echo "== $(ts) STEP $*"; }
step host; uname -srm; nproc; free -m | sed -n 2p; ls -l /dev/kvm 2>&1
step nix-install
export NIX_CONFIG=$'build-users-group =\nsandbox = false\nexperimental-features = nix-command flakes\nmax-jobs = auto'
if [ "$SUBST" = 1 ]; then
  NIX_CONFIG+=$'\nextra-substituters = https://hydra.lab004.dev\nextra-trusted-public-keys = hydra.lab004.dev-1:gPXVaEarmWgIFDuqmpf+9gXetBCC9jxzkZg+CZ8cC+M='
fi
export USER=root HOME=/root
curl -fsSL -o /tmp/nix.tar.xz https://releases.nixos.org/nix/nix-$NIX_VER/nix-$NIX_VER-x86_64-linux.tar.xz && sha256sum /tmp/nix.tar.xz
mkdir -m 0755 -p /nix && mkdir -p /tmp/nixinst && tar -xJf /tmp/nix.tar.xz -C /tmp/nixinst && sh /tmp/nixinst/nix-*/install --no-daemon --no-channel-add >/dev/null 2>&1
. /root/.nix-profile/etc/profile.d/nix.sh; nix --version || exit 10
step clone
git clone -q https://github.com/PureDarwin/PureDarwin /work/pd && cd /work/pd && git checkout -q -B main $PD_REV && git submodule update --init --depth 1 >/dev/null 2>&1
git rev-parse HEAD; git submodule status; sha256sum flake.lock
step build-image
S=$(date +%s)
/usr/bin/time -v timeout $BUILD_TIMEOUT nix build $NIX_FLAGS -L --print-build-logs --out-link /work/img .#image-arm64-virt-minimal > /tmp/build-img.log 2>&1; RC=$?
echo "build-image rc=$RC seconds=$(( $(date +%s) - S ))"
echo "copied_paths=$(grep -c '^copying path' /tmp/build-img.log) built_drvs=$(grep -c "^building '" /tmp/build-img.log)"
grep -E "^building '|^error|^\s+(Elapsed|Maximum resident)" /tmp/build-img.log | tail -40
[ $RC = 0 ] || { [ $RC = 124 ] && echo "BLOCKED build-image timeout after ${BUILD_TIMEOUT}s"; grep -E "^error|HTTP error|failed" /tmp/build-img.log | sort | uniq -c | sort -rn | head -30; tail -80 /tmp/build-img.log; exit 20; }
step build-runner
S=$(date +%s)
timeout $BUILD_TIMEOUT nix build $NIX_FLAGS --out-link /work/runner .#runners.arm64-virt-runner > /tmp/build-run.log 2>&1; RC=$?
echo "build-runner rc=$RC seconds=$(( $(date +%s) - S )) copied_paths=$(grep -c '^copying path' /tmp/build-run.log) built_drvs=$(grep -c "^building '" /tmp/build-run.log)"
[ $RC = 0 ] || { tail -40 /tmp/build-run.log; exit 21; }
step artifacts
readlink -f /work/img /work/runner; ls -l /work/img/; du -shL /work/img
sha256sum /work/img/*.img
nix path-info -S --closure-size /work/img /work/runner
QEMU=$(grep -o '/nix/store/[^ :"]*qemu[^/ :"]*' /work/runner/bin/puredarwin-arm64-virt | head -1); echo "qemu store: $QEMU"
for b in $(nix-store -qR /work/runner | grep qemu | head -3); do [ -x $b/bin/qemu-system-aarch64 ] && $b/bin/qemu-system-aarch64 --version | head -1; done
cat /work/runner/bin/puredarwin-arm64-virt | grep -n -E 'AAVMF|exec qemu' | head
for run in cold warm; do
  step boot-$run
  export PUREDARWIN_IMAGE=$(ls /work/img/*.img | head -1) PUREDARWIN_VM_VGA=none PUREDARWIN_VM_DISPLAY=none
  export PUREDARWIN_ARM64_VM_STATE_DIR=/tmp/pdstate-$run
  python3 /work/a10/tools/tsrun.py --profile /work/a10/profiles/puredarwin-arm64-virt-minimal.json \
    --out /tmp/boot-$run.log --timeout $BOOT_TIMEOUT -- /work/runner/bin/puredarwin-arm64-virt > /dev/null
  echo "--- transcript boot-$run (head 400, tail 80)"; head -400 /tmp/boot-$run.log; echo "..."; tail -80 /tmp/boot-$run.log
  echo "--- phases boot-$run"
  python3 /work/a10/tools/phases.py /work/a10/profiles/puredarwin-arm64-virt-minimal.json /tmp/boot-$run.log \
    --system puredarwin-$PD_REV --host-isa x86_64 --target-isa arm64 --accel tcg
  sha256sum /tmp/boot-$run.log
done
step done
