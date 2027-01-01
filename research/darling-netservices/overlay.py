"""Measure an isolated overlay on top of the pinned N01-3-1 build."""
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
I01 = HERE.parents[1] / 'policy/imports/imports.py'
HEADERS = json.loads((HERE / 'headers.json').read_text())
RESULT = HERE / 'results.json'
CF = 'darling-cfnetwork/src/'
NET = CF + 'NetServices/CFNetServices.c'
DEP = CF + 'NetServices/DeprecatedDNSServiceDiscovery.c'
KRB = CF + 'HTTP/SPNEGO/spnegoKrb.cpp'


def require(test, message):
    if not test:
        raise ValueError(message)


def stage(work, spec, source, expected=0):
    path = work / (spec['name'] + '.json')
    path.write_text(json.dumps(dict(spec, type='git', approved_by='N01-3-1-1 scratch only')))
    result = subprocess.run([sys.executable, '-I', I01, '--root', work, '--json',
                             'import', path, '--source', source], stdout=subprocess.PIPE)
    require(result.returncode == expected, result.stdout)
    return json.loads(result.stdout)


def deny():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        src = root / 'input'
        src.mkdir()
        (src / 'unknown.h').write_text('extern int sample(void);\n')
        result = stage(root, dict(HEADERS[0], name='negative'), src, 1)
        require(not result['ok'] and [(e['file'], e['code']) for e in result['errors']]
                == [('unknown.h', 'LICENSE_UNKNOWN')] and not (root / 'third_party').exists(),
                result)
        print('I01 refused unknown.h (LICENSE_UNKNOWN)')


def imports(work):
    reports = {}
    for spec in HEADERS:
        rev = spec['revision']
        repo = work / rev
        if not repo.exists():
            subprocess.run(['git', 'init', '-q', repo], check=True)
            subprocess.run(['git', 'fetch', '-q', '--depth=1', spec['url'], rev],
                           cwd=repo, check=True)
        src = work / 'inputs' / spec['name']
        for name, target in spec['files'].items():
            path = src / target
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(subprocess.check_output(['git', 'show', rev + ':' + name], cwd=repo))
        info = stage(work, spec, src)
        require(info['ok'] and info['licenses'] == {spec['license']: len(spec['files'])}, info)
        reports[spec['name']] = info['tree_sha256']
    return reports


def adapters(work):
    # Original C declarations for the pointer-only MIT krb5 surface used here.
    directory = work / 'adapter'
    (directory / 'Kerberos').mkdir(parents=True)
    (directory / 'krb5-types.h').write_text('#include <stdint.h>\n')
    (directory / 'Kerberos/Kerberos.h').write_text('#include <gssapi/gssapi.h>\n')
    (directory / 'Kerberos/krb5.h').write_text("""\
#pragma once
#include <stdint.h>
typedef int32_t krb5_int32;
typedef int32_t krb5_error_code;
typedef struct _krb5_context *krb5_context;
typedef struct _krb5_ccache *krb5_ccache;
typedef struct krb5_principal_data *krb5_principal;
#define KRB5_NT_UNKNOWN 0

extern "C" {
krb5_error_code krb5_init_context(krb5_context *);
krb5_error_code krb5_cc_default(krb5_context, krb5_ccache *);
krb5_error_code krb5_cc_get_principal(krb5_context, krb5_ccache, krb5_principal *);
krb5_error_code krb5_sname_to_principal(krb5_context, const char *, const char *,
                                      krb5_int32, krb5_principal *);
krb5_error_code krb5_cc_close(krb5_context, krb5_ccache);
void krb5_free_principal(krb5_context, krb5_principal);
void krb5_free_context(krb5_context);
}
""")
    return directory


def baseline(work):
    pin = work / 'research/darling-foundation-compile'
    sys.argv = [str(pin / 'build.py'), str(work)]
    state = runpy.run_path(sys.argv[0])
    for name in ['units.tsv', 'controls.tsv', 'symbols.tsv']:
        require((work / 'out' / name).read_bytes() == (pin / 'results' / name).read_bytes(), name)
    fresh, frozen = [json.loads((folder / 'summary.json').read_text())
                     for folder in (work / 'out', pin / 'results')]
    # Nix and Debian package the same LLVM version with different banners.
    for report in [fresh, frozen]:
        require('clang version 19.1.7' in report.pop('compiler'), 'clang version')
    require(fresh == frozen, 'N01-3-1 drift')
    return state


def measure(work, state):
    trees = imports(work)
    third = work / 'third_party'
    flags = state['flags']
    rows = {r['file']: r for r in state['files']}
    original = {f: r['error'] for f, r in rows.items() if not r['ok']}
    old = state['new']

    def compile_unit(file, extra):
        job = state['jobs'][file]
        cmd = job['cmd']
        return state['compile_one'](dict(job, cmd=cmd[:-4] + extra + cmd[-4:]))

    legacy = ['-I', third / 'discovery']
    modern = ['-I', third / 'mdns']
    controls = {}
    for file in (NET, DEP):
        api = flags['dns-api'] if file == NET else []
        error = compile_unit(file, modern + api)['error']
        require(error == original[file], error)
        controls[file] = {'without_legacy': error, 'without_dns_sd': compile_unit(
            file, legacy + api)['error'] or 'object'}
    profiles = {
        NET: legacy + modern + flags['dns-api'],
        DEP: legacy + modern,
        KRB: ['-I', adapters(work), '-I', third / 'heimdal', '-DDYNAMICALLY_LOAD_KERBEROS=0']
             + flags['cdsa'] + flags['asn'],
    }
    for file, args in profiles.items():
        result = compile_unit(file, args)
        require(file in original and result['ok'], result)
        rows[file].update(result)
    (work / 'build.json').write_text(json.dumps(state['build']))
    state['extract'](work)
    surface = state['surface']
    subprocess.run([sys.executable, '-I', surface / 'tools/closure.py', work,
                    surface.parent / 'v2-demand/matrix.tsv'], check=True)
    new = state['names'](work, 'closure.tsv', 'category', 'unresolved')
    return dict(v=0, trees=trees, controls=controls, total=len(rows),
                compiled=sum(r['ok'] for r in rows.values()),
                recovered={f: rows[f]['syms'] for f in profiles},
                failures={f: r['error'] for f, r in rows.items() if not r['ok']},
                before=len(old), unresolved=len(new), added=sorted(new-old),
                resolved=sorted(old-new), inputs=json.loads((work / 'closure.json').read_text())['inputs'])


def verify(report):
    require(report['v'] == 0 and report['total'] == 517 and report['compiled'] == 513
            and len(report['failures']) == 4, 'object count')
    expected = {NET: '_CFNetServiceCreate', DEP: '_DNSServiceResolverResolve_Deprecated',
                KRB: '_GetSvcTicketForHost'}
    for file, symbol in expected.items():
        require(symbol in report['recovered'][file], file)
    for file in (NET, DEP):
        control = report['controls'][file]
        require(control['without_legacy'] == "error: 'DNSServiceDiscovery.h' file not found"
                and control['without_dns_sd'] == ("error: 'dns_sd.h' file not found"
                                                  if file == NET else 'object'), file)
    added, resolved = set(report['added']), set(report['resolved'])
    require(not added & resolved and report['before'] == 624
            and report['unresolved'] == 624 + len(added) - len(resolved) == 650, 'closure')
    require(set(report['trees']) == {s['name'] for s in HEADERS}, 'imports')


def main():
    deny()
    recorded = json.loads(RESULT.read_text())
    verify(recorded)
    if len(sys.argv) == 2:
        work = Path(sys.argv[1])
        measured = measure(work, baseline(work))
        (work / 'results.json').write_text(json.dumps(measured, indent=2, sort_keys=True) + '\n')
        require(measured == recorded, 'overlay drift')
    print('513/517 objects, 650 unresolved. DNS controls verified.')


if __name__ == '__main__':
    main()
