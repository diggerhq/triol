/* STUB of L02 (runtime/dyld), for R01 host tests only (original, Apache-2.0).
   Stands in for the two L02 exports port/src/dyld_glue.c calls:
   _dyld_objc_notify_register (records the callbacks; the test then plays
   dyld's part through stub_dyld_*) and _dyld_get_prog_image_header. Not a
   dyld: it maps nothing. Listed under "## Stubs" in the R01 PR. */
#include <mach-o/dyld_priv.h>

static _dyld_objc_notify_mapped s_mapped;
static _dyld_objc_notify_init s_init;
static _dyld_objc_notify_unmapped s_unmapped;
static int s_registrations;
const struct mach_header *stub_prog_header;

void _dyld_objc_notify_register(_dyld_objc_notify_mapped m, _dyld_objc_notify_init i,
                                _dyld_objc_notify_unmapped u) {
    s_mapped = m; s_init = i; s_unmapped = u; s_registrations++;
}
const struct mach_header *_dyld_get_prog_image_header(void) { return stub_prog_header; }

int stub_dyld_registrations(void) { return s_registrations; }
void stub_dyld_map(unsigned n, const char *const paths[], const struct mach_header *const mhs[]) {
    s_mapped(n, paths, mhs);
}
void stub_dyld_init(const char *path, const struct mach_header *mh) { s_init(path, mh); }
void stub_dyld_unmap(const char *path, const struct mach_header *mh) { s_unmapped(path, mh); }
