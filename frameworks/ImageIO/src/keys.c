/* Tirol ImageIO (Q04): option and property key strings. Original.
 * ImageIO.h declares them `extern const CFStringRef`; this file defines them without
 * const (TIROL_IIO_DEFINING_KEYS hides the declarations here) so a constructor can
 * intern them with CFSTR, which is a function call in the host stub CoreFoundation. */
#define TIROL_IIO_DEFINING_KEYS 1
#include <ImageIO/ImageIO.h>

#define DEFINE_KEY(name, str) CFStringRef name;
TIROL_IIO_KEYS(DEFINE_KEY)
#undef DEFINE_KEY

__attribute__((constructor(300))) static void iio_keys_init(void) {
#define INIT_KEY(name, str) name = CFSTR(str);
  TIROL_IIO_KEYS(INIT_KEY)
#undef INIT_KEY
}
