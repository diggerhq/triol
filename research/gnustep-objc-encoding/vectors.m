// SPDX-License-Identifier: Apache-2.0
// Only LLVM constants leave the cross compiler. No SDK or runtime needed.
#define SAMPLE(name, ...) \
    const char enc_##name[] = @encode(__VA_ARGS__); \
    unsigned layout_##name[] = {sizeof(__VA_ARGS__), _Alignof(__VA_ARGS__)}

struct Pad { char a; int b; char c; };
struct Pair { short x, y; };
union Number { short i; double d; };
struct Bits { unsigned a:3, b:10; char c; };
struct Spill { unsigned a:29, b:9; };
struct Mixed { char c; unsigned a:3, b:10; char d; };
struct Gap { unsigned a:4; unsigned :0; unsigned b:1; };
struct Nested { char tag; struct Pad p[2]; union Number u; struct Bits b; };
struct Link { int n; struct Link *next; };
union Record { struct Pad p; long q; char buf[17]; };
SAMPLE(padded, struct Pad);
SAMPLE(pair, struct Pair);
SAMPLE(number, union Number);
SAMPLE(bits, struct Bits);
SAMPLE(spill, struct Spill);
SAMPLE(mixed, struct Mixed);
SAMPLE(gap, struct Gap);
SAMPLE(nested, struct Nested);
SAMPLE(link, struct Link);
SAMPLE(record, union Record);
SAMPLE(boolean, _Bool);
SAMPLE(character, char);
SAMPLE(signed_char, signed char);
SAMPLE(byte, unsigned char);
SAMPLE(small, short);
SAMPLE(usmall, unsigned short);
SAMPLE(integer, int);
SAMPLE(uint, unsigned);
SAMPLE(word, long);
SAMPLE(uword, unsigned long);
SAMPLE(big, long long);
SAMPLE(ubig, unsigned long long);
SAMPLE(huge, __int128);
SAMPLE(uhuge, unsigned __int128);
SAMPLE(single, float);
SAMPLE(real, double);
SAMPLE(extended, long double);
SAMPLE(complex_f, _Complex float);
SAMPLE(complex_d, _Complex double);
SAMPLE(object, id);
SAMPLE(cls, Class);
SAMPLE(selector, SEL);
SAMPLE(block, void (^)(int));
SAMPLE(string, const char *);
SAMPLE(pointer, void *);
SAMPLE(indirect, const int **);
SAMPLE(function, int (*)(double));
SAMPLE(opaque, struct Opaque *);
SAMPLE(matrix, double[2][3]);
SAMPLE(bytes, unsigned char[15]);
SAMPLE(pairs, struct Pair[5]);
SAMPLE(records, union Record[3]);
SAMPLE(pointers, int *[3]);
SAMPLE(array_pointer, int (*)[2]);
SAMPLE(nested_array, struct Nested[2]);
SAMPLE(bit_array, struct Spill[3]);

// Same spelling, different layouts. Never use the first as a size oracle
// for the second. These are a separate ambiguity check.
const char narrow[] = @encode(struct { unsigned char a:3; });
const char normal[] = @encode(struct { unsigned int a:3; });
unsigned widths[] = {sizeof(struct { unsigned char a:3; }),
                     sizeof(struct { unsigned int a:3; })};
