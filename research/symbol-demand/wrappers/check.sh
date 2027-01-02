#!/bin/sh
set -eu
cd "$(dirname "$0")"
base=${SYMBOL_DEMAND:-..}
verify() {
    (cd "$base" && sha256sum -c - <<'EOF'
fc770f0ac9c896ad7803d0e24e411ade1c9fe9c89a1a8a0ccedf562460b3cae3  names.tsv
fedc37708dfa52e83311ea0c2b1ce6d12d817000b24eed2a53ea0f6f2300fcf3  apps.tsv
330fde91f99f7c913bb80707b8905c9f79b9bc30e60cf8e8da21a8d90de51043  tools/calls.py
EOF
    )
}
verify
python3 -IB test_scan.py -v
if [ "${1:-}" != --offline ]; then
    python3 -IB scan.py --check
    verify
fi
