# D02 stage: Tirol's own side on the same Modal shape as the Scion stage. Tirol cannot run jq yet
# (no user-mode loader on main), so this measures only what exists: kernel build and boot to READY
# under QEMU TCG (single vCPU, 512 MiB), cold and warm, with wall time and peak RSS.
set -u
RUNS=${RUNS:-6}
ts() { date -u +%FT%T.%3NZ; }
step() { echo "== $(ts) STEP $*"; }
tm() { local s=$(date +%s.%N); "$@"; local rc=$?; echo "time: $(echo "$(date +%s.%N) - $s" | bc) s rc=$rc :: $*"; return $rc; }
step host; uname -srm; nproc; free -m | sed -n 2p; ls -l /dev/kvm 2>&1; cat /work/repo/BUNDLE
step apt
export DEBIAN_FRONTEND=noninteractive
tm sh -c 'apt-get update -qq && apt-get install -y -qq --no-install-recommends build-essential python3 qemu-system-arm time >/tmp/apt.log 2>&1' || { tail -30 /tmp/apt.log; exit 10; }
qemu-system-aarch64 --version | head -1
step rust
tm sh -c 'curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none >/tmp/rust.log 2>&1'; . $HOME/.cargo/env
cd /work/repo
tm rustup toolchain install 1.90.0 --profile minimal --component rustfmt --target aarch64-unknown-none-softfloat >/tmp/tc.log 2>&1; rustc --version
step build-kernel
tm make kernel >/tmp/k.log 2>&1 || { tail -30 /tmp/k.log; exit 20; }
ELF=build/kernel/aarch64-unknown-none-softfloat/debug/tirol-boot; sha256sum $ELF
step boot
for i in $(seq $RUNS); do
  /usr/bin/time -f "BOOTSAMPLE run=$i wall_s=%e maxrss_kib=%M user_s=%U sys_s=%S rc=%x" python3 -m qa.runner.boot $ELF --ram 512 > /tmp/boot$i.log 2>/tmp/boot$i.time
  cat /tmp/boot$i.time | grep BOOTSAMPLE; tail -5 /tmp/boot$i.log | tr '\n' '|'; echo
done
step negative
# negative control: forced panic must be reported as a failure by the runner
tm make panic > /tmp/panic.log 2>&1; echo "panic rc=$? (expect 0: runner saw the expected panic)"; tail -3 /tmp/panic.log
step done
