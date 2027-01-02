/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_SYS_SYSLOG_H
#define _TIROL_SYS_SYSLOG_H
#include <_tirol/types.h>
#define LOG_EMERG 0
#define LOG_ALERT 1
#define LOG_CRIT 2
#define LOG_ERR 3
#define LOG_WARNING 4
#define LOG_NOTICE 5
#define LOG_INFO 6
#define LOG_DEBUG 7
#define LOG_USER (1 << 3)
__TIROL_BEGIN
void syslog(int, const char *, ...) __attribute__((format(printf, 2, 3)));
void openlog(const char *, int, int);
void closelog(void);
__TIROL_END
#endif
