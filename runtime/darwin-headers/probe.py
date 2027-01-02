"""Compile-only contract test. Pass a swept usr/include to test actual Libc FILE and tm."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
oracle = here.parent / 'libc-abi'
layout = json.loads((oracle / 'vectors/layout.json').read_text())
facts = json.loads((here.parents[1] / 'spec/arm64/facts.json').read_text())
a02 = {f['key']: f['value'] for f in facts['facts']}

source = '''
#include <TargetConditionals.h>
#include <Availability.h>
#include <AvailabilityMacros.h>
#include <os/availability.h>
#include <libc-features.h>
#include <sys/param.h>
#include <sys/errno.h>
#include <sys/syscall.h>
#include <sys/fcntl.h>
#include <sys/stat.h>
#include <sys/dirent.h>
#include <sys/select.h>
#include <mach/arm/syscall_sw.h>
#include <mach/message.h>
#include <mach/machine.h>
#include <_types/_locale_t.h>
#include <stdio.h>
#include <time.h>
'''


def check(expr, value, label):
    global source
    source += f'_Static_assert(({expr}) == {value}, "{label}");\n'


for key, macro in [('bsd.svc_imm', 'SWI_SYSCALL'), ('image.cpu_type', 'CPU_TYPE_ARM64')]:
    check(macro, a02[key], 'A02 ' + key)
for key in ('exit', 'write', 'getpid'):
    check('SYS_' + key, a02['bsd.nr.' + key], 'A02 SYS_' + key)
for key, value in a02.items():
    if key.startswith('errno.') and isinstance(value, int):
        check(key.split('.')[1], value, 'A02 ' + key)

# A02 records the header in wire order as prose. Reject an unreviewed schema change.
if a02['mach.msg_header'] != 'bits u32, size u32, remote u32, local u32, voucher u32, id i32 (24 bytes)':
    raise SystemExit('review A02 mach.msg_header')
check('sizeof(mach_msg_header_t)', 24, 'A02 mach.msg_header')
for i, name in enumerate(('bits', 'size', 'remote_port', 'local_port', 'voucher_port', 'id')):
    field = 'msgh_' + name
    check(f'__builtin_offsetof(mach_msg_header_t, {field})', i * 4, 'A02 offset ' + field)
    check(f'sizeof(((mach_msg_header_t *)0)->{field})', 4, 'A02 size ' + field)

for name in ('off_t', 'ino_t'):
    field = next(f for f in layout['types']['stat']['fields'] if f['c_type'] == name)
    check(f'sizeof({name})', field['size'], 'L05-2 ' + name)
for name, data in layout['types'].items():
    typ = {'FILE': 'FILE', 'FILE_ptr': 'FILE *', 'locale_t': 'locale_t',
           'fd_set': 'fd_set'}.get(name, 'struct ' + name)
    check(f'sizeof({typ})', data['size'], 'L05-2 size ' + name)
    check(f'_Alignof({typ})', data['align'], 'L05-2 align ' + name)
    for field in data['fields']:
        member = field['name']
        label = f'L05-2 {name}.{member}'
        check(f'__builtin_offsetof({typ}, {member})', field['offset'], label + ' offset')
        check(f'sizeof((({typ} *)0)->{member})', field['size'], label + ' size')
        if 'signed' in field:
            cast = f'__typeof__((({typ} *)0)->{member})'
            check(f'({cast})-1 < 0', int(field['signed']), label + ' signedness')
for key, value in layout['consts'].items():
    if key.startswith('DT_') or key == 'FD_SETSIZE':
        check(key, value, 'L05-2 ' + key)

with tempfile.TemporaryDirectory() as tmp:
    subprocess.run([sys.executable, here / 'generate.py', tmp], check=True)
    if (Path(tmp) / 'sys/syscall.h').read_bytes() != (here / 'sys/syscall.h').read_bytes():
        raise SystemExit('sys/syscall.h differs from L04')
    extra = Path(sys.argv[1]) if len(sys.argv) == 2 else oracle / 'ref-include'
    cmd = [os.environ.get('CC', 'clang'), '-target', 'arm64-apple-macos14', '-nostdlibinc',
           '-isystem', here, '-isystem', tmp, '-isystem', extra, '-Werror',
           '-fsyntax-only', '-x', 'c', '-']
    subprocess.run(cmd, text=True, input=source, check=True)
    print(f'PASS A02 and L05-2 ({source.count("_Static_assert")} asserts, {extra})')
    for path, old, new, reason in [
        ('sys/_types.h', 'long long __darwin_off_t', 'int __darwin_off_t', 'L05-2 off_t'),
        ('sys/_types.h', 'long long __darwin_ino_t', 'int __darwin_ino_t', 'L05-2 ino_t'),
        ('sys/errno.h', 'EBADF 9', 'EBADF 99', 'A02 errno.EBADF'),
    ]:
        with tempfile.TemporaryDirectory() as overlay:
            header = Path(overlay) / path
            header.parent.mkdir()
            header.write_text((here / path).read_text().replace(old, new))
            r = subprocess.run([cmd[0], '-I', overlay, *cmd[1:]], text=True,
                               input=source, capture_output=True)
            if r.returncode == 0 or reason not in r.stderr:
                raise SystemExit(f'missing rejection for {reason}: {r.stderr}')
            print('REJECT', reason)

    # Check the actual instruction stream. Darwin arm64 treats ';' as a
    # comment, so a multi-instruction macro can assemble yet lose its tail.
    obj = Path(tmp) / 'trap.o'
    asm = f'''
#include <mach/arm/syscall_sw.h>
#include <os/tsd.h>
MACH_TRAP(reply,{a02['mach.nr.mach_reply_port']},0)
_OS_PTR_MUNGE_TOKEN(x16,x16)
'''
    subprocess.run([cmd[0], '-target', 'arm64-apple-macos14', '-nostdinc',
                    '-isystem', here, '-x', 'assembler-with-cpp', '-c', '-o', obj, '-'],
                   text=True, input=asm, check=True)
    # mov x16,-26 / svc 0x80 / ret / mrs x16,TPIDRRO_EL0 / and / ldr slot 7
    if bytes.fromhex('30038092 011000d4 c0035fd6 70d03bd5 10f27d92 101e40f9') not in obj.read_bytes():
        raise SystemExit('incorrect Mach trap or TSD sequence')
    print('PASS Mach trap and TSD assembly')

    headers = ''.join(f'#include <{h.relative_to(here)}>\n' for h in sorted(here.rglob('*.h')))
    for lang in ('c', 'c++'):
        subprocess.run([cmd[0], '-target', 'arm64-apple-macos14', '-nostdinc',
                        '-isystem', here, '-Werror', '-fsyntax-only', '-x', lang, '-'],
                       input=headers, text=True, check=True)
    print('PASS isolated C and C++ header tree')

    # Check the public macro namespace as seen by a consumer, including
    # accidental aliases, reserved slots and any names lost to guards.
    defs = subprocess.check_output(
        [cmd[0], '-target', 'arm64-apple-macos14', '-nostdinc', '-isystem', here,
         '-dM', '-E', '-x', 'c', '-'],
        input='#include <sys/syscall.h>\n#include <mach/message.h>\n', text=True)
    macros = dict(line.split(None, 2)[1:] for line in defs.splitlines()
                  if line.startswith('#define ') and len(line.split(None, 2)) == 3)
    l04 = json.loads((here.parent / 'libsystem_kernel/facts/xnu-l04.json').read_text())
    numbers = {key[4:]: int(value) for key, value in macros.items()
               if key.startswith('SYS_') and key not in ('SYS_syscall', 'SYS_MAXSYSCALL')}
    for call in l04['bsd']:
        if call['impl'] != 'real':
            continue
        key = call['name'].removeprefix('sys_')
        if numbers.pop(key, None) != call['nr']:
            raise SystemExit(f'L04 mismatch for SYS_{key}')
    if numbers or macros['SYS_syscall'] != '0' or int(macros['SYS_MAXSYSCALL']) != len(l04['bsd']):
        raise SystemExit(f'wrong syscall bounds or unrecorded selectors: {numbers}')
    for name, fact in l04['consts'].items():
        if name in macros and int(macros[name].rstrip('U'), 0) != fact['value']:
            raise SystemExit(f'L04 mismatch for {name}')
    print('PASS L04 selectors and shared Mach constants')
