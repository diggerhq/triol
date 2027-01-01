"""Read the EL0 call arguments immediately before dyld branches to main."""

from pathlib import Path


def replace(text, old, new):
    if text.count(old) != 1:
        raise ValueError("pinned source changed")
    return text.replace(old, new)


def instrument(source):
    assembly = Path("runtime/start/guest/start.S")
    branch = "        blr     x4"
    assembly.write_text(
        replace(assembly.read_text(), branch, "        svc     #0xc07\n" + branch)
    )
    source = replace(
        source,
        "        let frame = l.entry.frame();",
        """
        for m in &l.interp_mapped {
            diag!("TIROL DIAG SEG launch={n} path={} va={:#x} len={:#x} perm={}",l.interp_path,m.va,m.len,m.perm);
        }
        diag!("TIROL DIAG EXPECT launch={n} target={} store={}", l.program.entry_pc, req.store_va);
        let frame = l.entry.frame();""",
    )
    source = replace(
        source,
        '        #[cfg(feature = "stdin-fixture")]\n        {\n            let bytes = running()',
        "        {\n            let bytes = running()",
    )
    return replace(
        source,
        "    let mut console = Console;",
        """
    if imm == 0xc07 {
        let read = |va:u64, buf:&mut [u8]| {
            space.copy_in(&Phys(machine),va,buf).unwrap_or_else(|_|fail("ARG_READ"))
        };
        let ptr = |va:u64| {
            let mut word = [0;8];
            read(va,&mut word);
            u64::from_le_bytes(word)
        };
        let n = r.launch;
        let argc = frame.x[0];
        let mut next = [0;4];
        read(site,&mut next);
        if u32::from_le_bytes(next) != 0xd63f0080 || argc > 64 { fail("MAIN_SITE"); }
        diag!("TIROL DIAG MAIN launch={n} target={} argc={argc} site={site}",frame.x[4]);
        for (reg,count) in [(1usize,argc),(2,0),(3,2)] {
            let vector = frame.x[reg];
            if vector==0 || ptr(vector+8*count)!=0 { fail("ARG_END"); }
            for i in 0..count {
                let address = ptr(vector+8*i);
                let mut data=alloc::vec::Vec::new();
                loop {
                    let mut byte=[0];
                    read(address+data.len() as u64,&mut byte);
                    if byte[0]==0 {break;}
                    if data.len()>=8192 {fail("ARG_SIZE");}
                    data.push(byte[0]);
                }
                diag!("TIROL DIAG ARG launch={n} reg={reg} index={i} bytes=x{}",hex(&data));
            }
        }
        return Outcome::Resume;
    }
    let mut console = Console;""",
    )
