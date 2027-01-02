// SPDX-License-Identifier: Apache-2.0
// Compile-only integration probe against objc4's public Method interface.
#include <objc/runtime.h>
#include <objc/encoding.h>

const char *first_explicit_argument(Method method)
{
    if (!method) return 0;
    const char *p = method_getTypeEncoding(method);
    // Return type and frame size, then implicit self and _cmd.
    for (unsigned i = 0; i < 3; ++i) p = objc_skip_argspec(p);
    return p && *p ? p : 0;
}
