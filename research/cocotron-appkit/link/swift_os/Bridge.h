// SPDX-License-Identifier: Apache-2.0
typedef unsigned char os_log_type_t __attribute__((swift_wrapper(struct)));
#ifdef __OBJC__
__attribute__((objc_root_class))
@interface OS_os_log
@end
typedef OS_os_log *LogRef;
#define CREATED __attribute__((ns_returns_retained))
#else
typedef struct log_handle *LogRef;
#define CREATED
#endif
LogRef _Nullable os_log_create(const char * _Nonnull, const char * _Nonnull) CREATED;
#ifndef __OBJC__
extern struct log_handle _os_log_disabled;
static inline LogRef _Nonnull hostLog(const char * _Nonnull sub, const char * _Nonnull cat) {
    LogRef result = os_log_create(sub, cat);
    return result ? result : &_os_log_disabled;
}
#endif
void _os_log_impl(void * _Nonnull, LogRef _Nonnull, os_log_type_t,
                  const char * _Nonnull, const unsigned char * _Nonnull, unsigned);
static inline void emitLiteral(const void * _Nonnull dso, LogRef _Nonnull log,
                               os_log_type_t type, const unsigned char * _Nonnull message) {
    const unsigned char header[2] = {0, 0};
    _os_log_impl((void *)dso, log, type, (const char *)message, header, sizeof header);
}
