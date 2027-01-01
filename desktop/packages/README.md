# desktop/packages (H03): application bundles and disk images

Work in progress. Read-only subset: UDIF (raw and zero chunks only, one partition, unencrypted)
holding an HFS+/HFSX volume; XML Info.plist validation; `.app` bundle lookup; arm64 slice
selection from a universal binary; the selected slice launched unchanged through the C05/C06
loader in a QEMU guest (C06 stubbed until it merges).
