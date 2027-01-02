#ifndef TIROL_SHIM_LANGINFO_H
#define TIROL_SHIM_LANGINFO_H
typedef int nl_item;
#define CODESET 0
#ifdef __cplusplus
extern "C" char *nl_langinfo(nl_item);
#else
char *nl_langinfo(nl_item);
#endif
#endif
