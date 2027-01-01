#!/usr/bin/env bash
# AZ08: publish a Tirol VHD as an Azure Compute Gallery image version, and delete it.
#
#   azure.sh roundtrip <disk.vhd>   create everything, record facts, delete everything (AZ08 evidence)
#   azure.sh create <disk.vhd>      create and keep (for a later VM test); prints the resource group
#   azure.sh delete <rg>            delete one resource group this script made
#   azure.sh cleanup                delete every resource group tagged tirol-ticket=AZ08
#
# Every resource is created in a fresh resource group tagged `tirol` (tirol=1,
# tirol-ticket=AZ08); deleting the group deletes all of it, and `roundtrip`/`create` delete
# it on any failure. The VHD passes `vhd.py verify` before anything touches Azure.
# No VM is created. Cost: one Standard_LRS page blob and one image replica of the VHD size
# for the minutes the run takes (cents); the run prints a ledger line for .coord/ledger.md.
#
# Credentials: AZURE_DEV_CLIENT_ID, AZURE_DEV_CLIENT_SECRET, AZURE_DEV_TENANT_ID,
# AZURE_DEV_SUBSCRIPTION_ID from the environment, never printed or put on a command line
# (the secret reaches az as `@file`, a 0600 file deleted right after login). The az login
# lives in a throwaway AZURE_CONFIG_DIR. Refuses to run in CI.
# Optional: LOCATION (default eastus), EVIDENCE (dir for the facts JSON, default
# cloud/azure/image/evidence), IMAGE_VERSION (default 0.8.0).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
LOCATION=${LOCATION:-eastus}
IMAGE_VERSION=${IMAGE_VERSION:-0.8.0}
EVIDENCE=${EVIDENCE:-$here/evidence}
TAGS=(tirol=1 tirol-ticket=AZ08)
die() { echo "AZ08 azure.sh: $*" >&2; exit 2; }

[ -z "${CI:-}${GITHUB_ACTIONS:-}" ] || die "refusing to run in CI"
cmd=${1:-}; arg=${2:-}
case "$cmd" in
  roundtrip|create) [ -f "$arg" ] || die "usage: $0 $cmd <disk.vhd>"
                    python3 -I "$here/vhd.py" verify "$arg" || die "VHD refused before upload" ;;
  delete) [[ "$arg" == tirol-az08-* ]] || die "usage: $0 delete tirol-az08-<id>" ;;
  cleanup) ;;
  *) die "usage: $0 roundtrip|create <disk.vhd> | delete <rg> | cleanup" ;;
esac
for v in AZURE_DEV_CLIENT_ID AZURE_DEV_CLIENT_SECRET AZURE_DEV_TENANT_ID AZURE_DEV_SUBSCRIPTION_ID; do
  [ -n "${!v:-}" ] || die "$v is not set"
done

AZURE_CONFIG_DIR=$(mktemp -d)
export AZURE_CONFIG_DIR AZURE_CORE_COLLECT_TELEMETRY=no AZURE_CORE_OUTPUT=none
RG=""
finish() {
  local rc=$?
  if [ -n "$RG" ]; then
    echo "AZ08 deleting resource group $RG"
    az group delete --name "$RG" --yes || rc=1
    gone=$(az group exists --name "$RG" --output tsv) || gone=unknown
    echo "AZ08 resource group $RG exists after delete: $gone"
    [ "$gone" = false ] || { echo "AZ08 WARNING: $RG may still exist; run: $0 delete $RG" >&2; rc=1; }
  fi
  az logout >/dev/null 2>&1 || true
  rm -rf "$AZURE_CONFIG_DIR"
  exit $rc
}
trap finish EXIT
trap 'exit 130' INT TERM

# The secret never goes on a command line (visible in ps): az expands an `@path` argument to
# the file's contents, so it goes through a 0600 file inside the throwaway config dir.
secret_file=$AZURE_CONFIG_DIR/sp-secret
(umask 077; printf '%s' "$AZURE_DEV_CLIENT_SECRET" > "$secret_file")
az login --service-principal --username "$AZURE_DEV_CLIENT_ID" --password "@$secret_file" \
  --tenant "$AZURE_DEV_TENANT_ID" --output none
rm -f "$secret_file"
az account set --subscription "$AZURE_DEV_SUBSCRIPTION_ID"

if [ "$cmd" = delete ] || [ "$cmd" = cleanup ]; then
  if [ "$cmd" = delete ]; then groups=$arg; else
    groups=$(az group list --tag tirol-ticket=AZ08 --query '[].name' --output tsv)
  fi
  rc=0
  for g in $groups; do
    [[ "$g" == tirol-az08-* ]] || { echo "AZ08 skipping $g (not made by this script)"; continue; }
    az group delete --name "$g" --yes || rc=1
    gone=$(az group exists --name "$g" --output tsv) || gone=unknown
    echo "AZ08 $g exists after delete: $gone"
    [ "$gone" = false ] || rc=1
  done
  exit $rc
fi

vhd=$arg
id=$(python3 -c 'import secrets; print(secrets.token_hex(4))')
RG=tirol-az08-$id
SA=tirolaz08$id
GALLERY=tirol_az08_$id
DEF=tirol-az08
BLOB=tirol-az08.vhd
bytes=$(stat -c %s "$vhd")
t0=$(date +%s)

echo "AZ08 resource group $RG in $LOCATION"
az group create --name "$RG" --location "$LOCATION" --tags "${TAGS[@]}"
az storage account create --resource-group "$RG" --name "$SA" --location "$LOCATION" \
  --sku Standard_LRS --kind StorageV2 --min-tls-version TLS1_2 --allow-blob-public-access false \
  --tags "${TAGS[@]}"
AZURE_STORAGE_KEY=$(az storage account keys list --resource-group "$RG" --account-name "$SA" \
  --query '[0].value' --output tsv)
export AZURE_STORAGE_KEY AZURE_STORAGE_ACCOUNT=$SA
az storage container create --name vhds
echo "AZ08 uploading $bytes bytes as a page blob"
az storage blob upload --container-name vhds --name "$BLOB" --file "$vhd" --type page --overwrite
unset AZURE_STORAGE_KEY
sa_id=$(az storage account show --resource-group "$RG" --name "$SA" --query id --output tsv)
az sig create --resource-group "$RG" --gallery-name "$GALLERY" --location "$LOCATION" --tags "${TAGS[@]}"
# Arm64, Gen2 (UEFI), trusted launch off (SecurityType=Standard: no vTPM/secure boot).
az sig image-definition create --resource-group "$RG" --gallery-name "$GALLERY" \
  --gallery-image-definition "$DEF" --location "$LOCATION" --os-type Linux --os-state Generalized \
  --hyper-v-generation V2 --architecture Arm64 --features SecurityType=Standard \
  --publisher tirol --offer tirol --sku az08 --tags "${TAGS[@]}"
az sig image-version create --resource-group "$RG" --gallery-name "$GALLERY" \
  --gallery-image-definition "$DEF" --gallery-image-version "$IMAGE_VERSION" --location "$LOCATION" \
  --os-vhd-uri "https://$SA.blob.core.windows.net/vhds/$BLOB" --os-vhd-storage-account "$sa_id" \
  --target-regions "$LOCATION=1=standard_lrs" --replica-count 1 --tags "${TAGS[@]}"
def=$(az sig image-definition show --resource-group "$RG" --gallery-name "$GALLERY" \
  --gallery-image-definition "$DEF" --output json)
ver=$(az sig image-version show --resource-group "$RG" --gallery-name "$GALLERY" \
  --gallery-image-definition "$DEF" --gallery-image-version "$IMAGE_VERSION" --output json)
t1=$(date +%s)

mkdir -p "$EVIDENCE"
out="$EVIDENCE/azure-$(date -u +%Y%m%dT%H%M%SZ).json"
DEF_JSON=$def VER_JSON=$ver python3 -I - "$vhd" "$RG" "$LOCATION" "$bytes" "$t0" "$t1" "$out" <<'PY'
import hashlib, json, os, sys
vhd, rg, loc, size, t0, t1, out = sys.argv[1:]
d, v = json.loads(os.environ["DEF_JSON"]), json.loads(os.environ["VER_JSON"])
feat = {f["name"]: f["value"] for f in d.get("features") or []}
facts = {
    "ticket": "AZ08", "resource_group": rg, "location": loc,
    "vhd_sha256": hashlib.sha256(open(vhd, "rb").read()).hexdigest(), "vhd_bytes": int(size),
    "architecture": d.get("architecture"), "hyper_v_generation": d.get("hyperVGeneration"),
    "security_type": feat.get("SecurityType"), "os_state": d.get("osState"),
    "image_version": v.get("name"), "provisioning_state": v.get("provisioningState"),
    "seconds": int(t1) - int(t0),
}
ok = (facts["architecture"] == "Arm64" and facts["hyper_v_generation"] == "V2"
      and facts["provisioning_state"] == "Succeeded" and facts["security_type"] in (None, "Standard"))
facts["accepted"] = ok
json.dump(facts, open(out, "w"), indent=1)
print(json.dumps(facts))
# Standard_LRS page blob plus one replica, about $0.05/GB-month each; a run is minutes.
gb = int(size) / 2**30
print(f"AZ08 ledger: {rg} {loc} storage {gb:.3f} GB x2 for {int(t1) - int(t0)} s, "
      f"est ${2 * gb * 0.05 * (int(t1) - int(t0)) / (30 * 86400):.4f}")
sys.exit(0 if ok else 1)
PY
echo "AZ08 facts: $out"

if [ "$cmd" = create ]; then
  echo "AZ08 kept $RG; image $GALLERY/$DEF/$IMAGE_VERSION. Delete with: $0 delete $RG"
  RG=""
fi
