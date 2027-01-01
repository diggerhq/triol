#!/usr/bin/env python3
"""Writes the AZ08 synthetic inputs: a placeholder stub and a placeholder kernel. Neither is
executable code; they pin the image layout (vectors/az08-v0.json) independent of any
compiler. Usage: inputs.py <outdir>"""
import hashlib, os, sys

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
stub = b"TIROL AZ08 PLACEHOLDER: not the AZ02 UEFI stub\n" * 64
k, blk = bytearray(), b"tirol-az08-kernel"
while len(k) < 300_000:
    blk = hashlib.sha256(blk).digest()
    k += blk
open(os.path.join(out, "stub.efi"), "wb").write(stub)
open(os.path.join(out, "kernel.elf"), "wb").write(bytes(k[:300_000]))
