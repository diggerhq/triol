"""Mock T0 guest for host tests: reads the reserved challenge file, plays a scripted stream.

Script: JSON list of steps, each one of
  {"serial": text}  write text to stdout; {CHALLENGE} is the file's bytes as lower-case hex,
                    {CHALLENGE_UPPER} the same in upper case,
                    {SHORT} the first 15 bytes, {STALE} the fixed stale value below
  {"raw": hex}      write raw bytes to stdout
  {"stderr": text}  write text to stderr (same substitutions)
  {"flood": n}      write n bytes of 'A' to stdout
  {"floodlines": n} write n lines of firmware-like chatter to stdout
  {"sleep": s}      sleep s seconds
  {"exit": code}    exit now with this process code
Text is written in fragments of `--chunk` bytes to exercise partial reads.
"""
import json
import os
import sys
import time

STALE = "00112233445566778899aabbccddeeff"


def main():
    script, path = sys.argv[1], sys.argv[2]
    chunk = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    with open(path, "rb") as f:
        challenge = f.read()
    if len(challenge) != 16:
        os.write(2, b"mock: challenge file is not 16 bytes\n")
        return 97
    subs = {"{CHALLENGE_UPPER}": challenge.hex().upper(), "{CHALLENGE}": challenge.hex(), "{SHORT}": challenge[:15].hex(), "{STALE}": STALE}

    def text(s):
        for k, v in subs.items():
            s = s.replace(k, v)
        return s.encode("ascii")

    with open(script) as f:
        steps = json.load(f)
    for step in steps:
        (op, arg), = step.items()
        if op == "sleep":
            time.sleep(arg)
        elif op == "exit":
            return arg
        else:
            fd = 2 if op == "stderr" else 1
            data = (bytes.fromhex(arg) if op == "raw" else b"A" * arg if op == "flood"
                    else b"fw: ok\n" * arg if op == "floodlines"
                    else text(arg))
            step = chunk or len(data) or 1
            for i in range(0, len(data), step):
                os.write(fd, data[i:i + step])
    return 0


if __name__ == "__main__":
    sys.exit(main())
