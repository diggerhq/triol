# D02 stage: build Scion at a pinned revision (same pin and build steps as A10), then run the frozen D01
# jq corpus on it with the pinned jq-macos-arm64 hash, plus controls. Ubuntu 24.04 x86_64, no /dev/kvm.
set -u
SC_REV=${SC_REV:-21f78c4d0a162bf5e9978763d25795e7e8263dc2}
JQ=https://github.com/jqlang/jq/releases/download/jq-1.8.2
REPEAT=${REPEAT:-6}
ts() { date -u +%FT%T.%3NZ; }
step() { echo "== $(ts) STEP $*"; }
tm() { local s=$(date +%s.%N); "$@"; local rc=$?; echo "time: $(echo "$(date +%s.%N) - $s" | bc) s rc=$rc :: $*"; return $rc; }
step host; uname -srm; nproc; free -m | sed -n 2p; . /etc/os-release; echo "$PRETTY_NAME"; ls -l /dev/kvm 2>&1; cat /work/repo/BUNDLE
step apt
export DEBIAN_FRONTEND=noninteractive
tm sh -c 'apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates curl git bc file xz-utils build-essential pkg-config sudo \
  clang-18 lld-18 llvm-18 clang-20 llvm-20 mingw-w64 cmake ninja-build libboost-dev python3 qemu-user \
  libsdl2-dev libfreetype-dev libfontconfig-dev libpng-dev libjpeg-turbo8-dev libcurl4-openssl-dev >/tmp/apt.log 2>&1' || { tail -30 /tmp/apt.log; exit 10; }
update-alternatives --install /usr/bin/clang clang /usr/bin/clang-18 100 >/dev/null; update-alternatives --install /usr/bin/clang++ clang++ /usr/bin/clang++-18 100 >/dev/null
qemu-aarch64 --version | head -1; python3 --version
step rust
tm sh -c 'curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/tmp/rust.log 2>&1'; . $HOME/.cargo/env; rustc --version
step clone
tm git clone -q https://github.com/inigo99/scion /work/scion; cd /work/scion && git checkout -q $SC_REV && git rev-parse HEAD
step fetch-deps;  tm scripts/fetch-deps.sh > /tmp/deps.log 2>&1 || { tail -40 /tmp/deps.log; exit 20; }
step dynarmic-win; tm scripts/build-dynarmic.sh > /tmp/dw.log 2>&1 || { tail -40 /tmp/dw.log; exit 21; }
step dynarmic-linux; tm scripts/build-dynarmic.sh --linux > /tmp/dl.log 2>&1 || { tail -40 /tmp/dl.log; exit 22; }
step rust-targets; tm scripts/rust-targets.sh x86_64-pc-windows-gnu > /tmp/rt.log 2>&1 || { tail -20 /tmp/rt.log; exit 23; }
step build-core; tm src/build.sh > /tmp/core.log 2>&1 || { tail -60 /tmp/core.log; exit 24; }
sha256sum bin/scion; /work/scion/bin/scion --version; du -sh bin
step acquire
mkdir -p /work/bin && cd /work/bin
for a in macos-arm64 macos-amd64 linux-amd64 linux-arm64; do tm curl -fsSL -o jq-$a $JQ/jq-$a; chmod +x jq-$a; done
sha256sum jq-*; file jq-*
step startup-baselines
for i in 1 2 3; do tm /work/scion/bin/scion --version >/dev/null; done
for i in 1 2 3; do tm qemu-aarch64 /work/bin/jq-linux-arm64 --version >/dev/null; done
cd /work/repo
CASES=qa/external/cases/jq-1.8.2-macos-arm64.json; EXP=qa/external/expected/jq-1.8.2-macos-arm64
sha256sum $CASES
python3 -m research.comparison.tools.altrun measure-self
AR="python3 -m research.comparison.tools.altrun run --cases $CASES --expected $EXP --repeat $REPEAT"
mkdir -p /work/out
step run-scion-arm64-jit
tm $AR --system scion-0.6.3-arm64-dynarmic --exe /work/bin/jq-macos-arm64 --prefix /work/scion/bin/scion --out /work/out/scion-arm64
step run-scion-x86_64-control
tm $AR --system scion-0.6.3-x86_64-native --control --exe /work/bin/jq-macos-amd64 --prefix /work/scion/bin/scion --out /work/out/scion-x86_64
step run-linux-amd64-native-control
tm $AR --system linux-amd64-native --control --exe /work/bin/jq-linux-amd64 --out /work/out/linux-amd64
step run-linux-arm64-qemu-user-control
tm $AR --system linux-arm64-qemu-user-tcg --control --exe /work/bin/jq-linux-arm64 --prefix /usr/bin/qemu-aarch64 --out /work/out/linux-arm64-qemu
step negative
# identical-hash rule: a non-pinned binary without --control must be refused before any run
$AR --system neg --exe /work/bin/jq-macos-amd64 --prefix /work/scion/bin/scion --out /work/out/neg; echo "neg-wrong-hash rc=$? (expect 2)"
step pack
tar -czf /work/out.tgz -C /work out && sha256sum /work/out.tgz
echo '-----BEGIN D02 OUT-----'; base64 -w 76 /work/out.tgz; echo '-----END D02 OUT-----'
step done
