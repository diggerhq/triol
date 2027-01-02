"""Generate adapters in scratch. The archived L05-6 scripts stay untouched."""
import json
from pathlib import Path

guest = Path("runtime/libc-guest")
native = Path("fixtures/native")


def replace(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"expected one occurrence of {old!r}")
    return text.replace(old, new)


def inputs(cases, omit=False):
    # The challenge prefix selects both argv (L05-6) and these inputs.
    stdin, files = [], []
    for i, case in enumerate(cases):
        if case["env"]:
            raise ValueError("L05-6 provides an empty environment")
        if case["stdin_hex"]:
            stdin.append(f'{i} => &{list(bytes.fromhex(case["stdin_hex"]))},')
        if not omit:
            for fixture in case["fixtures"]:
                path = list(fixture["path"].encode())
                data = list(bytes.fromhex(fixture["hex"]))
                files.append(f'if which == {i} {{ seed.seed(&{path}, &{data})'
                             '.unwrap_or_else(|_| fail("VFS_SEED")); }')
    setup = """
        let which = usize::from_str_radix(&self.arg[..4], 16).unwrap();
        let input: &'static [u8] = match which {
            %s
            _ => &[],
        };
""" % "\n".join(stdin)
    if not files:
        return setup
    return setup + """
        {
            // SAFETY: one CPU, before RUNNING borrows VFS. Drop seed before with_stdin.
            let mut seed = unsafe { tirol_file_io::Files::new(&mut *addr_of_mut!(VFS)) };
            %s
        }
""" % "\n".join(files)


def prepare():
    cases = json.loads((native/"cases.json").read_text())["cases"]
    for case in cases:
        ref = json.loads((native/"expected"/(case["id"]+".json")).read_text())
        expected = {k: case[k] for k in ("argv", "env", "stdin_hex", "fixtures", "timeout_s")}
        if (ref["case_id"] != case["id"] or ref["input"] != dict(expected, cwd="$CASE_DIR")
                or ref["outcome"]["timed_out"] or ref["outcome"]["file_effects"]):
            raise ValueError(case["id"])

    images = (guest/"images.py").read_text()
    images = replace(images, '[compile_one(here/"platform.c", "platform")]',
                     '''[compile_one(p, "platform-"+p.name, "-ffixed-x18", "-O2",
                         "-Dmemmem=platform_private_memmem", "-Dbcopy=platform_private_bcopy")
        for p in sorted(Path("runtime/libplatform/src").glob("*.[cS]"))]''')
    # L06 predates the platform split. Keep its local definitions private
    # so the public entry points resolve to L06-1 in the static link.
    overlap = ("memset", "os_unfair_lock_lock", "os_unfair_lock_unlock", "os_unfair_lock_trylock")
    flags = [f"-D{sym}=l06_private_{sym}" for sym in overlap]
    images = replace(images, '"-Iruntime/libpthread/include"',
                     f'"-Iruntime/libpthread/include", *{flags!r}')
    images = replace(images, 'required = {"__libc_initializer",',
                     'required = {"__os_alloc_once_table", "__libc_initializer",')
    Path("build_images.py").write_text(images)

    launch = (guest/"launch.py").read_text()
    hook = f'''
if image.name in ("probe", "raw"):
    splice('        #[cfg(feature = "stdin-fixture")]', '        // SAFETY: single vCPU;',
           {inputs(cases, True)!r} if os.getenv("OMIT_FILE") else {inputs(cases)!r})
'''
    Path("launch_case.py").write_text(replace(launch, "src.write_text(s)", hook+"src.write_text(s)"))


if __name__ == "__main__":
    prepare()
