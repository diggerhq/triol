// Host adapter for the pinned NSMethodSignature arm64 placement routines.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef size_t NSUInteger;
typedef int BOOL;
enum { NO, YES, _C_FLT='f', _C_DBL='d', _C_LNG_DBL='D',
       _C_STRUCT_B='{', _C_STRUCT_E='}', _C_UNION_B='(', _C_UNION_E=')',
       _C_ARY_B='[', _C_ARY_E=']' };
#define MAX(a,b) ((a) > (b) ? (a) : (b))
// All fixture types are unqualified and have no comments.
static const char *stripQualifiersAndComments(const char *p) { return p; }
#include "placement.h"

struct arg {
    const char *type;
    size_t size, alignment, expected;
};
#define RECEIVER {"@",8,8,0}, {":",8,8,8}
#define INT(o) {"i",4,4,o}
#define DOUBLE(o) {"d",8,8,o}
#define PAIR(o) {"{Pair=dd}",16,8,o}

static const struct {
    const char *name;
    size_t length;
    struct arg args[16];
} vectors[] = {
    {"integer",128,{RECEIVER,INT(16)}},
    {"double",128,{RECEIVER,DOUBLE(64),INT(16)}},
    {"Pair-HFA",128,{RECEIVER,PAIR(64),DOUBLE(80),INT(16)}},
    {"mixed",128,{RECEIVER,{"{Mix=di}",16,8,16},INT(32),DOUBLE(64)}},
    {"packed-stack",136,{RECEIVER,INT(16),INT(24),INT(32),INT(40),
                         INT(48),INT(56),INT(128),INT(132)}},
    {"whole-HFA-spill",152,{RECEIVER,DOUBLE(64),DOUBLE(72),DOUBLE(80),
                           DOUBLE(88),DOUBLE(96),DOUBLE(104),DOUBLE(112),
                           PAIR(128),DOUBLE(144)}}
};

int main(void) {
    for (size_t i = 0; i < sizeof vectors / sizeof *vectors; i++) {
        unsigned char frame[160] = {0};
        unsigned short gp = 0, fp = 0;
        size_t length = 128;
        for (size_t j = 0; vectors[i].args[j].type; j++) {
            const struct arg *a = &vectors[i].args[j];
            size_t off = __NSARM64PlaceArgument(a->type, a->size, a->alignment,
                                                &gp, &fp, &length);
            if (off != a->expected || off > sizeof frame || a->size > sizeof frame - off) {
                fprintf(stderr,"%s arg %zu (%s) expected %zu got %zu\n",
                        vectors[i].name,j,a->type,a->expected,off);
                return 1;
            }
            memset(frame + off, j+1, a->size);
        }
        if (ALIGN_TO(length,8) != vectors[i].length) return 2;
        for (size_t j = 0; vectors[i].args[j].type; j++) {
            const struct arg *a = &vectors[i].args[j];
            for (size_t k = 0; k < a->size; k++)
                if (frame[a->expected+k] != j+1) return 3;
        }
        printf("PASS %s (%zu bytes)\n", vectors[i].name, vectors[i].length);
    }
}
