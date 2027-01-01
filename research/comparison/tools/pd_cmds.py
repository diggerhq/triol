#!/usr/bin/env python3
"""Generate the serialdrive command script for the D01 corpus on a PureDarwin guest shell.

  python3 pd_cmds.py CASES.json JQ_SIZE > cmds.json

Order: probe the userland tools, find the raw disk carrying jq (Mach-O magic), copy exactly JQ_SIZE
bytes to /tmp/d02/jq, hash it, run `jq --version`, then each case with its exact argv, stdin and
fixtures in a fresh directory, printing exit status and hex dumps of stdout and stderr.
"""
import json, sys


def q(s):
    return "'" + s.replace("'", "'\"'\"'") + "'"


def octal(bs):
    return "".join(f"\\{b:03o}" for b in bs)


def main(cases_path, size):
    doc = json.load(open(cases_path))
    size = int(size)
    blocks = (size + 511) // 512
    cmds = [
        {"id": "probe", "timeout_s": 60, "sh": "uname -a; for t in od hexdump xxd dd head shasum md5 openssl env printf; do command -v $t || echo missing:$t; done; ls /dev/ | grep -i disk; ls -l /usr/lib/libSystem* /usr/lib/dyld 2>&1"},
        {"id": "fetch", "timeout_s": 600, "sh": ("mkdir -p /tmp/d02; for d in /dev/rdisk*; do m=$(dd if=$d bs=512 count=1 2>/dev/null | od -An -tx1 -N4 | tr -d ' \\n'); "
                                                f"echo $d $m; if [ \"$m\" = cffaedfe ]; then dd if=$d of=/tmp/d02/jq.blk bs=512 count={blocks} 2>/dev/null; "
                                                f"head -c {size} /tmp/d02/jq.blk > /tmp/d02/jq; chmod 755 /tmp/d02/jq; echo FOUND $d; break; fi; done; ls -l /tmp/d02/jq")},
        {"id": "hash", "timeout_s": 300, "sh": "shasum -a 256 /tmp/d02/jq 2>&1 || openssl dgst -sha256 /tmp/d02/jq 2>&1 || md5 /tmp/d02/jq 2>&1"},
        {"id": "version", "timeout_s": 300, "sh": "/tmp/d02/jq --version"},
    ]
    for c in doc["cases"]:
        d = f"/tmp/d02/c-{c['id']}"
        parts = [f"rm -rf {d}; mkdir -p {d}; cd {d}"]
        for f in c["fixtures"]:
            parts.append(f"printf '{octal(bytes.fromhex(f['hex']))}' > {q(f['path'])}")
        parts.append(f"printf '{octal(bytes.fromhex(c['stdin_hex']))}' > ../in-{c['id']}")
        argv = " ".join(q(x) for x in c["argv"][1:])
        parts.append(f"env -i /tmp/d02/jq {argv} < ../in-{c['id']} > ../out-{c['id']} 2> ../err-{c['id']}; echo RC=$?")
        parts.append(f"echo STDOUT; od -An -tx1 -v ../out-{c['id']}; echo STDERR; od -An -tx1 -v ../err-{c['id']}; cd /")
        cmds.append({"id": f"case-{c['id']}", "timeout_s": 300, "sh": "; ".join(parts)})
    json.dump(cmds, sys.stdout, indent=1)


if __name__ == "__main__":
    main(*sys.argv[1:])
