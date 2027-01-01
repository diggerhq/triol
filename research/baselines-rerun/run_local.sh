#!/usr/bin/env bash
# A10-R: build and boot the pinned PureDarwin ARM64 virt minimal image on this Linux host (no KVM: QEMU TCG).
# Usage: run_local.sh build            -> nix build image + runner into $WORK (Hydra substituter, --fallback kept)
#        run_local.sh boot NAME STATE  -> one boot captured by A10's tsrun with this subtree's profile
# Build products stay in $WORK (outside Git). Nix here is unprivileged: /nix/store is read-only, so Nix uses a
# chroot store ($STORE). This container refuses sethostname even in a user namespace, so Nix's build sandbox
# cannot start; instead Nix itself runs as mapped root in a user+mount namespace with $STORE/nix bound on /nix
# (a plain local store, sandbox = false as in A10's Modal stage). The runner is executed the same way.
set -u
HERE=$(cd "$(dirname "$0")" && pwd); A10=$HERE/../baselines
PD_REV=${PD_REV:-d475298d49e98a2bcded2588d2fbe5bfbfacdb0a}
WORK=${WORK:-${TMPDIR:-/tmp}/pdr}
STORE=${STORE:-$HOME/.local/share/nix/root}
BOOT_TIMEOUT=${BOOT_TIMEOUT:-1500}
PROFILE=$HERE/profiles/puredarwin-arm64-virt-minimal-r.json
export NIX_CONFIG=$'experimental-features = nix-command flakes\nbuild-users-group =\nsandbox = false\nmax-jobs = auto\nextra-substituters = https://hydra.lab004.dev\nextra-trusted-public-keys = hydra.lab004.dev-1:gPXVaEarmWgIFDuqmpf+9gXetBCC9jxzkZg+CZ8cC+M='
NIX_FLAGS="--fallback --option download-attempts 10 --option connect-timeout 30"
ts() { date -u +%FT%T.%3NZ; }
step() { echo "== $(ts) STEP $*"; }
NIXP=$(dirname "$(dirname "$(readlink -f "$(command -v nix)")")")
nixns() { unshare -Urm sh -c 'mount --bind "$0/nix" /nix && exec "$@"' "$STORE" "$NIXP/bin/nix" "$@"; }
case "${1:-}" in
build)
  step host; uname -srm; nproc; free -m | sed -n 2p; ls -l /dev/kvm 2>&1; nix --version
  nix copy --no-check-sigs --to "local?root=$STORE" "$NIXP" && nixns store info
  step clone
  [ -d "$WORK/pd" ] || git clone -q https://github.com/PureDarwin/PureDarwin "$WORK/pd"
  cd "$WORK/pd" && git checkout -q -B main "$PD_REV" && git submodule update --init --depth 1 >/dev/null 2>&1
  git rev-parse HEAD; git submodule status; sha256sum flake.lock
  step build-image; S=$(date +%s)
  nixns build $NIX_FLAGS -L --out-link "$WORK/img" .#image-arm64-virt-minimal > "$WORK/build-img.log" 2>&1; RC=$?
  echo "build-image rc=$RC seconds=$(( $(date +%s) - S )) copied_paths=$(grep -c '^copying path' "$WORK/build-img.log") built_drvs=$(grep -c "^building '" "$WORK/build-img.log")"
  grep -E "^building '|^error" "$WORK/build-img.log" | tail -40
  [ $RC = 0 ] || { grep -E "^error|HTTP error|failed" "$WORK/build-img.log" | sort | uniq -c | sort -rn | head -30; tail -60 "$WORK/build-img.log"; exit 20; }
  step build-runner; S=$(date +%s)
  nixns build $NIX_FLAGS --out-link "$WORK/runner" .#runners.arm64-virt-runner > "$WORK/build-run.log" 2>&1; RC=$?
  echo "build-runner rc=$RC seconds=$(( $(date +%s) - S )) copied_paths=$(grep -c '^copying path' "$WORK/build-run.log") built_drvs=$(grep -c "^building '" "$WORK/build-run.log")"
  [ $RC = 0 ] || { tail -40 "$WORK/build-run.log"; exit 21; }
  step artifacts
  IMG=$(readlink "$WORK/img"); RUN=$(readlink "$WORK/runner"); echo "image $IMG"; echo "runner $RUN"
  ls -l "$STORE$IMG"/; sha256sum "$STORE$IMG"/*.img
  Q=$(grep -o '/nix/store/[^ :"]*qemu[^/ :"]*' "$STORE$RUN/bin/puredarwin-arm64-virt" | head -1); echo "qemu $Q"
  step done ;;
boot)
  NAME=$2; STATE=$3; IMG=$(readlink "$WORK/img"); RUN=$(readlink "$WORK/runner")
  IMGF=$(cd "$STORE$IMG" && ls *.img | head -1)
  step boot-$NAME state=$STATE image=$IMG/$IMGF
  mkdir -p "$STATE"; ls -l "$STATE"
  export PUREDARWIN_IMAGE=$IMG/$IMGF PUREDARWIN_VM_VGA=none PUREDARWIN_VM_DISPLAY=none PUREDARWIN_ARM64_VM_STATE_DIR=$STATE
  python3 "$A10/tools/tsrun.py" --profile "$PROFILE" --out "$WORK/boot-$NAME.log" --timeout "$BOOT_TIMEOUT" -- \
    unshare -Urm sh -c 'mount --bind "$0/nix/store" /nix/store && exec "$1/bin/puredarwin-arm64-virt"' "$STORE" "$RUN" > /dev/null
  tail -3 "$WORK/boot-$NAME.log" | cut -c1-300; sha256sum "$WORK/boot-$NAME.log"
  step done ;;
startup)
  # Emulator-only startup (machine built, guest paused by -S), same runner, image and namespace as a boot.
  STATE=$2; IMG=$(readlink "$WORK/img"); RUN=$(readlink "$WORK/runner"); IMGF=$(cd "$STORE$IMG" && ls *.img | head -1)
  mkdir -p "$STATE"
  PUREDARWIN_IMAGE=$IMG/$IMGF PUREDARWIN_VM_VGA=none PUREDARWIN_VM_DISPLAY=none PUREDARWIN_ARM64_VM_STATE_DIR=$STATE \
  python3 "$HERE/tools/emu_startup.py" -- \
    unshare -Urm sh -c 'mount --bind "$0/nix/store" /nix/store && r=$1 && shift && exec "$r/bin/puredarwin-arm64-virt" "$@"' "$STORE" "$RUN" ;;
*) echo "usage: $0 build | boot NAME STATE_DIR | startup STATE_DIR" >&2; exit 2 ;;
esac
