/* L02 fixtures: an interposing dylib (__DATA,__interpose). Original code, Apache-2.0.
 * Replaces _inner_value everywhere except in this image, whose own call reaches Inner. */
#include "t.h"
int inner_value(void);
static int my_inner_value(void) { return inner_value() + 1000; }
int interposer_original(void) { return inner_value(); }
struct interpose { const void *replacement, *replacee; };
__attribute__((used, section("__DATA,__interpose"))) static const struct interpose ip[] = {
    {(const void *)my_inner_value, (const void *)inner_value}};
