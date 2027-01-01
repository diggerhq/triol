/* Private port boundary of U21. The core (AX.c, Events.c, Wire.c) is
 * freestanding and reaches the system only through these calls. Host tests
 * implement them over Unix sockets (tests/ports.c). In the guest they bind to
 * the BSD layer, the guest settings store, the window server (X02) and input
 * injection (X04). Handles are small non-negative integers. */
#ifndef U21_PORTS_H
#define U21_PORTS_H

int HIPortSelfPid(void);
/* Guest setting "accessibility trusted" for the app running as pid. Off by
 * default. Must be decided by the system, never by the caller's claim. */
int HIPortTrusted(int pid);
int HIPortListenApp(void);                  /* own AX endpoint */
int HIPortAccept(int listener, int *peerPid); /* peer pid from the kernel */
int HIPortConnectApp(int pid);              /* another app's AX endpoint */
int HIPortConnectEvents(void);              /* X04 input / event routing */
long HIPortWrite(int handle, const void *bytes, unsigned long n);
long HIPortRead(int handle, void *bytes, unsigned long n); /* 0 = EOF */
/* Index into handles of one readable handle, or -1 after timeout_ms. */
int HIPortWait(const int *handles, int n, int timeoutMs);
void HIPortClose(int handle);
/* Report `T0 UNSUPPORTED <launch> <what>` and stop the process. */
_Noreturn void HIPortUnsupported(const char *what);

#endif
