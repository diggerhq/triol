/* Apache-2.0. Darwin libproc queries used by NSRunningApplication.
 * The generated __proc_info entry routes syscall errors through cerror.
 * See kernel/spawn/src/info.rs for the corresponding kernel contracts. */
extern int __proc_info(int, int, unsigned, unsigned long long, void *, int);
extern int *__error(void);

enum { LIST_PIDS = 1, PID_INFO = 2, ALL_PIDS = 1, PATH_INFO = 11,
       PATH_MIN = 1024, PATH_MAXIMUM = 4096, NO_MEMORY = 12, OVERFLOW = 84 };

int proc_listallpids(void *out, int capacity) {
    int bytes = __proc_info(LIST_PIDS, ALL_PIDS, 0, 0, out, capacity);
    return bytes > 0 ? bytes / (int)sizeof(int) : 0;
}

int proc_pidinfo(int pid, int flavor, unsigned long long arg, void *out, int capacity) {
    int bytes = __proc_info(PID_INFO, pid, flavor, arg, out, capacity);
    return bytes < 0 ? 0 : bytes;
}

int proc_pidpath(int pid, void *out, unsigned capacity) {
    if (capacity < PATH_MIN || capacity > PATH_MAXIMUM) {
        *__error() = capacity < PATH_MIN ? NO_MEMORY : OVERFLOW;
        return 0;
    }
    /* The path flavor returns zero even on success. Read only after a
     * successful trap, and reject an unterminated result within capacity. */
    if (__proc_info(PID_INFO, pid, PATH_INFO, 0, out, (int)capacity) < 0)
        return 0;
    const char *path = out;
    for (unsigned n = 0; n < capacity; ++n)
        if (!path[n]) return (int)n;
    *__error() = OVERFLOW;
    return 0;
}
