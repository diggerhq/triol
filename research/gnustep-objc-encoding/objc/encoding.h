// SPDX-License-Identifier: Apache-2.0
#ifndef TIROL_OBJC_ENCODING_H
#define TIROL_OBJC_ENCODING_H
#ifdef __cplusplus
extern "C" {
#endif

#define _C_GCINVISIBLE '!'
enum {
    _F_CONST = 1, _F_IN = 2, _F_INOUT = 4, _F_OUT = 8,
    _F_BYCOPY = 16, _F_BYREF = 32, _F_ONEWAY = 64, _F_GCINVISIBLE = 128
};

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
int objc_layout_structure_next_member(struct objc_struct_layout *);
void objc_layout_structure_get_info(struct objc_struct_layout *, unsigned *,
                                    unsigned *, const char **);
void objc_layout_finish_structure(struct objc_struct_layout *, unsigned *, unsigned *);

#ifdef __cplusplus
}
#endif
#endif
