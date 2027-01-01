#ifndef _TIROL_REF_SYSLOG_H
#define _TIROL_REF_SYSLOG_H
void syslog(int, const char *, ...) __asm("_syslog$DARWIN_EXTSN");
#endif
