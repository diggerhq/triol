"""Grade a fetch transcript against tests/vectors.json. usage: grade.py VECTORS TRANSCRIPT"""
import hashlib
import json
import sys

FILE = bytes((i * 7 + 3) % 251 for i in range(100000))  # tests/server.py /file
UPLOAD = bytes(i % 13 + 97 for i in range(5000))  # tests/fetch.c upload body
subst = {'@FILE_SHA256': hashlib.sha256(FILE).hexdigest(),
         '@UPLOAD_SHA256': hashlib.sha256(UPLOAD).hexdigest()}
vectors = json.load(open(sys.argv[1]))['vectors']
blocks, name = {}, None
for line in open(sys.argv[2]).read().splitlines():
    if not line.startswith(' '):
        name = line
        blocks.setdefault(name, [])
    else:
        blocks[name].append(line.strip())
failed = 0
for v in vectors:
    block, at, ok = blocks.get(v['scenario'], []), 0, True
    for want in v['lines']:
        for k, val in subst.items():
            want = want.replace(k, val)
        try:
            at = block.index(want, at) + 1
        except ValueError:
            ok = False
            print(f"FAIL {v['claim']}: missing '{want}'")
            break
    failed += not ok
print(f"{'PASS' if not failed else 'FAIL'} vectors {len(vectors) - failed}/{len(vectors)}")
sys.exit(1 if failed else 0)
