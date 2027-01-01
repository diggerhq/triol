/* Exercise the legacy ICU 78.3 ABI on the same host archive as the probe. */
#include <stdio.h>
#include <unicode/ubrk.h>

int main(void) {
    const UChar text[] = {'a', 'b', 'c'};
    UErrorCode status = U_ZERO_ERROR;
    UBreakIterator *source = ubrk_open(UBRK_CHARACTER, "en", text, 3, &status);
    if (U_FAILURE(status) || !source || ubrk_next(source) != 1)
        return 1;

#ifdef TEST_SHARED_CURSOR
    UBreakIterator *copy = source;
#else
    UBreakIterator *copy = ubrk_safeClone(source, NULL, NULL, &status);
#endif
    int result = 1;
    if (U_SUCCESS(status) && copy && ubrk_current(copy) == 1 && ubrk_next(copy) == 2) {
        if (ubrk_current(source) != 1) {
            puts("ubrk_safeClone: shared cursor");
            result = 2;
        } else if (ubrk_first(source) == 0 && ubrk_next(copy) == 3 &&
                   ubrk_current(source) == 0) {
            puts("ubrk_safeClone: independent cursors");
            result = 0;
        }
    }
    if (copy != source)
        ubrk_close(copy);
    ubrk_close(source);
    return result;
}
