// C06's second dylib slot is occupied. Public callers only need the current pid.
extern int getpid(void);
long c06_pid_seen(void) { return getpid(); }
