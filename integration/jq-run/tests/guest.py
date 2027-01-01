"""Stage a single-launch diagnostic variant of C06 in scratch space."""
import json
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[3]
TARGET = 'aarch64-unknown-none-softfloat'


def stage(work, cases):
    for name in ('runtime', 'kernel'):
        (work / name).symlink_to(ROOT / name)
    kernel = work / 'integration/dynamic/kernel'
    shutil.copytree(ROOT / 'integration/dynamic/kernel', kernel,
                    ignore=shutil.ignore_patterns('target', 'build'))
    src = kernel / 'src/guest.rs'
    code = src.read_text()

    def replace(start, value, end=None):
        nonlocal code
        if code.count(start) != 1:
            raise ValueError(f'C06 anchor changed: {start}')
        i = code.index(start)
        j = code.index(end, i) if end else i + len(start)
        code = code[:i] + value + code[j:]

    # D01 has ASCII argv, empty environments and at most one relative file.
    rows = []
    for case in cases:
        args = json.dumps(case['argv'], ensure_ascii=False)
        if not args.isascii() or case['env'] or len(case['fixtures']) > 1:
            raise ValueError(case['id'])
        data = list(bytes.fromhex(case['stdin_hex']))
        fixture = 'None'
        for f in case['fixtures']:
            fixture = f'Some((b"{f["path"]}", &{list(bytes.fromhex(f["hex"]))}))'
        rows.append(f'(&{args}, &{data}, {fixture})')
    code += """
type Case = (&'static [&'static str], &'static [u8], Option<(&'static [u8], &'static [u8])>);
static CASES: &[Case] = &[
""" + ',\n'.join(rows) + '\n];\n'
    replace('arg: String,', 'case: Case,')
    replace('arg: hex(&challenge),', 'case: CASES[challenge[0] as usize],')
    replace('"/bin/c06prog"', '"/bin/target"')
    replace('    let c06 = if', '', '    let mut add =')
    replace('    add(LIBSYSTEM_PATH,', '''    if matches!(lib, Lib::Good) {
        add(LIBSYSTEM_PATH, Kind::Dylib, LIBSYSTEM);
    }
''', '    add(DYLD_PATH,')
    replace('    let slides = [(MAIN,', '''    let slides = [(MAIN, s[0]), (LIBSYSTEM_PATH, s[1])];
        let args = self.case.0;
        ''', 'let req = LaunchRequest')
    replace('args: &args,', 'args,')
    replace('let input = include_bytes!', 'let input = self.case.1', ';')
    replace('    #[cfg(feature = "file-fixture")]', '''
    if let Some((name, data)) = k.case.2 {
        // SAFETY: same single-threaded pre-launch borrow as C06.
        let mut seed = unsafe { tirol_file_io::Files::new(&mut *addr_of_mut!(VFS)) };
        seed.seed(name, data).unwrap_or_else(|_| fail("VFS_SEED"));
    }
''', '    let baseline =')
    replace('    let second = if', '''
    let supplied = challenge[1] == 0;
    diag!("TIROL DIAG INPUT index={} provider={}", challenge[0], supplied);
    let lib = if supplied { Lib::Good } else { Lib::Missing };
    let p = k.prepare(1, 41, Source::Ordinary(lib), &SET_B, false);
    let descriptors = k.run(1, p, &mut None);
''', '    let frames = k.live()')
    src.write_text(code)
    build = kernel / 'build.rs'
    build.write_text(build.read_text().replace('"c06prog"', '"target.bin"'))
    images = work / 'images'
    shutil.copyfile(work / 'jq-macos-arm64', images / 'target.bin')
    cargo = ['rustup', 'run', '1.90.0', 'cargo'] if shutil.which('rustup') else ['cargo']
    subprocess.run(cargo + ['build', '--locked', '--offline', '--target', TARGET,
                    '--features', 'diag,stdin-fixture', '--target-dir', work / 'build'],
                   cwd=kernel, check=True,
                   env=dict(os.environ, TIROL_C06_FIXTURES=str(images)))
    return work / 'build' / TARGET / 'debug/tirol-dynamic'
