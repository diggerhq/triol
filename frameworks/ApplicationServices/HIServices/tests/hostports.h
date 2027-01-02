/* Host-only helpers shared by the test programs (test configuration). */
#ifndef U21_HOSTPORTS_H
#define U21_HOSTPORTS_H
#include <stddef.h>
int HostIdentity(int pid, char *out, size_t max);
int HostTrusted(int pid);
int HostListen(const char *name);
int HostConnect(const char *name);
int HostAccept(int listener, int *peerPid);
#endif
