// SPDX-License-Identifier: Apache-2.0
#include "objc/encoding.h"
#include <assert.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>

static void sample(const char *name, const char *s, int size, int align)
{
    int got = objc_sizeof_type(s), a = objc_alignof_type(s);
    if (got != size || a != align || objc_skip_typespec(s) != s + strlen(s) - 3 ||
        objc_skip_argspec(s) != s + strlen(s) - 1) {
        fprintf(stderr, "%s %s expected %d/%d got %d/%d or wrong skip\n",
                name, s, size, align, got, a);
        exit(1);
    }
}

int main(void)
{
#include "samples.inc"
    assert(objc_get_type_qualifiers("rNoORV!i") == 63);
    assert(objc_get_type_qualifiers("Vv") == 16);
    assert(!strcmp(objc_skip_argspec("r@\"Thing\"-12i"), "i"));
    assert(!strcmp(objc_skip_argspec("^i+4d"), "d"));
    assert(objc_promoted_size("i") == 8 && objc_aligned_size("i") == 4);
    struct objc_struct_layout l;
    objc_layout_structure("{Foo=\"a\"c\"b\"i\"c\"c}", &l);
    unsigned offset, align, size;
    const char *type;
    assert(objc_layout_structure_next_member(&l));
    assert(objc_layout_structure_next_member(&l));
    objc_layout_structure_get_info(&l, &offset, &align, &type);
    assert(offset == 4 && align == 4 && *type == 'i');
    objc_layout_finish_structure(&l, &size, &align);
    assert(size == 12 && align == 4);
    const char *bad[] = {0, "", "^", "{X=i", "[5c", "b33", "[2147483648i]",
                         "[1000000000q]", "{X=[2147483647c]c}", "@\"bad",
                         "^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^i"};
    for (unsigned i = 0; i < sizeof bad / sizeof *bad; ++i) {
        assert(!objc_skip_typespec(bad[i]));
        assert(objc_sizeof_type(bad[i]) == -1);
    }
}
