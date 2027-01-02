// SPDX-License-Identifier: Apache-2.0
// Guest test double only. Single pool, one borrowed array, ASCII literals.
typedef unsigned long Word;
typedef struct { void *isa; Word flags; const char *text; Word length; } Literal;
extern long write(int, const void *, Word);
extern void exit(int) __attribute__((noreturn));
char array_class __asm__("_OBJC_CLASS_$_NSArray");
char __CFConstantStringClassReference;
static struct { Word first, count; } array;
static int active;

void *objc_autoreleasePoolPush(void) {
    active = 1;
    return &active;
}
void objc_autoreleasePoolPop(void *token) {
    if (!active || token != &active) exit(3);
    active = 0;
}

static int equal(const char *a, const char *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return *a == *b;
}

// arm64 register arguments only. Read x2/x3 only for selectors that use them.
Word objc_msgSend(Word self, const char *selector, Word arg, Word n) {
    if (!active) exit(4);
    if (self == (Word)&array_class && equal(selector, "arrayWithObjects:count:") && n == 1) {
        array.first = *(const Word *)arg;
        array.count = n;
        return (Word)&array;
    }
    if (self == (Word)&array && equal(selector, "count")) return array.count;
    if (self == (Word)&array && equal(selector, "objectAtIndex:") && arg < array.count)
        return array.first;
    if (self == array.first && equal(selector, "length")) return ((Literal *)self)->length;
    exit(5);
}

void NSLog(Literal *format, ...) {
    __builtin_va_list ap;
    __builtin_va_start(ap, format);
    Literal *value = __builtin_va_arg(ap, Literal *);
    __builtin_va_end(ap);
    if (!active || format->isa != &__CFConstantStringClassReference ||
        value->isa != format->isa) exit(6);
    char line[256] = "2027-01-01 00:00:00.000 rung7[1:2] ";
    Word pos = sizeof("2027-01-01 00:00:00.000 rung7[1:2] ") - 1;
    for (Word i = 0; i < format->length; ++i) {
        if (format->text[i] == '%' && format->text[i+1] == '@') {
            ++i;
            if (value->length >= sizeof line - pos) exit(7);
            for (Word j = 0; j < value->length; ++j) line[pos++] = value->text[j];
        } else {
            if (pos >= sizeof line - 1) exit(7);
            line[pos++] = format->text[i];
        }
    }
    line[pos++] = '\n';
    if (write(2, line, pos) != (long)pos) exit(8);
}
