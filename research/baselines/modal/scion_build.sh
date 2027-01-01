# Stage: build Scion core from a pinned source revision on Ubuntu 24.04 x86_64, then run original probes
# (arm64 and x86_64 Mach-O, built here with clang + ld64.lld against Scion's own sdk/ and bin/lib) and controls.
set -u
SC_REV=${SC_REV:-21f78c4d0a162bf5e9978763d25795e7e8263dc2}
RUNS=${RUNS:-10}
ts() { date -u +%FT%T.%3NZ; }
step() { echo "== $(ts) STEP $*"; }
tm() { local s=$(date +%s.%N); "$@"; local rc=$?; echo "time: $(echo "$(date +%s.%N) - $s" | bc) s rc=$rc :: $*"; return $rc; }
step host; uname -srm; nproc; free -m | sed -n 2p; . /etc/os-release; echo "$PRETTY_NAME"; ls -l /dev/kvm 2>&1
step apt
export DEBIAN_FRONTEND=noninteractive
tm sh -c 'apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates curl git bc file xz-utils build-essential pkg-config sudo \
  clang-18 lld-18 llvm-18 clang-20 llvm-20 mingw-w64 cmake ninja-build libboost-dev python3 \
  libsdl2-dev libfreetype-dev libfontconfig-dev libpng-dev libjpeg-turbo8-dev libcurl4-openssl-dev >/tmp/apt.log 2>&1' || { tail -30 /tmp/apt.log; exit 10; }
update-alternatives --install /usr/bin/clang clang /usr/bin/clang-18 100 >/dev/null; update-alternatives --install /usr/bin/clang++ clang++ /usr/bin/clang++-18 100 >/dev/null
clang --version | head -1; x86_64-w64-mingw32-g++-posix --version | head -1; g++ --version | head -1
step rust
tm sh -c 'curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/tmp/rust.log 2>&1'; . $HOME/.cargo/env; rustc --version
step clone
tm git clone -q https://github.com/inigo99/scion /work/scion; cd /work/scion && git checkout -q $SC_REV && git rev-parse HEAD
step fetch-deps
tm scripts/fetch-deps.sh > /tmp/deps.log 2>&1 || { tail -40 /tmp/deps.log; exit 20; }
du -sh deps; (cd deps && for d in */; do [ -d "$d/.git" ] && echo "$d $(git -C $d rev-parse HEAD)"; done)
step build-dynarmic-win
tm scripts/build-dynarmic.sh > /tmp/dyn-win.log 2>&1 || { tail -40 /tmp/dyn-win.log; exit 21; }
step build-dynarmic-linux
tm scripts/build-dynarmic.sh --linux > /tmp/dyn-lin.log 2>&1 || { tail -40 /tmp/dyn-lin.log; exit 22; }
step rust-targets
tm scripts/rust-targets.sh x86_64-pc-windows-gnu > /tmp/rt.log 2>&1 || { tail -20 /tmp/rt.log; exit 23; }
step build-core
tm src/build.sh > /tmp/core.log 2>&1 || { tail -60 /tmp/core.log; exit 24; }
tail -5 /tmp/core.log; ls -l bin/scion; file bin/scion; sha256sum bin/scion; ls bin/lib | wc -l; sha256sum bin/lib/libSystem.B.dylib
step build-probes
mkdir -p /work/p; LD=$(command -v ld64.lld-18)
for a in arm64 x86_64; do
  clang -target $a-apple-macos11 -isysroot sdk/darwin -O2 -c /work/a10/inputs/a10probe.c -o /work/p/probe_$a.o &&
  $LD -arch $a -platform_version macos 11.0 11.0 -o /work/p/probe_$a /work/p/probe_$a.o bin/lib/libSystem.B.dylib
done
clang -target arm64-apple-macos11 -c /work/a10/inputs/a10raw_arm64.s -o /work/p/raw_arm64.o &&
  $LD -arch arm64 -platform_version macos 11.0 11.0 -o /work/p/raw_arm64 /work/p/raw_arm64.o bin/lib/libSystem.B.dylib
head -c 100 /work/p/probe_arm64 > /work/p/truncated_arm64     # negative: truncated Mach-O
printf 'not a mach-o\n' > /work/p/notmacho; chmod +x /work/p/*
file /work/p/*; sha256sum /work/p/*
step acquire-jq
curl -fsSL -o /work/p/jq-macos-arm64 https://github.com/jqlang/jq/releases/download/jq-1.8.2/jq-macos-arm64 && chmod +x /work/p/jq-macos-arm64
sha256sum /work/p/jq-macos-arm64; file /work/p/jq-macos-arm64
run() { # name expected_rc stdin cmd...
  local name=$1 exp=$2 in=$3; shift 3
  local s=$(date +%s.%N); printf '%b' "$in" | timeout 120 "$@" > /tmp/o 2> /tmp/e; local rc=$?
  local t=$(echo "$(date +%s.%N) - $s" | bc)
  local res=fail
  case $exp in
    nz:*) [ "$rc" != 0 ] && [ "$rc" != 124 ] && grep -qE "${exp#nz:}" /tmp/e && res=pass ;;   # nonzero, not a timeout, named error
    *) [ "$rc" = "$exp" ] && res=pass ;;
  esac
  echo "RESULT name=$name expected_rc=$exp rc=$rc wall_s=$t status=$res stdout_sha256=$(sha256sum </tmp/o | cut -c1-64)"
  echo "  stdout: $(head -c 300 /tmp/o | tr '\n' '|')"; echo "  stderr: $(head -c 600 /tmp/e | tr '\n' '|')"
}
S=/work/scion/bin/scion
step runs
run scion-version 0 '' $S --version
run probe-arm64-cold 37 '' $S /work/p/probe_arm64
run probe-x86_64-cold 37 '' $S /work/p/probe_x86_64
for i in $(seq $RUNS); do run probe-arm64-warm-$i 37 '' $S /work/p/probe_arm64; done
for i in $(seq $RUNS); do run probe-x86_64-warm-$i 37 '' $S /work/p/probe_x86_64; done
run raw-arm64 37 '' $S /work/p/raw_arm64
run probe-wrong-expect-ctl 0 '' $S /work/p/probe_arm64   # control: must report fail (rc 37 != 0)
run neg-truncated 'nz:truncated' '' $S /work/p/truncated_arm64
run neg-notmacho 'nz:no Mach-O slice' '' $S /work/p/notmacho
run neg-missing 'nz:does not exist' '' $S /work/p/does-not-exist
run jq-version 0 '' $S /work/p/jq-macos-arm64 --version
run jq-filter 0 '{"a":[1,2,3]}\n' $S /work/p/jq-macos-arm64 -c '.a|map(.*2)'
for i in $(seq $RUNS); do run jq-filter-warm-$i 0 '{"a":[1,2,3]}\n' $S /work/p/jq-macos-arm64 -c '.a|map(.*2)'; done
step done
