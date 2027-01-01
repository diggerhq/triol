/* Tirol R01 (original): minimal shim for building objc4 on Tirol. */
/* Stand-in for the dtrace-generated header: Tirol has no dtrace, every probe is off. */
#ifndef _TIROL_OBJC_PROBES_H
#define _TIROL_OBJC_PROBES_H
#define OBJC_RUNTIME_AUTORELEASE_POOL_GROW(...) do {} while (0)
#define OBJC_RUNTIME_AUTORELEASE_POOL_POP(...) do {} while (0)
#define OBJC_RUNTIME_AUTORELEASE_POOL_PUSH(...) do {} while (0)
#define OBJC_RUNTIME_CACHE_FLUSH(...) do {} while (0)
#define OBJC_RUNTIME_CACHE_MISS(...) do {} while (0)
#define OBJC_RUNTIME_DISCOVER_CATEGORIES_END(...) do {} while (0)
#define OBJC_RUNTIME_DISCOVER_CATEGORIES_START(...) do {} while (0)
#define OBJC_RUNTIME_DISCOVER_CLASSES_END(...) do {} while (0)
#define OBJC_RUNTIME_DISCOVER_CLASSES_START(...) do {} while (0)
#define OBJC_RUNTIME_DISCOVER_PROTOCOLS_END(...) do {} while (0)
#define OBJC_RUNTIME_DISCOVER_PROTOCOLS_START(...) do {} while (0)
#define OBJC_RUNTIME_FIRST_TIME_END(...) do {} while (0)
#define OBJC_RUNTIME_FIRST_TIME_START(...) do {} while (0)
#define OBJC_RUNTIME_FIXUP_PROTOCOLS_END(...) do {} while (0)
#define OBJC_RUNTIME_FIXUP_PROTOCOLS_START(...) do {} while (0)
#define OBJC_RUNTIME_FIXUP_SELECTORS_END(...) do {} while (0)
#define OBJC_RUNTIME_FIXUP_SELECTORS_START(...) do {} while (0)
#define OBJC_RUNTIME_FIXUP_VTABLES_END(...) do {} while (0)
#define OBJC_RUNTIME_FIXUP_VTABLES_START(...) do {} while (0)
#define OBJC_RUNTIME_LOAD_IMAGE(...) do {} while (0)
#define OBJC_RUNTIME_LOAD_IMAGE_ENABLED() 0
#define OBJC_RUNTIME_OBJC_EXCEPTION_RETHROW(...) do {} while (0)
#define OBJC_RUNTIME_OBJC_EXCEPTION_THROW(...) do {} while (0)
#define OBJC_RUNTIME_REALIZE_FUTURE_CLASSES_END(...) do {} while (0)
#define OBJC_RUNTIME_REALIZE_FUTURE_CLASSES_START(...) do {} while (0)
#define OBJC_RUNTIME_REALIZE_NON_LAZY_CLASSES_END(...) do {} while (0)
#define OBJC_RUNTIME_REALIZE_NON_LAZY_CLASSES_START(...) do {} while (0)
#define OBJC_RUNTIME_REMAP_CLASSES_END(...) do {} while (0)
#define OBJC_RUNTIME_REMAP_CLASSES_START(...) do {} while (0)
#endif
