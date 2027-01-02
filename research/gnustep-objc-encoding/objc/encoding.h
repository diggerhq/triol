// SPDX-License-Identifier: Apache-2.0
#ifndef TIROL_OBJC_ENCODING_H
#define TIROL_OBJC_ENCODING_H
#include <stdbool.h>
#ifdef __cplusplus
extern "C" {
#endif

// GSObjCRuntime.h supplies NeXT masks before this header.
// Use the GNU masks consistently in both the callers and the walker.
#undef _F_CONST
#undef _F_IN
#undef _F_INOUT
#undef _F_OUT
#undef _F_BYCOPY
#undef _F_BYREF
#undef _F_ONEWAY
#undef _F_GCINVISIBLE
#define _F_CONST 1
#define _F_IN 1
#define _F_INOUT 3
#define _F_OUT 2
#define _F_BYCOPY 4
#define _F_BYREF 8
#define _F_ONEWAY 16
#define _F_GCINVISIBLE 32

int objc_sizeof_type(const char *);
int objc_alignof_type(const char *);
int objc_aligned_size(const char *);
int objc_promoted_size(const char *);
unsigned objc_get_type_qualifiers(const char *);
const char *objc_skip_type_qualifiers(const char *);
const char *objc_skip_typespec(const char *);
const char *objc_skip_offset(const char *);
const char *objc_skip_argspec(const char *);

struct objc_struct_layout {
    const char *cursor, *field;
    unsigned long long bits;
    unsigned alignment, offset;
};
void objc_layout_structure(const char *, struct objc_struct_layout *);
bool objc_layout_structure_next_member(struct objc_struct_layout *);
void objc_layout_structure_get_info(struct objc_struct_layout *, unsigned *,
                                    unsigned *, const char **);
void objc_layout_finish_structure(struct objc_struct_layout *, unsigned *, unsigned *);

#ifdef __cplusplus
}
#endif
#endif
