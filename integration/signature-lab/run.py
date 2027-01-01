"""Public diagnostic builds only. Run via check.sh inside its temporary tree."""
import os
import struct
import subprocess
import sys
from pathlib import Path

root = Path.cwd()
sys.path[:0] = [str(root / 'integration' / d) for d in ('dynamic/tools', 'signatures')]
from diag import run
from fixtures import signature

images = root / 'images'
signed = (images / 'c06prog.signed').read_bytes()


def commands(data):
    pos = 32
    for _ in range(struct.unpack_from('<I', data, 16)[0]):
        cmd, size = struct.unpack_from('<II', data, pos)
        yield cmd, pos
        pos += size


def segment(data, name):
    return next(p for c, p in commands(data)
                if c == 25 and data[p+8:p+24].rstrip(b'\0') == name)


def variants():
    # Re-sign these changes. A stale hash would mask the coverage test.
    text = segment(signed, b'__TEXT')
    size = struct.unpack_from('<Q', signed, text+48)[0]
    cmd = next(p for c, p in commands(signed) if c == 29)
    limit = struct.unpack_from('<I', signed, cmd+8)[0]
    for name in ('tail', 'future'):
        data = bytearray(signed[:limit])
        if name == 'tail':
            struct.pack_into('<Q', data, text+48, size-1)
        else:
            # Keep LC_MAIN executable and give a separate range latent X.
            struct.pack_into('<II', data, segment(data, b'__PAGEZERO')+56, 5, 1)
        (images / ('c06prog.'+name)).write_bytes(data + signature(data, size))

    dep = bytearray((images / 'libc06.dylib').read_bytes())
    n, length = struct.unpack_from('<II', dep, 16)
    link = segment(dep, b'__LINKEDIT')
    position = 32 + length
    assert dep[position:position+16] == bytes(16)
    extent = struct.unpack_from('<Q', dep, link+48)[0]
    blob_len = len(signature(dep, size))
    struct.pack_into('<II', dep, 16, n+1, length+16)
    struct.pack_into('<Q', dep, link+48, extent+blob_len)
    struct.pack_into('<4I', dep, position, 29, 16, len(dep), blob_len)
    (images / 'signed-dep').write_bytes(dep + signature(dep, size))


def launch(name):
    candidate = dict(plain='signed', stage='signed', dep='signed').get(name, name)
    source = 'c06prog' if candidate == 'unsigned' else 'c06prog.'+candidate
    (images / 'candidate').write_bytes((images / source).read_bytes())
    target = 'aarch64-unknown-none-softfloat'
    os.environ.update(TIROL_C06_FIXTURES=str(images), CARGO_TARGET_DIR=str(root/'target'),
                      LAB_PLAIN=str(int(name in ('plain','unsigned'))),
                      LAB_STAGE=str(int(name=='stage')), LAB_DEP=str(int(name=='dep')))
    subprocess.run(['cargo','build','--locked','--offline','--target',target,
                    '--manifest-path','integration/dynamic/kernel/Cargo.toml',
                    '--features','diag'], check=True)
    return run(root/'target'/target/'debug/tirol-dynamic', root/(name+'.log'))


def grade(name, challenge, lines):
    refusal = {
        'tail': 'executable coverage', 'future': 'executable coverage',
        'dep': 'UnsupportedCommand { image: "/usr/lib/libc06.dylib", cmd: 29',
        'plain': 'UnsupportedCommand { image: "/bin/c06prog", cmd: 29',
        'tampered': 'signature preflight denied', 'stage': 'staged text mismatch',
        'malformed': 'signature command', 'duplicate': 'signature command',
        'outside': 'signature command',
    }
    assert lines[-2:] == ['T0 CLEAN 0 0', 'T0 END']
    start = lines.index('TIROL DIAG BASELINE frames=0 tables=0') + 1
    for n in range(1, 5):
        end = lines.index(f'SIG RECOVER {n} 0 0', start)
        events = lines[start:end]
        start = end+1
        reports = [x for x in events if x.startswith('SIG REPORT ')]
        assert len(reports) == 1
        maps = [x.split() for x in events if x.startswith('SIG MAP ')]
        rx = [x for x in events if x.startswith(('SIG MAP ', 'SIG PROTECT ')) and x.endswith(' 5')]
        assert len(rx) == events.count('SIG ALIAS OK')
        assert all(x[-1] in ('1','3','5') for x in maps)
        refused = n <= 2 and name in refusal
        records = [x for x in events if x.startswith('T0 ')]
        if refused:
            assert not rx and not any(x.startswith(('TIROL DIAG LAUNCH','TIROL DIAG SVC')) for x in events)
            assert len(records) == 2 and records[0] == f'T0 START {n}' and records[1].startswith(f'T0 FAULT {n} ')
            errors = [x for x in events if x.startswith(f'TIROL DIAG REFUSED launch={n} ')]
            assert len(errors) == 1 and refusal[name] in errors[0], errors
            if name == 'tampered':
                assert reports[0].startswith(f'SIG REPORT {n} 0 0 23000200 false Some(')
                assert 'description: "Invalid Page"' in reports[0]
            if name == 'stage':
                assert maps and f'SIG INJECT {maps[0][4]} 16383' in events
                assert reports == [f'SIG REPORT {n} 9 15872 22000201 false None']
            else:
                assert not maps
            continue
        assert records == [f'T0 START {n}', f'T0 DATA {n} 1 {challenge}', f'T0 EXIT {n} 37']
        assert any(x.startswith(f'TIROL DIAG END launch={n} ') and x.endswith('left=0 frames=0 tables=0') for x in events)
        if name == 'unsigned' and n <= 2:
            continue
        assert reports == [f'SIG REPORT {n} 9 16384 22000201 false None']
        va = '100004000' if n % 2 else '723404000'
        assert maps[0][2:4] == [str(n), va] and maps[0][-1] == '1'
        pa = int(maps[0][4],16)
        first = events.index(rx[0])
        reads = [x for x in events[:first] if x.startswith('SIG READ ')]
        assert reads == [f'SIG READ {pa+i:x}' for i in range(0,16384,512)]
        assert events[first-3:first+3] == [reads[-1], f'SIG SYNC {n} {va}', 'SIG ALIAS OK',
            f'SIG PROTECT {n} {va} 5', f'SIG INV {n} {va}', 'SIG BARRIER']


variants()
for case in ('future','tail','dep','signed','stage','tampered','malformed','duplicate','outside','plain','unsigned'):
    challenge, lines = launch(case)
    grade(case, challenge, lines)
    if case in ('signed', 'stage'):
        for marker in ('SIG RECOVER', 'SIG READ' if case == 'signed' else 'SIG INJECT',
                       'SIG ALIAS OK', 'SIG INV', 'T0 DATA'):
            broken = lines.copy()
            del broken[next(i for i,x in enumerate(lines) if x.startswith(marker))]
            try:
                grade(case, challenge, broken)
            except (AssertionError, ValueError, IndexError):
                continue
            raise RuntimeError(f'grader accepted missing {marker}')
    print('PASS', case, flush=True)
