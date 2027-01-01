#!/usr/bin/env bash
# Test double for `az`, used only by check.sh: logs each call to $FAKEAZ_LOG and answers the
# few queries azure.sh reads. FAKEAZ_FAIL=<words> makes the first call containing them fail.
echo "$*" >> "$FAKEAZ_LOG"
if [ "${1:-}" = login ]; then  # the secret must arrive as @file holding exactly the secret
  prev=""; for a in "$@"; do
    if [ "$prev" = --password ]; then
      [[ "$a" == @* ]] && [ "$(cat "${a#@}")" = "$AZURE_DEV_CLIENT_SECRET" ] \
        && [ "$(stat -c %a "${a#@}")" = 600 ] && echo "LOGIN SECRET VIA FILE" >> "$FAKEAZ_LOG"
    fi; prev=$a; done
fi
if [ -n "${FAKEAZ_FAIL:-}" ] && [[ "$*" == *"$FAKEAZ_FAIL"* ]]; then echo "fake failure" >&2; exit 1; fi
case "$*" in
  "group exists"*) echo false ;;
  "storage account keys list"*) echo fake-storage-key ;;
  "storage account show"*) echo /subscriptions/x/resourceGroups/y/providers/Microsoft.Storage/storageAccounts/z ;;
  "sig image-definition show"*) echo '{"architecture":"Arm64","hyperVGeneration":"V2","osState":"Generalized","features":[{"name":"SecurityType","value":"Standard"}]}' ;;
  "sig image-version show"*) echo '{"name":"0.8.0","provisioningState":"Succeeded"}' ;;
  "group list"*) printf 'tirol-az08-aaaa\nsomeone-else\n' ;;
esac
exit 0
