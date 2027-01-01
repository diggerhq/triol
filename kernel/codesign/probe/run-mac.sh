#!/bin/sh
# K08 Mac capture (run on a Mac; needs clang from the Command Line Tools). Prints short
# observed facts only (decisions.md, A11): csops JSON per signing style, the exit status
# of a binary with one flipped code byte, and the crash report's termination line.
set -eu
cd "$(dirname "$0")"
out="$(mktemp -d)"
cat > "$out/ent.plist" <<'PL'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>get-task-allow</key><true/><key>org.tirol.name</key><string>k08</string></dict></plist>
PL
clang -O1 -o "$out/linker" csprobe.c
cp "$out/linker" "$out/adhoc"; codesign -f -s - "$out/adhoc"
cp "$out/linker" "$out/adhoc-ent"; codesign -f -s - --entitlements "$out/ent.plist" "$out/adhoc-ent"
cp "$out/linker" "$out/adhoc-runtime"; codesign -f -s - -o runtime "$out/adhoc-runtime"
sw_vers | tr '\n' ' '; echo; clang --version | head -1
for b in linker adhoc adhoc-ent adhoc-runtime ${DEVID:+devid}; do
  [ "$b" = devid ] && cp "$DEVID" "$out/devid"
  # A binary the Mac kills at launch (ad hoc with entitlements on macOS 27.2.1) must not
  # stop the run: print its exit status instead.
  printf '%s ' "$b"; "$out/$b" || echo "exit=$?"
done
# Negative control: flip one byte inside __text (offset of _main + 4) of the linker-signed copy.
off=$(python3 -c "import subprocess,re;t=subprocess.check_output(['otool','-l','$out/linker']).decode();m=re.search(r'sectname __text\s+segname __TEXT\s+addr \S+\s+size \S+\s+offset (\d+)',t);print(int(m.group(1))+4)")
cp "$out/linker" "$out/flip"
python3 -c "import sys;f=open(sys.argv[1],'r+b');f.seek(int(sys.argv[2]));b=f.read(1);f.seek(int(sys.argv[2]));f.write(bytes([b[0]^1]))" "$out/flip" "$off"
set +e; "$out/flip" >/dev/null 2>&1; echo "flip exit=$?"; set -e
sleep 3
ips=$(ls -t "$HOME/Library/Logs/DiagnosticReports/"flip*.ips 2>/dev/null | head -1 || true)
[ -n "$ips" ] && grep -o '"namespace" *: *"[A-Z_]*"\|"code" *: *[0-9]*\|"indicator" *: *"[^"]*"\|"signal" *: *"[A-Z]*"' "$ips" | head -6
rm -rf "$out"
