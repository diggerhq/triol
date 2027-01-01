"""Replay N01, then retry only its failures and measure with N01-3."""
import concurrent.futures
import csv
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from profile import HERE, classify, options, profile

work = Path(sys.argv[1])
src = work / 'src'
n01 = work / 'research/foundation-choice'
surface = work / 'research/objc-link-surface'
base = surface / 'results'
out = work / 'out'
out.mkdir()
jobs = {}
threads = int(os.environ.get('JOBS', '6'))
os.environ.update(CC='clang', NM='llvm-nm',
                  N01_ONLY=r'^(darling-foundation|darling-corefoundation|darling-cfnetwork|darling-cocotron/CoreAutoLayout)/')
spec = importlib.util.spec_from_file_location('n01', n01 / 'tools/compile.py')
compiler = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compiler)
compile_one = compiler.run


def baseline(job):
    jobs[job['rel']] = job
    return compile_one(job)


def extract(folder):
    subprocess.run([sys.executable, '-I', surface / 'tools/extract.py',
                    work / 'build.json', work / 'work', folder / 'symbols.tsv',
                    folder / 'failures.tsv'], check=True)


# Capture exact argv while running the unmodified predecessor.
compiler.run = baseline
sys.argv = list(map(str, [spec.origin, n01 / 'candidates.json', src, src / 'darling',
                          work / 'work', work / 'build.json', threads]))
compiler.main()
build = json.loads((work / 'build.json').read_text())
files = build['files']['darling-foundation']
extract(work)
for name in ['failures.tsv', 'symbols.tsv']:
    if (work / name).read_bytes() != (base / name).read_bytes():
        sys.exit('baseline drift: ' + name)
flags = options(work)


def retry(row):
    file = row['file']
    changes = profile(file).split()
    if changes == ['blocked']:
        return []
    job = jobs[file]
    controls = []

    def run(names, profile_flags=flags):
        args = [arg for name in names for arg in profile_flags[name]]
        cmd = job['cmd']
        return compile_one(dict(job, cmd=cmd[:-4] + args + cmd[-4:]))

    if changes[0].endswith('.patch'):
        subprocess.run(['git', 'apply', '--unidiff-zero', HERE / 'patches' / changes[0]],
                       cwd=src, check=True)
        result = run([])
    else:
        # The baseline already removes the sole option on single-option units.
        for name in changes:
            negative = row if len(changes) == 1 else run([x for x in changes if x != name])
            if negative['ok']:
                raise ValueError(f'{file}: unnecessary {name}')
            controls.append((file, name, negative['error']))
        for name, header in [('compare', 'compare.h'), ('checked-add', 'checkint.h')]:
            if name not in changes:
                continue
            lines = (HERE / 'shims' / header).read_text().splitlines(True)
            for i in range(len(lines)):
                folder = work / f'{name}-{i+1}'
                folder.mkdir()
                copy = folder / header
                copy.write_text(''.join(lines[:i] + lines[i+1:]))
                mutant = ['-include', copy] if name == 'compare' else ['-I', folder]
                negative = run(changes, {**flags, name: mutant})
                if negative['ok']:
                    raise ValueError(f'{header}: redundant line {i+1}')
                controls.append((file, f'{header}:{i+1}', negative['error']))
        result = run(changes)
    if not result['ok']:
        raise ValueError(f"{file}: {result['error']}")
    row.update(result)
    return controls


def table(name, headers, data):
    with (out / name).open('w') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(headers.split())
        writer.writerows(sorted(data))


failed = [row for row in files if not row['ok']]
original = {row['file']: row['error'] for row in failed}
with concurrent.futures.ThreadPoolExecutor(threads) as pool:
    controls = [item for group in pool.map(retry, failed) for item in group]
table('controls.tsv', 'file removed error', controls)
table('units.tsv', 'file error class profile outcome',
      [(f, original[f], classify(f, original[f]), profile(f), 'object' if r['ok'] else 'failed')
       for r in failed for f in [r['file']]])
(work / 'build.json').write_text(json.dumps(build))
extract(work)
for name in ['libobjc.tbd', 'objc-surface.tsv']:
    shutil.copyfile(base / name, work / name)
subprocess.run([sys.executable, '-I', surface / 'tools/closure.py', work,
                surface.parent / 'v2-demand/matrix.tsv'], check=True)


def names(folder, table, field, category):
    with (folder / table).open() as stream:
        return {r['symbol'] for r in csv.DictReader(stream, delimiter='\t') if r[field] == category}


old = names(base, 'closure.tsv', 'category', 'unresolved')
new = names(work, 'closure.tsv', 'category', 'unresolved')
added = names(work, 'symbols.tsv', 'state', 'D') - names(base, 'symbols.tsv', 'state', 'D')
table('symbols.tsv', 'change symbol', [(kind, s) for kind, symbols in
      [('defined', added), ('resolved', old - new), ('unresolved', new - old)] for s in symbols])
summary = dict(v=0, compiler=build['clang'], compiled=sum(r['ok'] for r in files),
               total=len(files), defined=len(added), before=len(old), unresolved=len(new),
               closure=json.loads((work / 'closure.json').read_text()))
(out / 'summary.json').write_text(json.dumps(summary, indent=2, sort_keys=True) + '\n')
print(summary['compiled'], 'objects,', len(added), 'new definitions,', len(new), 'unresolved')
