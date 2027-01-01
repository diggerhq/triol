#!/usr/bin/env bash
# AZ01: run B06's G1 image on one small Azure Arm64 VM under QEMU and record it with E07.
#   run.sh ci      CI-equivalent capture on this (non-Azure) host, under the round's first ticket
#   run.sh azure   create VM -> remote.sh -> fetch -> delete (trap deletes even on failure)
#   run.sh grade   accept the Azure bundle, resubmit the CI bundle for the Azure ticket (must be
#                  rejected stale_challenge), write INDEX.md and results.json
# Needs az logged in (service principal from AZURE_DEV_*; never printed), ssh, python3; `ci`
# also needs the B06 toolchain locally. E07 (qa/demos) is taken from its branch at $E07_SHA.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
ev=$here/evidence
ledger=$ev/ledger.jsonl
E07_SHA=${E07_SHA:-d2ed70b3ad6a78d502323afb035d2630d42baf99}
RG=${AZ_RG:-oc-demo-weu}            # the SP cannot create resource groups; every resource is tagged
LOC=${AZ_LOCATION:-swedencentral}
SIZE=${AZ_SIZE:-Standard_D2pls_v6}  # Cobalt 100, 2 vCPU, 4 GiB
IMAGE=${AZ_IMAGE:-Canonical:ubuntu-24_04-lts:server-arm64:latest}
PRICE_HOUR=${AZ_PRICE_HOUR:-0.0662} # retail Linux, D2pls v6, swedencentral (prices.azure.com, 2027-01-01)
EVALUATOR=${EVALUATOR:-AZ01 worker (cs AZ01 thread)}
work=${WORK:-${TMPDIR:-/tmp}/az01}
mkdir -p "$work" "$ev"
demo() { (cd "$work/src" && python3 -m qa.demos.demo --ledger "$ledger" "$@"); }

prep() {  # source tree = this commit's files + E07's qa/demos at a pinned commit
    rm -rf "$work/src"; mkdir -p "$work/src"
    (cd "$root" && git ls-files -z --cached --others --exclude-standard | grep -zv '^cloud/azure/qemu/evidence/' \
        | xargs -0 tar -cf - ) | tar -xf - -C "$work/src"
    git -C "$root" fetch -q origin "$E07_SHA" 2>/dev/null || git -C "$root" fetch -q origin worker/E07
    git -C "$root" archive "$E07_SHA" qa/demos | tar -xf - -C "$work/src"
    mkdir -p "$work/src/cloud/azure/qemu/evidence"
}

ci() {
    prep
    t=$(demo issue --rung 2 --by "$EVALUATOR"); echo "ci ticket $t"
    (cd "$work/src" && integration/raw/check.sh > "$work/ci-check.log" 2>&1) || { tail "$work/ci-check.log"; exit 1; }
    tail -1 "$work/ci-check.log"
    demo capture --ticket "$t" --out "$ev/ci-$t" --qemu integration/raw/build/k/-/aarch64-unknown-none-softfloat/debug/tirol-raw \
        --input-addr 0x41000000 --timeout 120 --stand-in "CI-equivalent run on the x86_64 thread host (not Azure), replay source for the negative control"
    echo "$t" > "$ev/ci.ticket"
}

azure() {
    az account show -o none || { echo "az not logged in"; exit 1; }
    prep
    t=$(demo issue --rung 2 --by "$EVALUATOR"); echo "azure ticket $t"; echo "$t" > "$ev/azure.ticket"
    cp "$ledger" "$work/src/cloud/azure/qemu/evidence/ledger.jsonl"
    run=tirol-az01-$(date -u +%Y%m%d%H%M%S)
    tags="tirol=AZ01 run=$run"
    key=$work/id_$run; rm -f "$key" "$key.pub"; ssh-keygen -q -t ed25519 -N '' -f "$key"
    meta=$work/$run.json
    cleanup() {
        local rc=$?; set +e
        echo "== cleanup $run (exit $rc)"
        for pass in 1 2 3 4 5; do  # VM, then NIC, then IP/NSG, then VNet and disk; retry in order until empty
            ids=$(az resource list -g "$RG" --query "[?starts_with(name,'$run') || tags.run=='$run'].id" -o tsv)
            [ -z "$ids" ] && break
            for kind in virtualMachines networkInterfaces publicIPAddresses networkSecurityGroups virtualNetworks disks; do
                for id in $(echo "$ids" | grep -i "/$kind/"); do
                    echo "delete ${id##*/}"; az resource delete --ids "$id" -o none || echo "delete failed (pass $pass): ${id##*/}" >&2
                done
            done
        done
        left=$(az resource list -g "$RG" --query "[?starts_with(name,'$run') || tags.run=='$run'].id" -o tsv)
        t_del=$(date +%s)
        python3 - "$meta" "$left" "$t_del" <<'PY'
import json, sys
p, left, t_del = sys.argv[1], sys.argv[2].split(), int(sys.argv[3])
m = json.load(open(p)) if __import__("os").path.exists(p) else {}
m.update(deleted_at=t_del, resources_left=left)
json.dump(m, open(p, "w"), indent=1)
PY
        mkdir -p "$ev/azure-$t"; cp "$meta" "$ev/azure-$t/vm.json"
        if [ -n "$left" ]; then echo "CLEANUP INCOMPLETE: $left" >&2; exit 9; fi
        echo "all $run resources gone (az resource list: none named or tagged $run)"
        exit $rc
    }
    trap cleanup EXIT INT TERM
    t_create=$(date +%s)
    echo "{\"run\":\"$run\",\"size\":\"$SIZE\",\"region\":\"$LOC\",\"rg\":\"$RG\",\"image\":\"$IMAGE\",\"created_at\":$t_create}" > "$meta"
    myip=$(curl -s https://api.ipify.org)
    az network nsg create -g "$RG" -l "$LOC" -n "$run-nsg" --tags $tags -o none
    az network nsg rule create -g "$RG" --nsg-name "$run-nsg" -n ssh --priority 100 --source-address-prefixes "$myip/32" \
        --destination-port-ranges 22 --access Allow --protocol Tcp -o none
    az vm create -g "$RG" -l "$LOC" -n "$run" --size "$SIZE" --image "$IMAGE" --security-type Standard \
        --admin-username tirol --ssh-key-values "$key.pub" --tags $tags \
        --vnet-name "$run-vnet" --subnet default --nsg "$run-nsg" --public-ip-address "$run-ip" --public-ip-sku Standard \
        --os-disk-name "$run-os" --os-disk-delete-option Delete --nic-delete-option Delete --storage-sku StandardSSD_LRS \
        -o none
    ip=$(az vm show -d -g "$RG" -n "$run" --query publicIps -o tsv); t_up=$(date +%s)
    echo "VM $run up at $ip after $((t_up - t_create)) s"
    S="ssh -i $key -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=10 -o ServerAliveInterval=30 tirol@$ip"
    for i in $(seq 30); do $S true 2>/dev/null && break; sleep 5; done
    tar -C "$work" -czf - src | $S 'rm -rf src && tar -xzf -'
    $S 'cat > remote.sh' < "$here/remote.sh"
    set +e; $S "bash remote.sh src $t"; rrc=$?; set -e
    mkdir -p "$ev/azure-$t"
    $S 'tar -C az01-out -cf - .' | tar -xf - -C "$ev/azure-$t"
    mv "$ev/azure-$t/bundle" "$ev/azure-$t.bundle" 2>/dev/null || true
    echo "remote exit $rrc"
    return $rrc
}

grade() {
    prep
    ci_t=$(cat "$ev/ci.ticket"); az_t=$(cat "$ev/azure.ticket")
    b=$ev/azure-$az_t.bundle
    demo accept "$b" --ticket "$az_t" --grade pass --evaluator "$EVALUATOR" \
        --note "AZ01: Azure $SIZE $LOC, QEMU TCG; B06 check.sh passed on the VM" || { echo "Azure bundle not accepted"; exit 1; }
    if out=$(demo accept "$ev/ci-$ci_t" --ticket "$az_t" --grade pass --evaluator "$EVALUATOR" \
            --note "AZ01 negative control: CI-equivalent cast resubmitted for the Azure ticket" 2>&1); then
        echo "NEGATIVE CONTROL FAILED: replayed CI cast accepted: $out"; exit 1
    fi
    case "$out" in *stale_challenge*) echo "negative control: $out" ;; *) echo "rejected for the wrong reason: $out"; exit 1 ;; esac
    demo index
    python3 -I "$here/results.py" "$ev" "$PRICE_HOUR"
}

case "${1:-}" in
    ci) ci ;; azure) azure ;; grade) grade ;;
    all) ci; azure; grade ;;
    *) echo "usage: $0 ci|azure|grade|all" >&2; exit 2 ;;
esac
