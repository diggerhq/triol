"""Planted bugs: each must make the host tests or the probe vector fail."""
import os, shutil, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
MUTANTS = [
    ('directory errno leaks', 'src/directory.c', '  errno = saved;\n  return found;', '  return found;'),
    ('user version ignored', 'src/directory.c', '!str_eq(f[0], "v=0") ||\n      !str_eq(f[1], "user")', '!str_eq(f[1], "user")'),
    ('u32 overflow accepted', 'src/common.c', '    if (n > 0xffffffffu)\n      return false;\n', ''),
    ('bad lines kept', 'src/common.c', '    if (bad)\n      continue;\n', ''),
    ('empty member kept', 'src/directory.c', '    if (s == mem[n - 1])\n      return false; // empty member name\n', ''),
    ('truncated line kept', 'src/common.c', 'if (!any || rd.failed)', 'if (!any)'),
    ('hosts read error kept', 'src/resolver.c', '  if (!reader_close())\n    found.count = 0;', '  reader_close();'),
    ('ipv6 not first', 'src/resolver.c', '(a.family == AF_INET6) != (pass == 0)', '(pass == 1)'),
    ('pool leak on EAI_MEMORY', 'src/resolver.c', '        freeaddrinfo(head);\n        return EAI_MEMORY;', '        return EAI_MEMORY;'),
    ('case-sensitive hosts', 'src/resolver.c', '!str_eq_nocase(t[i], name)', '!str_eq(t[i], name)'),
    ('resolver errno leaks', 'src/resolver.c', '  errno = saved;\n  return rc;', '  return rc;'),
    ('ipv4 leading zero', 'src/common.c', '      if (digits && v == 0)\n        return false;\n', ''),
    ('ipv6 two gaps', 'src/common.c', '      if (gap >= 0)\n        return false;\n      gap = (int)n;', '      gap = (int)n;'),
    ('first check not fresh', 'src/notify.c', 'tokens_[free_slot].used = tokens_[free_slot].fresh = true;', 'tokens_[free_slot].used = true;'),
    ('dead notifyd cached', 'src/notify.c', '    server = 0; // notifyd went away', '    // notifyd went away'),
    ('reply id unchecked', 'src/notify.c', 'r->head.msgh_id != MSGID + (int32_t)op + 100 ||\n      ', ''),
    ('cancel keeps token', 'src/notify.c', '    tokens_[i].used = false;\n', ''),
    ('wrong notify msgid', 'src/notify.c', '#define MSGID 0x4c1100', '#define MSGID 0x4c1200'),
]
SRC = 'src/common.c src/directory.c src/resolver.c src/notify.c src/unsupported.c'.split()

def host(root, out):
    flags = ['-std=gnu17', '-O2', '-fno-builtin', '-w']
    subprocess.run(['cc', *flags, '-Dmain=run_probe', '-c', 'probe.c', '-o', out + '/probe.o'], cwd=root, check=True)
    subprocess.run(['cc', *flags, *SRC, 'tests/test.c', 'tests/host_shim.c', 'tests/fake_notifyd.c',
                    out + '/probe.o', '-o', out + '/test'], cwd=root, check=True)
    if subprocess.run([out + '/test'], cwd=root, capture_output=True).returncode:
        return False
    probe = subprocess.run([out + '/test', 'probe'], cwd=root, capture_output=True)
    return probe.returncode == 0 and probe.stdout == open(os.path.join(root, 'expected.txt'), 'rb').read()

def main():
    tmp = tempfile.mkdtemp()
    try:
        assert host(HERE, tmp), 'unmutated tree must pass'
        survived = []
        for name, path, old, new in MUTANTS:
            root = os.path.join(tmp, 'm')
            shutil.rmtree(root, ignore_errors=True)
            shutil.copytree(HERE, root, ignore=shutil.ignore_patterns('build', '__pycache__'))
            text = open(os.path.join(root, path)).read()
            assert text.count(old) == 1, f'{name}: pattern not unique'
            open(os.path.join(root, path), 'w').write(text.replace(old, new))
            if host(root, tmp):
                survived.append(name)
            print(('SURVIVED ' if name in survived else 'caught   ') + name)
        if survived:
            sys.exit(f'{len(survived)} mutants survived')
        print(f'all {len(MUTANTS)} mutants caught')
    finally:
        shutil.rmtree(tmp)

main()
