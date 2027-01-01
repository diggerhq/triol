import modal, sys
src = sys.argv[1]
image = (modal.Image.from_registry("debian:trixie-slim", add_python="3.12").apt_install("build-essential","git","python3","qemu-system-arm","curl","ca-certificates")
  .run_commands("curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.90.0 --component rustfmt --target aarch64-unknown-none-softfloat")
  .env({"PATH": "/root/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"})
  .add_local_dir(src, "/src", ignore=["build", "**/__pycache__", ".git"]))
app = modal.App.lookup("tirol", create_if_missing=True)
SCRIPT = r'''
set -u
cd /src
echo "== doctor"; make doctor 2>&1
echo "== kernel"; make kernel 2>&1 | tail -3
ELF=build/kernel/aarch64-unknown-none-softfloat/debug/tirol-boot
sha256sum $ELF
echo "== host check"; qa/runner/check.sh 2>&1 | tail -14
echo "== T0 runner on starter kernel (expect boot_failure boot_timeout)"
/usr/bin/python3 -m qa.runner.t0 qemu $ELF --input-addr 0x50000000 --timeout 20 --out /tmp/qemu-starter.json; echo "exit=$?"
/usr/bin/python3 -m qa.runner.t0 replay /tmp/qemu-starter.json; echo "replay exit=$?"
/usr/bin/python3 -c "import json;r=json.load(open('/tmp/qemu-starter.json'));print('stop',r['stop'],'after_end',r['after_end'],'rc',r['process_returncode']);print(bytes.fromhex(''.join(e[2] for e in r['events'] if e[0]=='serial')).decode(errors='replace'))"
echo "== missing board (expect harness_failure profile_error)"
TIROL_MACHINE=virt-99.0 /usr/bin/python3 -m qa.runner.t0 qemu $ELF --input-addr 0x50000000 --timeout 20 --out /tmp/qemu-noboard.json; echo "exit=$?"
/usr/bin/python3 -m qa.runner.t0 replay /tmp/qemu-noboard.json
echo "== generic loader places challenge at input page"
head -c 16 /dev/urandom > /tmp/ch.bin; echo "file: $(od -An -tx1 /tmp/ch.bin | tr -s ' ')"
for dev in "-device loader,file=/tmp/ch.bin,addr=0x50000000,force-raw=on" ""; do
  echo "-- with: ${dev:-no loader (negative control)}"
  printf 'xp /16xb 0x50000000\nquit\n' | timeout 20 qemu-system-aarch64 -machine virt-8.2,gic-version=3,virtualization=off,secure=off \
    -accel tcg -cpu max -smp 1 -m 512M -display none -serial none -monitor stdio -nic none -no-reboot -S \
    -kernel $ELF $dev 2>&1 | tr -d '\r' | grep -av '^(qemu)' | head -8
done
cat /tmp/qemu-starter.json > /tmp/out.json
'''
sb = modal.Sandbox.create(image=image, app=app, timeout=1800, cpu=4)
try:
    p = sb.exec("bash", "-c", SCRIPT)
    for line in p.stdout: print(line, end="")
    print(p.stderr.read()); p.wait()
    c = sb.exec("cat", "/tmp/qemu-starter.json"); open(sys.argv[2], "w").write(c.stdout.read()); c.wait()
    print("sandbox", sb.object_id)
finally:
    sb.terminate()
