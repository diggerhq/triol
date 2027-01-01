#ifndef _TIROL_REF_TIME_H
#define _TIROL_REF_TIME_H
#include <sys/types.h>
struct tm {
    int tm_sec;
    int tm_min;
    int tm_hour;
    int tm_mday;
    int tm_mon;
    int tm_year;
    int tm_wday;
    int tm_yday;
    int tm_isdst;
    long tm_gmtoff;
    char *tm_zone;
};
size_t strftime(char *, size_t, const char *, const struct tm *);
char *strptime(const char *, const char *, struct tm *);
time_t mktime(struct tm *);
struct tm *localtime_r(const time_t *, struct tm *);
#endif
