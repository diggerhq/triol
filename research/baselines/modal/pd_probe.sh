# Stage 1: acquisition probe for PureDarwin ARM64 minimal (pinned). Installs Nix, clones, evaluates,
# and asks Nix what it would fetch vs build. No build, no boot.
set -u
PD_REV=${PD_REV:-d475298d49e98a2bcded2588d2fbe5bfbfacdb0a}
NIX_VER=${NIX_VER:-2.28.3}
ts() { date -u +%FT%T.%3NZ; }
step() { echo "== $(ts) STEP $*"; }
step host; uname -a; nproc; free -m; df -h / /tmp | cat; grep -m1 'model name' /proc/cpuinfo; ls -l /dev/kvm 2>&1
step nix-install
export NIX_CONFIG=$'build-users-group =\nsandbox = false\nexperimental-features = nix-command flakes\nextra-substituters = https://hydra.lab004.dev\nextra-trusted-public-keys = hydra.lab004.dev-1:gPXVaEarmWgIFDuqmpf+9gXetBCC9jxzkZg+CZ8cC+M=\nmax-jobs = auto'
export USER=root HOME=/root
curl -fsSL -o /tmp/nix.tar.xz https://releases.nixos.org/nix/nix-$NIX_VER/nix-$NIX_VER-x86_64-linux.tar.xz && sha256sum /tmp/nix.tar.xz
mkdir -m 0755 -p /nix && mkdir -p /tmp/nixinst && tar -xJf /tmp/nix.tar.xz -C /tmp/nixinst && sh /tmp/nixinst/nix-*/install --no-daemon --no-channel-add 2>&1 | tail -5
. /root/.nix-profile/etc/profile.d/nix.sh; nix --version || exit 10
step clone
git clone -q https://github.com/PureDarwin/PureDarwin /work/pd && cd /work/pd && git checkout -q $PD_REV && git submodule update --init --depth 1 2>&1 | tail -2
git rev-parse HEAD; git submodule status; du -sh /work/pd
step eval-attrs
/usr/bin/time -v nix eval --raw .#packages.x86_64-linux.image-arm64-virt-minimal.drvPath 2>&1 | tail -30
nix eval --raw .#packages.x86_64-linux.arm64-virt-runner.drvPath; echo
step dry-run
/usr/bin/time -v nix build --dry-run .#image-arm64-virt-minimal .#arm64-virt-runner 2>&1 | tee /tmp/dry.txt | tail -60
echo "dry-run lines: $(wc -l </tmp/dry.txt)"; grep -c '\.drv$' /tmp/dry.txt
step out-path
nix path-info --json .#image-arm64-virt-minimal 2>&1 | head -5
OUT=$(nix eval --raw .#packages.x86_64-linux.image-arm64-virt-minimal.outPath); echo "$OUT"
H=$(basename "$OUT" | cut -c1-32); curl -s -o /dev/null -w '%{http_code}\n' https://hydra.lab004.dev/$H.narinfo
curl -s https://hydra.lab004.dev/$H.narinfo | head -12
step done
